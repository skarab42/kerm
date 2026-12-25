//! Hierarchical token resolution and secret storage (OS `keyring` with `.env` fallback).

mod dotenv;
mod keyring;
#[cfg(target_os = "linux")]
mod linux_store;
mod sources;

use tracing::warn;

use self::{
    dotenv::{lookup_dotenv_with_warn, read_dotenv_map, remove_dotenv_keys, save_dotenv_token},
    keyring::{KeyringProvider, get_password, set_password},
    sources::{EnvSource, LocalDotenv},
};
use crate::{AuthBackend, BearerToken, CoreError, ENV_MEET_JWT, KermPaths};

/// Primary shared environment variable holding the API token across all `kerm` apps.
pub const ENV_TOKEN_GLOBAL: &str = "KERM_API_TOKEN";

/// Legacy environment variable accepted as a fallback during resolution.
pub const ENV_TOKEN_LEGACY: &str = "IK_API_TOKEN";

/// Known credential environment variable names stripped from external subprocesses.
pub const CREDENTIAL_ENV_VARS: &[&str] = &[
    ENV_TOKEN_GLOBAL,
    "KERM_CHAT_API_TOKEN",
    "KERM_MEET_API_TOKEN",
    ENV_TOKEN_LEGACY,
    "IK_AGENT_API_TOKEN",
    ENV_MEET_JWT,
];

/// Builds the service-specific token environment variable name (e.g. `meet` -> `KERM_MEET_API_TOKEN`).
#[must_use]
pub fn service_token_env_var(service: &str) -> String {
    format!("KERM_{}_API_TOKEN", service.trim().to_ascii_uppercase())
}

fn is_dynamic_service_token_var(name: &std::ffi::OsStr) -> bool {
    let Some(key) = name.to_str() else {
        return false;
    };
    key.starts_with("KERM_") && key.ends_with("_API_TOKEN") && key.len() > "KERM__API_TOKEN".len()
}

/// Strips `kerm` credential environment variables from an external [`std::process::Command`]
/// before spawning so child processes (OS launchers, clipboard helpers) never inherit secrets.
pub fn strip_credential_env_vars(cmd: &mut std::process::Command) -> &mut std::process::Command {
    for key in CREDENTIAL_ENV_VARS {
        cmd.env_remove(key);
    }
    for (key, _) in std::env::vars_os() {
        if is_dynamic_service_token_var(&key) {
            cmd.env_remove(key);
        }
    }
    cmd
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

/// Summary of where stored credentials were removed during [`SecretStore::clear_token_for_service`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClearTokenReport {
    /// Whether at least one token entry was removed from the OS keyring.
    pub cleared_keyring: bool,
    /// Whether at least one token entry was removed from `<config_dir>/kerm/.env`.
    pub cleared_env_file: bool,
    /// Whether a token environment variable is still set in the current process environment.
    pub process_env_still_set: bool,
}

impl ClearTokenReport {
    /// Returns `true` if any persisted token was removed from the keyring or `.env` file.
    #[must_use]
    pub const fn cleared_any(&self) -> bool {
        self.cleared_keyring || self.cleared_env_file
    }
}

/// Manages token resolution, persistence, and clearing for `kerm` applications.
#[derive(Debug, Clone)]
pub struct SecretStore {
    paths: KermPaths,
    backend: AuthBackend,
    keyring: KeyringProvider,
    env: EnvSource,
    local_dotenv: LocalDotenv,
}

impl SecretStore {
    /// Creates a [`SecretStore`] using the given suite paths and backend preference.
    ///
    /// When `paths.use_os_keyring()` is `false` (isolated directories created via
    /// [`KermPaths::from_dir`]), the host OS keyring is disabled so tests never touch
    /// real OS credentials.
    #[must_use]
    pub const fn new(paths: KermPaths, backend: AuthBackend) -> Self {
        let keyring = if paths.use_os_keyring() {
            KeyringProvider::Native
        } else {
            KeyringProvider::Disabled
        };
        Self {
            paths,
            backend,
            keyring,
            env: EnvSource::Process,
            local_dotenv: LocalDotenv::Cwd,
        }
    }

    /// Creates an isolated [`SecretStore`] that never touches the OS keyring or CWD `./.env`.
    ///
    /// Token resolution checks only process environment variables and `<config_dir>/.env`;
    /// persistence and clearing operate exclusively on `<config_dir>/.env`.
    #[must_use]
    pub const fn isolated(paths: KermPaths) -> Self {
        Self {
            paths,
            backend: AuthBackend::Env,
            keyring: KeyringProvider::Disabled,
            env: EnvSource::Process,
            local_dotenv: LocalDotenv::Disabled,
        }
    }

    /// Returns the path to `<config_dir>/kerm/.env`.
    #[must_use]
    pub fn env_path(&self) -> std::path::PathBuf {
        self.paths.env_path()
    }

    /// Resolves an API token for `service` according to the configured [`AuthBackend`]:
    ///
    /// - `Env`: process env -> `./.env` -> `<config_dir>/kerm/.env`.
    /// - `Auto`: process env -> `./.env` -> OS keyring -> `<config_dir>/kerm/.env`.
    /// - `Keyring`: process env -> `./.env` -> OS keyring only.
    #[must_use]
    pub fn resolve_token(&self, service: &str) -> Option<String> {
        let svc_key = service_token_env_var(service);
        if let Some(val) = self.env.resolve_token(&svc_key) {
            return Some(val);
        }
        if let Some(local_path) = self.local_dotenv.path()
            && let Some(val) = lookup_dotenv_with_warn(local_path, &svc_key)
        {
            return Some(val);
        }
        if self.backend != AuthBackend::Env
            && let Some(val) = self.keyring.resolve_token(&svc_key)
        {
            return Some(val);
        }
        if self.backend == AuthBackend::Keyring {
            return None;
        }
        lookup_dotenv_with_warn(&self.paths.env_path(), &svc_key)
    }

    /// Persists `token` under `scope` using the configured backend.
    ///
    /// When saved to the OS keyring (`Auto` or `Keyring`), any stale entry for the same key
    /// is removed from `<config_dir>/kerm/.env` (deleting `.env` if empty while preserving
    /// unrelated keys).
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::SecretPersistenceRefused`] when writing `.env` into a shared
    /// temporary dir, [`CoreError::SecretBackendUnavailable`] when `AuthBackend::Keyring` is
    /// required and unavailable, or [`CoreError::Io`] / [`CoreError::DotenvParse`] on `.env`
    /// failure.
    pub fn save_token(&self, scope: &TokenScope, token: &BearerToken) -> Result<(), CoreError> {
        let key = scope.env_key();
        match self.backend {
            AuthBackend::Env => save_dotenv_token(&self.paths, token, |_| key),
            AuthBackend::Keyring => self.save_to_keyring_strict(&key, token),
            AuthBackend::Auto => self.save_auto_with_key(&key, token),
        }
    }

    /// Persists `token` for `service` without allowing a stale `KERM_<SERVICE>_API_TOKEN` entry
    /// to shadow the newly saved token on restart.
    ///
    /// If the active keyring or `<config_dir>/kerm/.env` already defines
    /// `KERM_<SERVICE>_API_TOKEN`, that key is updated in place (preserving any shared
    /// `KERM_API_TOKEN` for other services); otherwise the token is saved under
    /// [`ENV_TOKEN_GLOBAL`].
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::SecretPersistenceRefused`], [`CoreError::SecretBackendUnavailable`],
    /// [`CoreError::DotenvParse`], or [`CoreError::Io`] under the same conditions as
    /// [`Self::save_token`].
    pub fn save_token_for_service(
        &self,
        service: &str,
        token: &BearerToken,
    ) -> Result<(), CoreError> {
        let svc_key = service_token_env_var(service);
        match self.backend {
            AuthBackend::Env => save_dotenv_token(&self.paths, token, |existing| {
                if existing.contains_key(&svc_key) {
                    svc_key
                } else {
                    ENV_TOKEN_GLOBAL.to_owned()
                }
            }),
            AuthBackend::Keyring => {
                let store = self.keyring.open()?;
                let key = self.resolve_service_save_key(store.as_ref(), &svc_key);
                set_password(store.as_ref(), &key, token)?;
                self.cleanup_dotenv_after_keyring_save(&key);
                Ok(())
            }
            AuthBackend::Auto => self.save_auto_for_service(&svc_key, token),
        }
    }

    /// Removes stored tokens for `service` (both `KERM_<SERVICE>_API_TOKEN` and
    /// `KERM_API_TOKEN`, plus legacy `IK_API_TOKEN` in `.env`) from the OS keyring and
    /// `<config_dir>/kerm/.env`.
    ///
    /// Deletes `<config_dir>/kerm/.env` if no entries remain after removal, while preserving
    /// unrelated keys.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::SecretBackendUnavailable`] when `AuthBackend::Keyring` is forced
    /// and the OS keyring is unavailable, or [`CoreError::Io`] / [`CoreError::DotenvParse`] if
    /// `<config_dir>/kerm/.env` cannot be updated.
    pub fn clear_token_for_service(&self, service: &str) -> Result<ClearTokenReport, CoreError> {
        let svc_key = service_token_env_var(service);
        let cleared_keyring = self.keyring.clear_tokens(self.backend, &svc_key)?;
        let cleared_env_file = remove_dotenv_keys(
            &self.paths.env_path(),
            &[svc_key.as_str(), ENV_TOKEN_GLOBAL, ENV_TOKEN_LEGACY],
        )?;
        let process_env_still_set = self.env.resolve_token(&svc_key).is_some();

        Ok(ClearTokenReport {
            cleared_keyring,
            cleared_env_file,
            process_env_still_set,
        })
    }

    fn save_to_keyring_strict(&self, key: &str, token: &BearerToken) -> Result<(), CoreError> {
        let store = self.keyring.open()?;
        set_password(store.as_ref(), key, token)?;
        self.cleanup_dotenv_after_keyring_save(key);
        Ok(())
    }

    fn save_auto_with_key(&self, key: &str, token: &BearerToken) -> Result<(), CoreError> {
        match self.save_to_keyring_strict(key, token) {
            Ok(()) => Ok(()),
            Err(err) => {
                warn!(
                    error = %err,
                    "OS keyring unavailable while saving token; falling back to .env"
                );
                save_dotenv_token(&self.paths, token, |_| key.to_owned())
            }
        }
    }

    fn save_auto_for_service(&self, svc_key: &str, token: &BearerToken) -> Result<(), CoreError> {
        match self.keyring.open() {
            Ok(store) => {
                let key = self.resolve_service_save_key(store.as_ref(), svc_key);
                match set_password(store.as_ref(), &key, token) {
                    Ok(()) => {
                        self.cleanup_dotenv_after_keyring_save(&key);
                        return Ok(());
                    }
                    Err(err) => {
                        warn!(
                            error = %err,
                            "OS keyring write failed while saving token; falling back to .env"
                        );
                    }
                }
            }
            Err(err) => {
                warn!(
                    error = %err,
                    "OS keyring unavailable while saving token; falling back to .env"
                );
            }
        }
        save_dotenv_token(&self.paths, token, |existing| {
            if existing.contains_key(svc_key) {
                svc_key.to_owned()
            } else {
                ENV_TOKEN_GLOBAL.to_owned()
            }
        })
    }

    fn resolve_service_save_key(
        &self,
        store: &keyring_core::CredentialStore,
        svc_key: &str,
    ) -> String {
        let in_keyring = match get_password(store, svc_key) {
            Ok(Some(_)) => true,
            Ok(None) => false,
            Err(err) => {
                warn!(
                    key = svc_key,
                    error = %err,
                    "failed to inspect OS keyring while selecting save key"
                );
                false
            }
        };
        let in_dotenv = match read_dotenv_map(&self.paths.env_path()) {
            Ok(map) => map.contains_key(svc_key),
            Err(err) => {
                warn!(
                    filename = %crate::log_filename(&self.paths.env_path()),
                    error = %err,
                    "failed to inspect .env while selecting keyring key"
                );
                false
            }
        };
        if in_keyring || in_dotenv {
            svc_key.to_owned()
        } else {
            ENV_TOKEN_GLOBAL.to_owned()
        }
    }

    fn cleanup_dotenv_after_keyring_save(&self, key: &str) {
        if let Err(err) = remove_dotenv_keys(&self.paths.env_path(), &[key]) {
            warn!(
                filename = %crate::log_filename(&self.paths.env_path()),
                error = %err,
                "token saved to OS keyring, but failed to clean up stale .env entry"
            );
        }
    }
}

#[cfg(test)]
mod tests;
