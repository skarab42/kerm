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
}

#[cfg(test)]
mod tests {
    use super::ApiError;

    #[test]
    fn invalid_input_formats_field_and_reason() {
        let error = ApiError::InvalidInput {
            field: "subdomain",
            reason: "must be a valid DNS label".to_owned(),
        };

        assert_eq!(
            error.to_string(),
            "invalid input for subdomain: must be a valid DNS label"
        );
    }
}
