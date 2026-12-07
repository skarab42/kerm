//! Hierarchical token resolution and secret storage (`env` file now, OS `keyring` ready).

use std::{collections::BTreeMap, fs};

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

        let local_map = read_dotenv_map(std::path::Path::new(".env"));
        if let Some(val) = lookup_precedence(&local_map, &svc_key) {
            return Some(val);
        }

        let user_map = read_dotenv_map(&self.paths.env_path());
        lookup_precedence(&user_map, &svc_key)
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
        let mut entries = read_dotenv_map(&env_path);
        entries.insert(scope.env_key(), token.expose_secret().to_owned());

        let mut content = String::new();
        for (key, value) in &entries {
            content.push_str(key);
            content.push('=');
            content.push_str(value);
            content.push('\n');
        }
        write_secret_file(&env_path, &content)?;
        Ok(())
    }
}

fn read_env_var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

fn read_dotenv_map(path: &std::path::Path) -> BTreeMap<String, String> {
    let Ok(iter) = dotenvy::from_path_iter(path) else {
        return BTreeMap::new();
    };
    let mut map = BTreeMap::new();
    for item in iter.flatten() {
        let trimmed = item.1.trim().to_owned();
        if !trimmed.is_empty() {
            map.insert(item.0, trimmed);
        }
    }
    map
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
}
