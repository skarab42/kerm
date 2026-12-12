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

fn is_simple_bare_dotenv_value(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '#' | '\'' | '"' | '\\' | '$'))
}

fn push_dotenv_value(out: &mut String, value: &str) {
    if is_simple_bare_dotenv_value(value) {
        out.push_str(value);
        return;
    }

    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out.push('"');
}

fn write_dotenv_map(
    env_path: &std::path::Path,
    entries: &BTreeMap<String, String>,
) -> Result<(), CoreError> {
    let mut content = String::new();
    for (key, value) in entries {
        content.push_str(key);
        content.push('=');
        push_dotenv_value(&mut content, value);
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
        map.insert(key, value);
    }
    Ok(map)
}

fn lookup_precedence(map: &BTreeMap<String, String>, svc_key: &str) -> Option<String> {
    [svc_key, ENV_TOKEN_GLOBAL, ENV_TOKEN_LEGACY]
        .into_iter()
        .find_map(|key| {
            map.get(key)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        })
}

#[cfg(test)]
mod tests;
