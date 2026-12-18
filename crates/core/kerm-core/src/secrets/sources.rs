//! Injectable process-env and working-directory `.env` sources for [`super::SecretStore`].

use std::{fmt, path::Path};

use super::{ENV_TOKEN_GLOBAL, ENV_TOKEN_LEGACY};

#[cfg(any(test, feature = "test-utils"))]
type EnvLookup = std::sync::Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// Source of process environment variables inspected by [`super::SecretStore`].
#[derive(Clone)]
pub(super) enum EnvSource {
    /// Read from the live process environment (`std::env::var`).
    Process,
    /// Read from an injected lookup closure (used in tests to isolate from host env).
    #[cfg(any(test, feature = "test-utils"))]
    Custom(EnvLookup),
}

impl fmt::Debug for EnvSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Process => f.write_str("Process"),
            #[cfg(any(test, feature = "test-utils"))]
            Self::Custom(_) => f.write_str("Custom(<fn>)"),
        }
    }
}

impl EnvSource {
    #[cfg(any(test, feature = "test-utils"))]
    pub(super) fn empty() -> Self {
        Self::Custom(std::sync::Arc::new(|_| None))
    }

    fn read_var(&self, name: &str) -> Option<String> {
        let raw = match self {
            Self::Process => std::env::var(name).ok(),
            #[cfg(any(test, feature = "test-utils"))]
            Self::Custom(lookup) => lookup(name),
        };
        raw.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
    }

    pub(super) fn resolve_token(&self, svc_key: &str) -> Option<String> {
        self.read_var(svc_key)
            .or_else(|| self.read_var(ENV_TOKEN_GLOBAL))
            .or_else(|| self.read_var(ENV_TOKEN_LEGACY))
    }
}

/// Strategy for locating the working-directory `.env` file checked during token resolution.
#[derive(Debug, Clone)]
pub(super) enum LocalDotenv {
    /// Check `./.env` relative to the current working directory.
    Cwd,
    /// Never check a local working-directory `.env` file (used by isolated config mode).
    Disabled,
    /// Check an explicit path (or skip local `.env` lookup when `None`).
    #[cfg(any(test, feature = "test-utils"))]
    Path(Option<std::path::PathBuf>),
}

impl LocalDotenv {
    pub(super) fn path(&self) -> Option<&Path> {
        match self {
            Self::Cwd => Some(Path::new(".env")),
            Self::Disabled => None,
            #[cfg(any(test, feature = "test-utils"))]
            Self::Path(path) => path.as_deref(),
        }
    }
}

#[cfg(any(test, feature = "test-utils"))]
impl super::SecretStore {
    /// Creates a [`SecretStore`](super::SecretStore) backed by an injected `keyring-core`
    /// credential store, isolated from the live process environment and working-directory `./.env`.
    #[must_use]
    pub fn with_keyring_store(
        paths: crate::KermPaths,
        backend: crate::AuthBackend,
        store: std::sync::Arc<keyring_core::CredentialStore>,
    ) -> Self {
        Self {
            paths,
            backend,
            keyring: super::KeyringProvider::Custom(store),
            env: EnvSource::empty(),
            local_dotenv: LocalDotenv::Path(None),
        }
    }

    /// Creates a [`SecretStore`](super::SecretStore) backed by a fresh in-memory mock keyring
    /// store, isolated from the live process environment and working-directory `./.env`.
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::SecretBackendUnavailable`](crate::CoreError::SecretBackendUnavailable)
    /// if the in-memory mock store fails to initialize.
    pub fn with_mock_keyring(
        paths: crate::KermPaths,
        backend: crate::AuthBackend,
    ) -> Result<Self, crate::CoreError> {
        let store: std::sync::Arc<keyring_core::CredentialStore> = keyring_core::mock::Store::new()
            .map_err(|err| crate::CoreError::SecretBackendUnavailable {
                backend: "keyring",
                reason: err.to_string(),
            })?;
        Ok(Self::with_keyring_store(paths, backend, store))
    }

    /// Creates a [`SecretStore`](super::SecretStore) whose OS keyring backend always reports
    /// unavailable, isolated from the live process environment and working-directory `./.env`.
    #[must_use]
    pub fn with_unavailable_keyring(
        paths: crate::KermPaths,
        backend: crate::AuthBackend,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            paths,
            backend,
            keyring: super::KeyringProvider::Unavailable(reason.into()),
            env: EnvSource::empty(),
            local_dotenv: LocalDotenv::Path(None),
        }
    }

    /// Overrides the process environment lookup used during token resolution and clearing.
    #[must_use]
    pub fn with_env_lookup(
        mut self,
        lookup: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.env = EnvSource::Custom(std::sync::Arc::new(lookup));
        self
    }

    /// Overrides the working-directory `.env` path checked during token resolution.
    #[must_use]
    pub fn with_local_dotenv(mut self, path: Option<std::path::PathBuf>) -> Self {
        self.local_dotenv = LocalDotenv::Path(path);
        self
    }
}
