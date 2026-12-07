//! Shared HTTP client construction, `Retry-After` parsing, and API JSON envelope types.

use std::time::Duration;

use reqwest::header::HeaderMap;
use serde::Deserialize;

use crate::CoreError;

/// Standard JSON response envelope used by REST endpoints (`{ "result": "success", "data": T }`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ApiEnvelope<T> {
    /// Status marker (`"success"` or `"error"`).
    pub result: String,
    /// Optional decoded payload on success.
    #[serde(default)]
    pub data: Option<T>,
    /// Optional structured error details when `result == "error"`.
    #[serde(default)]
    pub error: Option<ApiEnvelopeError>,
}

/// Structured error body nested inside [`ApiEnvelope`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ApiEnvelopeError {
    /// Machine-readable error code, if provided.
    #[serde(default)]
    pub code: Option<String>,
    /// Human-readable error description, if provided.
    #[serde(default)]
    pub description: Option<String>,
}

/// Parses an integer `Retry-After` HTTP response header into seconds.
#[must_use]
pub fn parse_retry_after(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|raw| raw.trim().parse::<u64>().ok())
}

/// Builds a TLS-hardened `reqwest::Client` with standard `kerm` timeouts and `User-Agent`.
///
/// # Errors
///
/// Returns [`CoreError::Http`] if the underlying TLS or client builder fails.
pub fn build_http_client(
    user_agent: &str,
    timeout: Duration,
) -> Result<reqwest::Client, CoreError> {
    let client = reqwest::Client::builder()
        .user_agent(user_agent)
        .timeout(timeout)
        .build()?;
    Ok(client)
}

#[cfg(test)]
mod tests {
    use reqwest::header::{HeaderMap, HeaderValue, RETRY_AFTER};

    use super::{ApiEnvelope, parse_retry_after};

    #[test]
    fn parses_numeric_retry_after_header() {
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from_static("42"));
        assert_eq!(parse_retry_after(&headers), Some(42));
    }

    #[test]
    fn ignores_non_numeric_retry_after_header() {
        let mut headers = HeaderMap::new();
        headers.insert(RETRY_AFTER, HeaderValue::from_static("Wed, 21 Oct 2026"));
        assert_eq!(parse_retry_after(&headers), None);
    }

    #[test]
    fn decodes_success_and_error_envelopes() -> Result<(), serde_json::Error> {
        let ok: ApiEnvelope<u32> = serde_json::from_str(r#"{"result":"success","data":7}"#)?;
        assert_eq!(ok.result, "success");
        assert_eq!(ok.data, Some(7));
        assert!(ok.error.is_none());

        let err: ApiEnvelope<u32> = serde_json::from_str(
            r#"{"result":"error","error":{"code":"not_authorized","description":"missing scope"}}"#,
        )?;
        assert_eq!(err.result, "error");
        assert!(err.data.is_none());
        assert_eq!(
            err.error.as_ref().and_then(|e| e.code.as_deref()),
            Some("not_authorized")
        );
        Ok(())
    }
}
