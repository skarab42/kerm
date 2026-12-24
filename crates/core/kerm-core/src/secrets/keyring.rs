//! Cross-platform OS keyring wrapper built on `keyring-core`.

use std::sync::Arc;

use keyring_core::{CredentialStore, Error as KeyringError};
use tracing::warn;

use super::ENV_TOKEN_GLOBAL;
use crate::{AuthBackend, BearerToken, CoreError, config::SUITE_DIR_NAME};

/// Service identifier registered in the OS keyring for all `kerm` tokens.
pub(super) const KEYRING_SERVICE: &str = SUITE_DIR_NAME;

/// Strategy for obtaining a `keyring-core` credential store.
#[derive(Debug, Clone)]
pub(super) enum KeyringProvider {
    /// Use the host OS native credential store.
    Native,
    /// Host OS keyring disabled for isolated directory paths (`KermPaths::from_dir` / `--config-dir`).
    Disabled,
    /// Use an injected store (used by tests with `keyring_core::mock::Store`).
    #[cfg(any(test, feature = "test-utils"))]
    Custom(Arc<CredentialStore>),
    /// Simulate an unavailable OS keyring (used by tests).
    #[cfg(any(test, feature = "test-utils"))]
    Unavailable(String),
}

impl KeyringProvider {
    pub(super) fn open(&self) -> Result<Arc<CredentialStore>, CoreError> {
        match self {
            Self::Native => native_store(),
            Self::Disabled => Err(unavailable(
                "OS keyring disabled for isolated directory paths".to_owned(),
            )),
            #[cfg(any(test, feature = "test-utils"))]
            Self::Custom(store) => Ok(Arc::clone(store)),
            #[cfg(any(test, feature = "test-utils"))]
            Self::Unavailable(reason) => Err(unavailable(reason.clone())),
        }
    }

    pub(super) fn resolve_token(&self, svc_key: &str) -> Option<String> {
        if matches!(self, Self::Disabled) {
            return None;
        }
        let store = match self.open() {
            Ok(store) => store,
            Err(err) => {
                warn!(error = %err, "OS keyring unavailable while resolving token");
                return None;
            }
        };
        for key in [svc_key, ENV_TOKEN_GLOBAL] {
            match get_password(store.as_ref(), key) {
                Ok(Some(val)) => return Some(val),
                Ok(None) => {}
                Err(err) => {
                    warn!(key, error = %err, "failed to read token from OS keyring");
                    return None;
                }
            }
        }
        None
    }

    pub(super) fn clear_tokens(
        &self,
        backend: AuthBackend,
        svc_key: &str,
    ) -> Result<bool, CoreError> {
        if backend == AuthBackend::Env
            || (matches!(self, Self::Disabled) && backend != AuthBackend::Keyring)
        {
            return Ok(false);
        }
        let store = match self.open() {
            Ok(store) => store,
            Err(err) if backend == AuthBackend::Keyring => return Err(err),
            Err(err) => {
                warn!(error = %err, "OS keyring unavailable while clearing token");
                return Ok(false);
            }
        };
        let mut cleared = false;
        for key in [svc_key, ENV_TOKEN_GLOBAL] {
            match delete_password(store.as_ref(), key) {
                Ok(deleted) => cleared |= deleted,
                Err(err) if backend == AuthBackend::Keyring => return Err(err),
                Err(err) => {
                    warn!(key, error = %err, "failed to delete token from OS keyring");
                }
            }
        }
        Ok(cleared)
    }
}

pub(super) fn get_password(
    store: &CredentialStore,
    account: &str,
) -> Result<Option<String>, CoreError> {
    let entry = store
        .build(KEYRING_SERVICE, account, None)
        .map_err(map_keyring_error)?;
    match entry.get_password() {
        Ok(password) => {
            let trimmed = password.trim().to_owned();
            Ok((!trimmed.is_empty()).then_some(trimmed))
        }
        Err(KeyringError::NoEntry) => Ok(None),
        Err(err) => Err(map_keyring_error(err)),
    }
}

pub(super) fn set_password(
    store: &CredentialStore,
    account: &str,
    token: &BearerToken,
) -> Result<(), CoreError> {
    let entry = store
        .build(KEYRING_SERVICE, account, None)
        .map_err(map_keyring_error)?;
    entry
        .set_password(token.expose_secret())
        .map_err(map_keyring_error)
}

pub(super) fn delete_password(store: &CredentialStore, account: &str) -> Result<bool, CoreError> {
    let entry = store
        .build(KEYRING_SERVICE, account, None)
        .map_err(map_keyring_error)?;
    match entry.delete_credential() {
        Ok(()) => Ok(true),
        Err(KeyringError::NoEntry) => Ok(false),
        Err(err) => Err(map_keyring_error(err)),
    }
}

pub(super) fn unavailable(reason: impl Into<String>) -> CoreError {
    CoreError::SecretBackendUnavailable {
        backend: "keyring",
        reason: reason.into(),
    }
}

/// Converts a `keyring-core` error into [`CoreError::SecretBackendUnavailable`]
/// without ever exposing raw credential bytes from `BadEncoding` or `BadDataFormat`.
fn map_keyring_error(err: KeyringError) -> CoreError {
    let reason = match err {
        KeyringError::PlatformFailure(inner) => format!("platform failure: {inner}"),
        KeyringError::NoStorageAccess(inner) => format!("no storage access: {inner}"),
        KeyringError::NoEntry => "credential not found".to_owned(),
        KeyringError::BadEncoding(_) => "stored credential is not valid UTF-8".to_owned(),
        KeyringError::BadDataFormat(_, _) => "stored credential data is malformed".to_owned(),
        KeyringError::BadStoreFormat(msg) => format!("credential store format error: {msg}"),
        KeyringError::TooLong(attr, limit) => {
            format!("attribute '{attr}' exceeds platform limit ({limit})")
        }
        KeyringError::Invalid(attr, msg) => format!("invalid attribute '{attr}': {msg}"),
        KeyringError::Ambiguous(items) => {
            format!("multiple matching credentials found ({})", items.len())
        }
        KeyringError::NoDefaultStore => "no default credential store configured".to_owned(),
        KeyringError::NotSupportedByStore(msg) => format!("operation not supported: {msg}"),
        _ => "unexpected keyring backend error".to_owned(),
    };
    unavailable(reason)
}

#[cfg(target_os = "windows")]
fn native_store() -> Result<Arc<CredentialStore>, CoreError> {
    let store: Arc<CredentialStore> =
        windows_native_keyring_store::Store::new().map_err(map_keyring_error)?;
    Ok(store)
}

#[cfg(target_os = "macos")]
fn native_store() -> Result<Arc<CredentialStore>, CoreError> {
    let store: Arc<CredentialStore> =
        apple_native_keyring_store::keychain::Store::new().map_err(map_keyring_error)?;
    Ok(store)
}

#[cfg(target_os = "linux")]
#[expect(
    clippy::unnecessary_wraps,
    reason = "matches fallible native_store signature across all target OSes"
)]
fn native_store() -> Result<Arc<CredentialStore>, CoreError> {
    let store: Arc<CredentialStore> = super::linux_store::LinuxSecretServiceStore::new();
    Ok(store)
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn native_store() -> Result<Arc<CredentialStore>, CoreError> {
    Err(unavailable("OS keyring is not supported on this platform"))
}
