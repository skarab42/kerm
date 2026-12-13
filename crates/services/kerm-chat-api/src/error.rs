//! Typed error definitions for [`crate`].

use thiserror::Error;

/// Error returned by Infomaniak kChat HTTP API operations.
#[derive(Debug, Error)]
pub enum ApiError {
    /// Input failed pre-transport validation (subdomain, UUID, token, or bounds).
    #[error("invalid input for {field}: {reason}")]
    InvalidInput {
        /// Name of the invalid field or parameter.
        field: &'static str,
        /// Human-readable validation failure reason.
        reason: String,
    },

    /// URL construction failed.
    #[error("failed to construct request URL: {0}")]
    InvalidUrl(#[from] url::ParseError),

    /// Underlying HTTP transport error.
    #[error("HTTP transport error: {0}")]
    Transport(#[from] reqwest::Error),

    /// Server rejected the request due to rate limiting (`429 Too Many Requests`).
    #[error("rate limited by kChat API (retry after {retry_after_secs:?}s)")]
    RateLimited {
        /// Optional `Retry-After` delay in seconds reported by the server.
        retry_after_secs: Option<u64>,
    },

    /// Server rejected the credentials (`401 Unauthorized`).
    #[error("authentication failed with HTTP 401")]
    Unauthorized {
        /// Optional machine-readable error code (`invalid_token`, `expired_token`, `not_authorized`, etc.).
        code: Option<String>,
        /// Optional server diagnostic description (never contains credentials).
        reason: Option<String>,
    },

    /// Server refused permission for the requested resource or action (`403 Forbidden`).
    #[error("access forbidden with HTTP 403")]
    Forbidden {
        /// Optional machine-readable error code (`not_authorized`, `api.context.permissions.app_error`, etc.).
        code: Option<String>,
        /// Optional server diagnostic description (never contains credentials).
        reason: Option<String>,
    },

    /// Server returned a non-2xx HTTP status code.
    #[error("kChat API returned HTTP {status}: {message}")]
    HttpStatus {
        /// HTTP status code.
        status: u16,
        /// Truncated diagnostic response message (never contains credentials).
        message: String,
    },

    /// Response payload failed JSON deserialization or schema validation.
    #[error("failed to decode chat API response: {0}")]
    Decode(#[from] serde_json::Error),

    /// Shared `kerm-core` error (token validation, HTTP setup, etc.).
    #[error(transparent)]
    Core(#[from] kerm_core::CoreError),
}

impl ApiError {
    /// Helper to build an [`ApiError::InvalidInput`] with owned reason text.
    #[must_use]
    pub fn invalid_input(field: &'static str, reason: impl Into<String>) -> Self {
        Self::InvalidInput {
            field,
            reason: reason.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ApiError;

    #[test]
    fn invalid_input_formats_field_and_reason() {
        let error = ApiError::invalid_input("subdomain", "must be a valid DNS label");

        assert_eq!(
            error.to_string(),
            "invalid input for subdomain: must be a valid DNS label"
        );
    }
}
