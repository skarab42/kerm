use std::collections::BTreeMap;

use super::{
    ENV_TOKEN_GLOBAL, ENV_TOKEN_LEGACY, SecretStore, TokenScope, lookup_dotenv_with_warn,
    lookup_precedence, read_dotenv_map, service_token_env_var, write_dotenv_map,
};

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

fn temp_test_dir(tag: &str) -> std::io::Result<std::path::PathBuf> {
    let dir = std::env::temp_dir().join(format!("kerm-secrets-{tag}-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    Ok(dir)
}

#[test]
fn save_token_refuses_when_persistence_disallowed_or_keyring_forced() -> Result<(), crate::CoreError>
{
    let token = crate::BearerToken::parse("valid-token")?;
    let dir = temp_test_dir("refuse")?;

    let disallowed = SecretStore::new(
        crate::KermPaths::from_dir(dir.clone(), false),
        crate::AuthBackend::Env,
    );
    assert!(matches!(
        disallowed.save_token(&TokenScope::Shared, &token),
        Err(crate::CoreError::SecretPersistenceRefused)
    ));

    let keyring = SecretStore::new(
        crate::KermPaths::from_dir(dir.clone(), true),
        crate::AuthBackend::Keyring,
    );
    assert!(matches!(
        keyring.save_token(&TokenScope::Shared, &token),
        Err(crate::CoreError::SecretBackendUnavailable {
            backend: "keyring",
            ..
        })
    ));

    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

#[test]
fn save_token_preserves_sibling_keys_and_updates_shadowing_service_key()
-> Result<(), crate::CoreError> {
    let dir = temp_test_dir("shadow")?;
    let paths = crate::KermPaths::from_dir(dir.clone(), true);
    let store = SecretStore::new(paths.clone(), crate::AuthBackend::Env);

    let meet_tok = crate::BearerToken::parse("meet-secret")?;
    let stale_chat_tok = crate::BearerToken::parse("stale-chat-secret")?;
    let fresh_chat_tok = crate::BearerToken::parse("fresh-chat-secret")?;

    store.save_token(&TokenScope::Service("meet".to_owned()), &meet_tok)?;
    store.save_token(&TokenScope::Service("chat".to_owned()), &stale_chat_tok)?;

    // Onboarding save for `chat` must replace stale `KERM_CHAT_API_TOKEN` so it is not shadowed.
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

    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn save_token_for_service_uses_shared_scope_when_no_service_override_exists()
-> Result<(), crate::CoreError> {
    let dir = temp_test_dir("shared")?;
    let paths = crate::KermPaths::from_dir(dir.clone(), true);
    let store = SecretStore::new(paths.clone(), crate::AuthBackend::Env);

    let tok = crate::BearerToken::parse("shared-secret")?;
    store.save_token_for_service("chat", &tok)?;

    let map = read_dotenv_map(&paths.env_path())?;
    assert_eq!(
        map.get(ENV_TOKEN_GLOBAL).map(String::as_str),
        Some("shared-secret")
    );
    assert!(!map.contains_key("KERM_CHAT_API_TOKEN"));

    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn save_token_refuses_to_clobber_malformed_dotenv_and_redacts_secret_content()
-> Result<(), crate::CoreError> {
    let dir = temp_test_dir("malformed")?;
    std::fs::create_dir_all(&dir)?;
    let paths = crate::KermPaths::from_dir(dir.clone(), true);
    let original = "KERM_MEET_API_TOKEN=super-secret-value\nINVALID LINE WITHOUT EQUALS\n";
    std::fs::write(paths.env_path(), original)?;

    let store = SecretStore::new(paths.clone(), crate::AuthBackend::Env);
    let tok = crate::BearerToken::parse("new-chat-token")?;
    let err = store.save_token(&TokenScope::Shared, &tok);
    assert!(matches!(err, Err(crate::CoreError::DotenvParse { .. })));
    if let Err(ref e) = err {
        assert!(!e.to_string().contains("super-secret-value"));
        assert!(!e.to_string().contains("INVALID LINE"));
    }
    assert_eq!(std::fs::read_to_string(paths.env_path())?, original);

    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn save_token_for_service_validates_backend_and_persistence_before_reading_malformed_dotenv()
-> Result<(), crate::CoreError> {
    let dir = temp_test_dir("service-refuse-malformed")?;
    std::fs::create_dir_all(&dir)?;
    let paths_allowed = crate::KermPaths::from_dir(dir.clone(), true);
    let original = "INVALID LINE WITHOUT EQUALS\n";
    std::fs::write(paths_allowed.env_path(), original)?;

    let token = crate::BearerToken::parse("valid-token")?;

    let keyring = SecretStore::new(paths_allowed.clone(), crate::AuthBackend::Keyring);
    assert!(matches!(
        keyring.save_token_for_service("chat", &token),
        Err(crate::CoreError::SecretBackendUnavailable {
            backend: "keyring",
            ..
        })
    ));

    let disallowed = SecretStore::new(
        crate::KermPaths::from_dir(dir.clone(), false),
        crate::AuthBackend::Env,
    );
    assert!(matches!(
        disallowed.save_token_for_service("chat", &token),
        Err(crate::CoreError::SecretPersistenceRefused)
    ));

    assert_eq!(std::fs::read_to_string(paths_allowed.env_path())?, original);

    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn save_token_preserves_quoted_value_with_spaces_for_reopen() -> Result<(), crate::CoreError> {
    let dir = temp_test_dir("quoted-spaces")?;
    std::fs::create_dir_all(&dir)?;
    let paths = crate::KermPaths::from_dir(dir.clone(), true);
    std::fs::write(paths.env_path(), "APP_LABEL=\"hello world\"\n")?;

    let store = SecretStore::new(paths.clone(), crate::AuthBackend::Env);
    let token = crate::BearerToken::parse("synthetic-token-value")?;
    store.save_token(&TokenScope::Service("dotenv_test".to_owned()), &token)?;

    let map = read_dotenv_map(&paths.env_path())?;
    assert_eq!(
        map.get("APP_LABEL").map(String::as_str),
        Some("hello world")
    );
    assert!(
        map.get("KERM_DOTENV_TEST_API_TOKEN").map(String::as_str) == Some("synthetic-token-value"),
        "saved token entry did not round-trip in dotenv map"
    );
    let resolved = lookup_dotenv_with_warn(&paths.env_path(), "KERM_DOTENV_TEST_API_TOKEN");
    assert!(
        resolved.as_deref() == Some("synthetic-token-value"),
        "saved token did not round-trip via dotenv resolver"
    );

    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn write_and_read_dotenv_roundtrips_special_characters_without_corruption()
-> Result<(), crate::CoreError> {
    let dir = temp_test_dir("special-chars")?;
    std::fs::create_dir_all(&dir)?;
    let env_path = dir.join(".env");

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

    // Simple tokens must remain unquoted in the serialized .env file.
    let raw = std::fs::read_to_string(&env_path)?;
    assert!(raw.contains("H_SIMPLE_TOKEN=tok_abc-123.xyz/456+789=\n"));
    assert!(!raw.contains("H_SIMPLE_TOKEN=\""));

    let reread = read_dotenv_map(&env_path)?;
    assert_eq!(reread, entries);

    std::fs::remove_dir_all(dir)?;
    Ok(())
}
