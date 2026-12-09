//! Typed error definitions for [`crate`].

use thiserror::Error;

/// Error returned by shared `kerm-core` operations.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Input failed pre-transport validation.
    #[error("invalid input for {field}: {reason}")]
    InvalidInput {
        /// Name of the invalid field or parameter.
        field: &'static str,
        /// Human-readable validation failure reason.
        reason: String,
    },

    /// Filesystem I/O error.
    #[error("filesystem I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Failed to parse TOML configuration.
    #[error("failed to parse TOML configuration: {0}")]
    TomlDeserialize(#[from] toml::de::Error),

    /// Failed to serialize TOML configuration.
    #[error("failed to serialize TOML configuration: {0}")]
    TomlSerialize(#[from] toml::ser::Error),

    /// Failed to parse `.env` file syntax (raw line content is redacted to protect secrets).
    #[error("malformed .env syntax near column {column}")]
    DotenvParse {
        /// 0-based column offset reported by the `.env` parser.
        column: usize,
    },

    /// Refused to persist secrets in an insecure or temporary location.
    #[error("refusing to persist secret into shared temporary directory")]
    SecretPersistenceRefused,

    /// Requested secret backend is not available on this system.
    #[error("secret storage backend '{backend}' is unavailable: {reason}")]
    SecretBackendUnavailable {
        /// Backend identifier (`keyring`, `env`, etc.).
        backend: &'static str,
        /// Human-readable diagnostic reason.
        reason: String,
    },

    /// Underlying HTTP client construction or transport error.
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
}

impl CoreError {
    /// Helper to build a [`CoreError::InvalidInput`] with owned reason text.
    #[must_use]
    pub fn invalid_input(field: &'static str, reason: impl Into<String>) -> Self {
        Self::InvalidInput {
            field,
            reason: reason.into(),
        }
    }
}
