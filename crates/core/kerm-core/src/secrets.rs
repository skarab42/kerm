//! Hierarchical token resolution and secret storage (`env` file now, OS `keyring` ready).

use std::{collections::BTreeMap, fs, io};

use tracing::warn;

use crate::{
    AuthBackend, BearerToken, CoreError, KermPaths,
    fs_security::{restrict_dir_permissions, write_secret_file},
};

/// Primary shared environment variable holding the API token across all `kerm` apps.
pub const ENV_TOKEN_GLOBAL: &str = "KERM_API_TOKEN";

/// Legacy environment variable accepted as a fallback during resolution.
pub const ENV_TOKEN_LEGACY: &str = "IK_API_TOKEN";

/// Builds the service-specific token environment variable name (e.g. `meet` -> `KERM_MEET_API_TOKEN`).
#[must_use]
pub fn service_token_env_var(service: &str) -> String {
    format!("KERM_{}_API_TOKEN", service.trim().to_ascii_uppercase())
}

/// Target scope when persisting a token via [`SecretStore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenScope {
    /// Shared default token used by all `kerm` applications.
    Shared,
    /// Service-specific token overriding the shared token for one application (e.g. `"meet"`).
    Service(String),
}

impl TokenScope {
    fn env_key(&self) -> String {
        match self {
            Self::Shared => ENV_TOKEN_GLOBAL.to_owned(),
            Self::Service(svc) => service_token_env_var(svc),
        }
    }
}

/// Manages token resolution and persistence for `kerm` applications.
#[derive(Debug, Clone)]
pub struct SecretStore {
    paths: KermPaths,
    backend: AuthBackend,
}

impl SecretStore {
    /// Creates a [`SecretStore`] using the given suite paths and backend preference.
    #[must_use]
    pub const fn new(paths: KermPaths, backend: AuthBackend) -> Self {
        Self { paths, backend }
    }

    /// Returns the path to `<config_dir>/kerm/.env`.
    #[must_use]
    pub fn env_path(&self) -> std::path::PathBuf {
        self.paths.env_path()
    }

    /// Resolves an API token for `service` using strict precedence:
    /// 1. Process env `KERM_<SERVICE>_API_TOKEN`
    /// 2. Process env `KERM_API_TOKEN` / `IK_API_TOKEN`
    /// 3. Local `.env` file (`KERM_<SERVICE>_API_TOKEN`, then `KERM_API_TOKEN`, then `IK_API_TOKEN`)
    /// 4. User `<config_dir>/kerm/.env` (service-specific key, then shared key)
    #[must_use]
    pub fn resolve_token(&self, service: &str) -> Option<String> {
        let svc_key = service_token_env_var(service);
        if let Some(val) = read_env_var(&svc_key) {
            return Some(val);
        }
        if let Some(val) = read_env_var(ENV_TOKEN_GLOBAL).or_else(|| read_env_var(ENV_TOKEN_LEGACY))
        {
            return Some(val);
        }

        if let Some(val) = lookup_dotenv_with_warn(std::path::Path::new(".env"), &svc_key) {
            return Some(val);
        }

        lookup_dotenv_with_warn(&self.paths.env_path(), &svc_key)
    }

    /// Persists `token` under `scope` using the configured backend.
    ///
    /// Preserves other keys already present in `<config_dir>/kerm/.env` so saving a service token
    /// never clobbers the shared token (and vice versa).
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::SecretPersistenceRefused`] when writing into a shared temporary dir,
    /// [`CoreError::SecretBackendUnavailable`] when `AuthBackend::Keyring` is explicitly forced
    /// before keyring support is enabled, or [`CoreError::Io`] on filesystem failure.
    pub fn save_token(&self, scope: &TokenScope, token: &BearerToken) -> Result<(), CoreError> {
        self.save_token_with_key(token, |_| scope.env_key())
    }

    /// Persists `token` for `service` without allowing a stale `KERM_<SERVICE>_API_TOKEN` entry
    /// in `<config_dir>/kerm/.env` to shadow the newly saved token on restart.
    ///
    /// If `<config_dir>/kerm/.env` already defines `KERM_<SERVICE>_API_TOKEN`, that key is updated
    /// in place (preserving any shared `KERM_API_TOKEN` for other services); otherwise the token
    /// is saved under the shared [`ENV_TOKEN_GLOBAL`] key.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::SecretPersistenceRefused`], [`CoreError::SecretBackendUnavailable`],
    /// or [`CoreError::Io`] under the same conditions as [`Self::save_token`].
    pub fn save_token_for_service(
        &self,
        service: &str,
        token: &BearerToken,
    ) -> Result<(), CoreError> {
        let svc_key = service_token_env_var(service);
        self.save_token_with_key(token, |existing| {
            if existing.contains_key(&svc_key) {
                svc_key
            } else {
                ENV_TOKEN_GLOBAL.to_owned()
            }
        })
    }

    fn save_token_with_key(
        &self,
        token: &BearerToken,
        resolve_key: impl FnOnce(&BTreeMap<String, String>) -> String,
    ) -> Result<(), CoreError> {
        if self.backend == AuthBackend::Keyring {
            return Err(CoreError::SecretBackendUnavailable {
                backend: "keyring",
                reason: "OS keyring backend is not yet enabled; set [auth] backend = \"env\""
                    .to_owned(),
            });
        }
        if !self.paths.allow_secret_persistence() {
            return Err(CoreError::SecretPersistenceRefused);
        }

        fs::create_dir_all(self.paths.config_dir())?;
        restrict_dir_permissions(self.paths.config_dir())?;

        let env_path = self.paths.env_path();
        let mut entries = read_dotenv_map(&env_path)?;
        let key = resolve_key(&entries);
        entries.insert(key, token.expose_secret().to_owned());

        write_dotenv_map(&env_path, &entries)
    }
}

fn write_dotenv_map(
    env_path: &std::path::Path,
    entries: &BTreeMap<String, String>,
) -> Result<(), CoreError> {
    let mut content = String::new();
    for (key, value) in entries {
        content.push_str(key);
        content.push('=');
        content.push_str(value);
        content.push('\n');
    }
    write_secret_file(env_path, &content)?;
    Ok(())
}

fn read_env_var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

fn lookup_dotenv_with_warn(path: &std::path::Path, svc_key: &str) -> Option<String> {
    match read_dotenv_map(path) {
        Ok(map) => lookup_precedence(&map, svc_key),
        Err(err) => {
            warn!(
                path = %path.display(),
                error = %err,
                "failed to read .env file while resolving token"
            );
            None
        }
    }
}

fn map_dotenv_error(err: dotenvy::Error) -> CoreError {
    match err {
        dotenvy::Error::Io(io_err) => CoreError::Io(io_err),
        dotenvy::Error::LineParse(_, column) => CoreError::DotenvParse { column },
        _ => CoreError::DotenvParse { column: 0 },
    }
}

fn read_dotenv_map(path: &std::path::Path) -> Result<BTreeMap<String, String>, CoreError> {
    let iter = match dotenvy::from_path_iter(path) {
        Ok(iter) => iter,
        Err(dotenvy::Error::Io(io_err)) if io_err.kind() == io::ErrorKind::NotFound => {
            return Ok(BTreeMap::new());
        }
        Err(err) => return Err(map_dotenv_error(err)),
    };
    let mut map = BTreeMap::new();
    for item in iter {
        let (key, value) = item.map_err(map_dotenv_error)?;
        let trimmed = value.trim().to_owned();
        if !trimmed.is_empty() {
            map.insert(key, trimmed);
        }
    }
    Ok(map)
}

fn lookup_precedence(map: &BTreeMap<String, String>, svc_key: &str) -> Option<String> {
    map.get(svc_key)
        .or_else(|| map.get(ENV_TOKEN_GLOBAL))
        .or_else(|| map.get(ENV_TOKEN_LEGACY))
        .cloned()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        ENV_TOKEN_GLOBAL, ENV_TOKEN_LEGACY, TokenScope, lookup_precedence, service_token_env_var,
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
    fn save_token_refuses_when_persistence_disallowed_or_keyring_forced()
    -> Result<(), crate::CoreError> {
        let token = crate::BearerToken::parse("valid-token")?;
        let dir = temp_test_dir("refuse")?;

        let disallowed = super::SecretStore::new(
            crate::KermPaths::from_dir(dir.clone(), false),
            crate::AuthBackend::Env,
        );
        assert!(matches!(
            disallowed.save_token(&TokenScope::Shared, &token),
            Err(crate::CoreError::SecretPersistenceRefused)
        ));

        let keyring = super::SecretStore::new(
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
        let store = super::SecretStore::new(paths.clone(), crate::AuthBackend::Env);

        let meet_tok = crate::BearerToken::parse("meet-secret")?;
        let stale_chat_tok = crate::BearerToken::parse("stale-chat-secret")?;
        let fresh_chat_tok = crate::BearerToken::parse("fresh-chat-secret")?;

        store.save_token(&TokenScope::Service("meet".to_owned()), &meet_tok)?;
        store.save_token(&TokenScope::Service("chat".to_owned()), &stale_chat_tok)?;

        // Onboarding save for `chat` must replace stale `KERM_CHAT_API_TOKEN` so it is not shadowed.
        store.save_token_for_service("chat", &fresh_chat_tok)?;

        let map = super::read_dotenv_map(&paths.env_path())?;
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
        let store = super::SecretStore::new(paths.clone(), crate::AuthBackend::Env);

        let tok = crate::BearerToken::parse("shared-secret")?;
        store.save_token_for_service("chat", &tok)?;

        let map = super::read_dotenv_map(&paths.env_path())?;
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

        let store = super::SecretStore::new(paths.clone(), crate::AuthBackend::Env);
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

        let keyring = super::SecretStore::new(paths_allowed.clone(), crate::AuthBackend::Keyring);
        assert!(matches!(
            keyring.save_token_for_service("chat", &token),
            Err(crate::CoreError::SecretBackendUnavailable {
                backend: "keyring",
                ..
            })
        ));

        let disallowed = super::SecretStore::new(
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
}
