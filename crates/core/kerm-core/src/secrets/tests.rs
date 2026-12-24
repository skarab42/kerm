use std::{collections::BTreeMap, sync::Arc};

use keyring_core::CredentialStore;

use super::{
    ClearTokenReport, ENV_TOKEN_GLOBAL, ENV_TOKEN_LEGACY, SecretStore, TokenScope,
    dotenv::{lookup_dotenv_with_warn, lookup_precedence, read_dotenv_map, write_dotenv_map},
    keyring::{KEYRING_SERVICE, get_password},
    service_token_env_var,
};
use crate::{AuthBackend, BearerToken, CoreError, KermPaths};

fn mock_keyring() -> Result<Arc<CredentialStore>, CoreError> {
    let store: Arc<CredentialStore> =
        keyring_core::mock::Store::new().map_err(|err| CoreError::SecretBackendUnavailable {
            backend: "keyring",
            reason: err.to_string(),
        })?;
    Ok(store)
}

#[test]
fn auth_backend_defaults_to_auto() {
    assert_eq!(AuthBackend::default(), AuthBackend::Auto);
}

#[test]
fn service_env_var_uppercases_service_name() {
    assert_eq!(service_token_env_var("chat"), "KERM_CHAT_API_TOKEN");
    assert_eq!(service_token_env_var("meet"), "KERM_MEET_API_TOKEN");
}

#[test]
fn precedence_prefers_service_over_global_over_legacy() {
    let mut map = BTreeMap::new();
    map.insert(ENV_TOKEN_LEGACY.to_owned(), "legacy-tok".to_owned());
    assert_eq!(
        lookup_precedence(&map, "KERM_MEET_API_TOKEN").as_deref(),
        Some("legacy-tok")
    );

    map.insert(ENV_TOKEN_GLOBAL.to_owned(), "global-tok".to_owned());
    assert_eq!(
        lookup_precedence(&map, "KERM_MEET_API_TOKEN").as_deref(),
        Some("global-tok")
    );

    map.insert("KERM_MEET_API_TOKEN".to_owned(), "meet-tok".to_owned());
    assert_eq!(
        lookup_precedence(&map, "KERM_MEET_API_TOKEN").as_deref(),
        Some("meet-tok")
    );
}

#[test]
fn precedence_skips_empty_or_whitespace_only_entries() {
    let mut map = BTreeMap::new();
    map.insert("KERM_MEET_API_TOKEN".to_owned(), "   ".to_owned());
    map.insert(ENV_TOKEN_GLOBAL.to_owned(), String::new());
    map.insert(ENV_TOKEN_LEGACY.to_owned(), "  legacy-tok  ".to_owned());

    assert_eq!(
        lookup_precedence(&map, "KERM_MEET_API_TOKEN").as_deref(),
        Some("legacy-tok")
    );
}

#[test]
fn token_scope_maps_to_expected_env_key() {
    assert_eq!(TokenScope::Shared.env_key(), ENV_TOKEN_GLOBAL);
    assert_eq!(
        TokenScope::Service("drive".to_owned()).env_key(),
        "KERM_DRIVE_API_TOKEN"
    );
}

#[test]
fn save_token_refuses_when_persistence_disallowed_or_keyring_unavailable() -> Result<(), CoreError>
{
    let token = BearerToken::parse("valid-token")?;
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().to_path_buf();

    let disallowed = SecretStore::new(KermPaths::from_dir(dir.clone(), false), AuthBackend::Env);
    assert!(matches!(
        disallowed.save_token(&TokenScope::Shared, &token),
        Err(CoreError::SecretPersistenceRefused)
    ));

    let keyring = SecretStore::with_unavailable_keyring(
        KermPaths::from_dir(dir, true),
        AuthBackend::Keyring,
        "no desktop keyring daemon",
    );
    assert!(matches!(
        keyring.save_token(&TokenScope::Shared, &token),
        Err(CoreError::SecretBackendUnavailable {
            backend: "keyring",
            ..
        })
    ));

    Ok(())
}

#[test]
fn from_dir_disables_native_os_keyring_in_secret_store() -> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);
    assert!(!paths.use_os_keyring());

    let token = BearerToken::parse("isolated-test-token")?;
    let store = SecretStore::new(paths, AuthBackend::Keyring);
    assert!(matches!(
        store.save_token(&TokenScope::Shared, &token),
        Err(CoreError::SecretBackendUnavailable {
            backend: "keyring",
            ..
        })
    ));
    assert!(matches!(
        store.clear_token_for_service("chat"),
        Err(CoreError::SecretBackendUnavailable {
            backend: "keyring",
            ..
        })
    ));

    Ok(())
}

#[test]
fn save_token_preserves_sibling_keys_and_updates_shadowing_service_key() -> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);
    let store = SecretStore::new(paths.clone(), AuthBackend::Env);

    let meet_tok = BearerToken::parse("meet-secret")?;
    let stale_chat_tok = BearerToken::parse("stale-chat-secret")?;
    let fresh_chat_tok = BearerToken::parse("fresh-chat-secret")?;

    store.save_token(&TokenScope::Service("meet".to_owned()), &meet_tok)?;
    store.save_token(&TokenScope::Service("chat".to_owned()), &stale_chat_tok)?;

    store.save_token_for_service("chat", &fresh_chat_tok)?;

    let map = read_dotenv_map(&paths.env_path())?;
    assert_eq!(
        lookup_precedence(&map, "KERM_CHAT_API_TOKEN").as_deref(),
        Some("fresh-chat-secret")
    );
    assert_eq!(
        lookup_precedence(&map, "KERM_MEET_API_TOKEN").as_deref(),
        Some("meet-secret")
    );

    Ok(())
}

#[test]
fn save_token_for_service_uses_shared_scope_when_no_service_override_exists()
-> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);
    let store = SecretStore::new(paths.clone(), AuthBackend::Env);

    let tok = BearerToken::parse("shared-secret")?;
    store.save_token_for_service("chat", &tok)?;

    let map = read_dotenv_map(&paths.env_path())?;
    assert_eq!(
        map.get(ENV_TOKEN_GLOBAL).map(String::as_str),
        Some("shared-secret")
    );
    assert!(!map.contains_key("KERM_CHAT_API_TOKEN"));

    Ok(())
}

#[test]
fn save_token_refuses_to_clobber_malformed_dotenv_and_redacts_secret_content()
-> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);
    let original = "KERM_MEET_API_TOKEN=super-secret-value\nINVALID LINE WITHOUT EQUALS\n";
    std::fs::write(paths.env_path(), original)?;

    let store = SecretStore::new(paths.clone(), AuthBackend::Env);
    let tok = BearerToken::parse("new-chat-token")?;
    let err = store.save_token(&TokenScope::Shared, &tok);
    assert!(matches!(err, Err(CoreError::DotenvParse { .. })));
    if let Err(ref e) = err {
        assert!(!e.to_string().contains("super-secret-value"));
        assert!(!e.to_string().contains("INVALID LINE"));
    }
    assert_eq!(std::fs::read_to_string(paths.env_path())?, original);

    Ok(())
}

#[test]
fn save_token_for_service_validates_backend_and_persistence_before_reading_malformed_dotenv()
-> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().to_path_buf();
    let paths_allowed = KermPaths::from_dir(dir.clone(), true);
    let original = "INVALID LINE WITHOUT EQUALS\n";
    std::fs::write(paths_allowed.env_path(), original)?;

    let token = BearerToken::parse("valid-token")?;

    let keyring = SecretStore::with_unavailable_keyring(
        paths_allowed.clone(),
        AuthBackend::Keyring,
        "keyring daemon unavailable",
    );
    assert!(matches!(
        keyring.save_token_for_service("chat", &token),
        Err(CoreError::SecretBackendUnavailable {
            backend: "keyring",
            ..
        })
    ));

    let disallowed = SecretStore::new(KermPaths::from_dir(dir, false), AuthBackend::Env);
    assert!(matches!(
        disallowed.save_token_for_service("chat", &token),
        Err(CoreError::SecretPersistenceRefused)
    ));

    assert_eq!(std::fs::read_to_string(paths_allowed.env_path())?, original);

    Ok(())
}

#[test]
fn save_token_preserves_quoted_value_with_spaces_for_reopen() -> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);
    std::fs::write(paths.env_path(), "APP_LABEL=\"hello world\"\n")?;

    let store = SecretStore::new(paths.clone(), AuthBackend::Env);
    let token = BearerToken::parse("synthetic-token-value")?;
    store.save_token(&TokenScope::Service("dotenv_test".to_owned()), &token)?;

    let map = read_dotenv_map(&paths.env_path())?;
    assert_eq!(
        map.get("APP_LABEL").map(String::as_str),
        Some("hello world")
    );
    assert_eq!(
        map.get("KERM_DOTENV_TEST_API_TOKEN").map(String::as_str),
        Some("synthetic-token-value")
    );
    let resolved = lookup_dotenv_with_warn(&paths.env_path(), "KERM_DOTENV_TEST_API_TOKEN");
    assert_eq!(resolved.as_deref(), Some("synthetic-token-value"));

    Ok(())
}

#[test]
fn write_and_read_dotenv_roundtrips_special_characters_without_corruption() -> Result<(), CoreError>
{
    let tmp = tempfile::tempdir()?;
    let env_path = tmp.path().join(".env");

    let mut entries = BTreeMap::new();
    entries.insert("A_BASE".to_owned(), "expanded_value".to_owned());
    entries.insert(
        "B_HASH".to_owned(),
        "color #ff00aa # not a comment".to_owned(),
    );
    entries.insert(
        "C_DOLLAR".to_owned(),
        "literal $A_BASE and ${A_BASE} and $HOME".to_owned(),
    );
    entries.insert(
        "D_QUOTES_SLASH".to_owned(),
        "say \"hi\" and 'bye' and \\path\\".to_owned(),
    );
    entries.insert(
        "E_MULTILINE_TAB".to_owned(),
        "line 1\n\tline 2\r\nline 3".to_owned(),
    );
    entries.insert("F_PADDED".to_owned(), "  leading and trailing  ".to_owned());
    entries.insert("G_EMPTY".to_owned(), String::new());
    entries.insert(
        "H_SIMPLE_TOKEN".to_owned(),
        "tok_abc-123.xyz/456+789=".to_owned(),
    );

    write_dotenv_map(&env_path, &entries)?;

    let raw = std::fs::read_to_string(&env_path)?;
    assert!(raw.contains("H_SIMPLE_TOKEN=tok_abc-123.xyz/456+789=\n"));
    assert!(!raw.contains("H_SIMPLE_TOKEN=\""));

    let reread = read_dotenv_map(&env_path)?;
    assert_eq!(reread, entries);

    Ok(())
}

#[test]
fn auto_save_uses_keyring_and_cleans_up_dotenv_file() -> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);
    let keyring = mock_keyring()?;

    // Case 1: `.env` only has KERM_API_TOKEN -> file is deleted after keyring save.
    std::fs::write(paths.env_path(), "KERM_API_TOKEN=old-dotenv-token\n")?;
    let store =
        SecretStore::with_keyring_store(paths.clone(), AuthBackend::Auto, Arc::clone(&keyring));
    let new_tok = BearerToken::parse("fresh-keyring-token")?;
    store.save_token(&TokenScope::Shared, &new_tok)?;

    assert_eq!(
        get_password(keyring.as_ref(), ENV_TOKEN_GLOBAL)?.as_deref(),
        Some("fresh-keyring-token")
    );
    assert!(!paths.env_path().exists());

    // Case 2: `.env` also has an unrelated key -> unrelated key is preserved.
    std::fs::write(
        paths.env_path(),
        "KERM_API_TOKEN=stale\nOTHER_SETTING=keep-me\n",
    )?;
    store.save_token(&TokenScope::Shared, &new_tok)?;
    let map = read_dotenv_map(&paths.env_path())?;
    assert!(!map.contains_key(ENV_TOKEN_GLOBAL));
    assert_eq!(
        map.get("OTHER_SETTING").map(String::as_str),
        Some("keep-me")
    );

    Ok(())
}

#[test]
fn auto_falls_back_to_dotenv_when_keyring_unavailable() -> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);
    let store = SecretStore::with_unavailable_keyring(
        paths.clone(),
        AuthBackend::Auto,
        "headless linux without secret service",
    );

    let tok = BearerToken::parse("fallback-token")?;
    store.save_token_for_service("chat", &tok)?;

    let map = read_dotenv_map(&paths.env_path())?;
    assert_eq!(
        map.get(ENV_TOKEN_GLOBAL).map(String::as_str),
        Some("fallback-token")
    );
    assert_eq!(
        store.resolve_token("chat").as_deref(),
        Some("fallback-token")
    );

    Ok(())
}

#[test]
fn resolve_precedence_respects_auto_keyring_and_env_backends() -> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);
    let keyring = mock_keyring()?;

    std::fs::write(paths.env_path(), "KERM_API_TOKEN=dotenv-token\n")?;

    // Auto falls back to `.env` when keyring has no entry.
    let auto_store =
        SecretStore::with_keyring_store(paths.clone(), AuthBackend::Auto, Arc::clone(&keyring));
    assert_eq!(
        auto_store.resolve_token("resolve_test").as_deref(),
        Some("dotenv-token")
    );

    // Keyring strict mode ignores `<config_dir>/kerm/.env`.
    let keyring_store =
        SecretStore::with_keyring_store(paths.clone(), AuthBackend::Keyring, Arc::clone(&keyring));
    assert_eq!(keyring_store.resolve_token("resolve_test"), None);

    // Once keyring has an entry, Auto and Keyring prefer it over `.env`, while Env ignores it.
    let kr_tok = BearerToken::parse("keyring-token")?;
    keyring_store.save_token(&TokenScope::Service("resolve_test".to_owned()), &kr_tok)?;
    assert_eq!(
        auto_store.resolve_token("resolve_test").as_deref(),
        Some("keyring-token")
    );
    assert_eq!(
        keyring_store.resolve_token("resolve_test").as_deref(),
        Some("keyring-token")
    );

    let env_store = SecretStore::with_keyring_store(paths, AuthBackend::Env, keyring);
    assert_eq!(
        env_store.resolve_token("resolve_test").as_deref(),
        Some("dotenv-token")
    );

    Ok(())
}

#[test]
fn save_token_for_service_in_auto_updates_existing_service_key_and_cleans_dotenv()
-> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);
    let keyring = mock_keyring()?;

    std::fs::write(
        paths.env_path(),
        "KERM_CHAT_API_TOKEN=stale-chat\nKERM_API_TOKEN=shared-keep\n",
    )?;

    let store =
        SecretStore::with_keyring_store(paths.clone(), AuthBackend::Auto, Arc::clone(&keyring));
    let fresh = BearerToken::parse("fresh-chat-kr")?;
    store.save_token_for_service("chat", &fresh)?;

    assert_eq!(
        get_password(keyring.as_ref(), "KERM_CHAT_API_TOKEN")?.as_deref(),
        Some("fresh-chat-kr")
    );
    assert_eq!(get_password(keyring.as_ref(), ENV_TOKEN_GLOBAL)?, None);

    // Stale service key removed from `.env`, shared key preserved.
    let map = read_dotenv_map(&paths.env_path())?;
    assert!(!map.contains_key("KERM_CHAT_API_TOKEN"));
    assert_eq!(
        map.get(ENV_TOKEN_GLOBAL).map(String::as_str),
        Some("shared-keep")
    );

    Ok(())
}

#[test]
fn clear_token_for_service_clears_keyring_and_dotenv_preserving_unrelated_keys()
-> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);
    let keyring = mock_keyring()?;

    let store =
        SecretStore::with_keyring_store(paths.clone(), AuthBackend::Auto, Arc::clone(&keyring));
    let tok = BearerToken::parse("secret-to-clear")?;
    store.save_token(&TokenScope::Shared, &tok)?;
    store.save_token(&TokenScope::Service("clear_svc".to_owned()), &tok)?;
    std::fs::write(
        paths.env_path(),
        "KERM_API_TOKEN=old\nIK_API_TOKEN=legacy\nUNRELATED_KEY=keep\n",
    )?;

    let report = store.clear_token_for_service("clear_svc")?;
    assert_eq!(
        report,
        ClearTokenReport {
            cleared_keyring: true,
            cleared_env_file: true,
            process_env_still_set: false,
        }
    );
    assert!(report.cleared_any());
    assert_eq!(get_password(keyring.as_ref(), ENV_TOKEN_GLOBAL)?, None);
    assert_eq!(
        get_password(keyring.as_ref(), "KERM_CLEAR_SVC_API_TOKEN")?,
        None
    );

    let map = read_dotenv_map(&paths.env_path())?;
    assert!(!map.contains_key(ENV_TOKEN_GLOBAL));
    assert!(!map.contains_key(ENV_TOKEN_LEGACY));
    assert_eq!(map.get("UNRELATED_KEY").map(String::as_str), Some("keep"));

    // Deleting when `.env` only has token entries deletes the file completely.
    std::fs::write(paths.env_path(), "KERM_CLEAR_SVC_API_TOKEN=only-entry\n")?;
    let second = store.clear_token_for_service("clear_svc")?;
    assert!(!second.cleared_keyring);
    assert!(second.cleared_env_file);
    assert!(!paths.env_path().exists());

    Ok(())
}

#[test]
fn clear_token_for_service_handles_unavailable_keyring_per_backend() -> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);
    std::fs::write(paths.env_path(), "KERM_API_TOKEN=file-token\n")?;

    let strict = SecretStore::with_unavailable_keyring(
        paths.clone(),
        AuthBackend::Keyring,
        "no keyring daemon",
    );
    assert!(matches!(
        strict.clear_token_for_service("clear_unavail"),
        Err(CoreError::SecretBackendUnavailable {
            backend: "keyring",
            ..
        })
    ));

    let auto = SecretStore::with_unavailable_keyring(
        paths.clone(),
        AuthBackend::Auto,
        "no keyring daemon",
    );
    let report = auto.clear_token_for_service("clear_unavail")?;
    assert!(!report.cleared_keyring);
    assert!(report.cleared_env_file);
    assert!(!paths.env_path().exists());

    Ok(())
}

#[test]
fn keyring_error_mapping_never_leaks_secret_bytes() -> Result<(), CoreError> {
    let keyring = mock_keyring()?;
    let entry = keyring
        .build(KEYRING_SERVICE, "KERM_LEAK_TEST_API_TOKEN", None)
        .map_err(|err| CoreError::SecretBackendUnavailable {
            backend: "keyring",
            reason: err.to_string(),
        })?;
    let secret_bytes = b"SUPER_SECRET_RAW_BYTES_\xff\xfe";
    entry
        .set_secret(secret_bytes)
        .map_err(|err| CoreError::SecretBackendUnavailable {
            backend: "keyring",
            reason: err.to_string(),
        })?;

    let err = get_password(keyring.as_ref(), "KERM_LEAK_TEST_API_TOKEN");
    assert!(matches!(
        err,
        Err(CoreError::SecretBackendUnavailable {
            backend: "keyring",
            ..
        })
    ));
    if let Err(err) = err {
        let display = err.to_string();
        let debug = format!("{err:?}");
        assert!(!display.contains("SUPER_SECRET_RAW_BYTES"));
        assert!(!debug.contains("SUPER_SECRET_RAW_BYTES"));
    }
    Ok(())
}

#[test]
fn injected_env_and_local_dotenv_take_precedence_and_report_process_env() -> Result<(), CoreError> {
    let tmp = tempfile::tempdir()?;
    let local_env = tmp.path().join("cwd.env");
    std::fs::write(&local_env, "KERM_API_TOKEN=local-dotenv-tok\n")?;

    let paths = KermPaths::from_dir(tmp.path().to_path_buf(), true);
    let store = SecretStore::with_mock_keyring(paths, AuthBackend::Auto)?
        .with_local_dotenv(Some(local_env));
    assert_eq!(
        store.resolve_token("chat").as_deref(),
        Some("local-dotenv-tok")
    );

    let with_env = store
        .with_env_lookup(|name| (name == ENV_TOKEN_GLOBAL).then(|| "injected-env-tok".to_owned()));
    assert_eq!(
        with_env.resolve_token("chat").as_deref(),
        Some("injected-env-tok")
    );
    let report = with_env.clear_token_for_service("chat")?;
    assert!(report.process_env_still_set);

    Ok(())
}

#[test]
fn strip_credential_env_vars_removes_known_and_matches_dynamic_service_vars() {
    use std::{ffi::OsStr, process::Command};

    let mut cmd = Command::new("echo");
    super::strip_credential_env_vars(&mut cmd);
    let envs: Vec<(&OsStr, Option<&OsStr>)> = cmd.get_envs().collect();
    for key in super::CREDENTIAL_ENV_VARS {
        assert!(
            envs.iter()
                .any(|(k, v)| *k == OsStr::new(key) && v.is_none()),
            "expected {key} to be explicitly removed"
        );
    }

    assert!(super::is_dynamic_service_token_var(OsStr::new(
        "KERM_DRIVE_API_TOKEN"
    )));
    assert!(super::is_dynamic_service_token_var(OsStr::new(
        "KERM_MAIL_API_TOKEN"
    )));
    assert!(!super::is_dynamic_service_token_var(OsStr::new(
        "KERM__API_TOKEN"
    )));
    assert!(!super::is_dynamic_service_token_var(OsStr::new(
        "KERM_CONFIG_DIR"
    )));
    assert!(!super::is_dynamic_service_token_var(OsStr::new("PATH")));
}

#[test]
fn isolated_secret_store_ignores_cwd_dotenv_and_keyring() -> Result<(), CoreError> {
    let dir = tempfile::tempdir()?;
    let cwd_dir = tempfile::tempdir()?;
    let cwd_env = cwd_dir.path().join(".env");
    std::fs::write(&cwd_env, "KERM_API_TOKEN=real-cwd-secret\n")?;

    let paths = KermPaths::from_dir(dir.path().to_path_buf(), true);
    let non_isolated = SecretStore::new(paths.clone(), AuthBackend::Env)
        .with_env_lookup(|_| None)
        .with_local_dotenv(Some(cwd_env.clone()));
    assert_eq!(
        non_isolated.resolve_token("isolated_test").as_deref(),
        Some("real-cwd-secret")
    );

    let isolated = SecretStore::isolated(paths.clone()).with_env_lookup(|_| None);
    // Ignores CWD ./.env and never touches OS keyring.
    assert!(isolated.local_dotenv.path().is_none());
    assert_eq!(isolated.resolve_token("isolated_test"), None);

    // Persists and resolves exclusively inside <config_dir>/.env.
    let demo_token = BearerToken::parse("demo-isolated-token")?;
    isolated.save_token_for_service("isolated_test", &demo_token)?;
    assert_eq!(
        isolated.resolve_token("isolated_test").as_deref(),
        Some("demo-isolated-token")
    );
    assert!(
        std::fs::read_to_string(paths.env_path())?.contains("KERM_API_TOKEN=demo-isolated-token")
    );

    // Clearing removes only <config_dir>/.env and never touches OS keyring or CWD ./.env.
    let report = isolated.clear_token_for_service("isolated_test")?;
    assert!(!report.cleared_keyring);
    assert!(report.cleared_env_file);
    assert!(!paths.env_path().exists());
    assert!(cwd_env.exists());

    Ok(())
}
