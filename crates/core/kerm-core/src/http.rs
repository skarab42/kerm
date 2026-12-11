//! Shared HTTP client construction, `Retry-After` parsing, and API error payload types.

use std::time::Duration;

use reqwest::header::HeaderMap;
use serde::Deserialize;

use crate::CoreError;

/// Structured error body nested inside REST error envelopes (`{ "error": { "code", "description" } }`).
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

/// Returns a hardened `reqwest::ClientBuilder` enforcing HTTPS-only requests, no automatic
/// redirects, and standard `kerm` `User-Agent` and timeout settings.
pub fn http_client_builder(user_agent: &str, timeout: Duration) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .user_agent(user_agent)
        .timeout(timeout)
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
}

/// Builds a TLS-hardened `reqwest::Client` (`https_only`, no redirects) with standard `kerm`
/// timeouts and `User-Agent`.
///
/// # Errors
///
/// Returns [`CoreError::Http`] if the underlying TLS or client builder fails.
pub fn build_http_client(
    user_agent: &str,
    timeout: Duration,
) -> Result<reqwest::Client, CoreError> {
    let client = http_client_builder(user_agent, timeout).build()?;
    Ok(client)
}

#[cfg(test)]
mod tests {
    use std::{
        future::Future,
        pin::pin,
        task::{Context, Poll, Waker},
        time::Duration,
    };

    use reqwest::header::{HeaderMap, HeaderValue, RETRY_AFTER};

    use super::{ApiEnvelopeError, build_http_client, parse_retry_after};

    #[test]
    fn build_http_client_rejects_plaintext_http_urls() -> Result<(), crate::CoreError> {
        let client = build_http_client("kerm-test/0.1", Duration::from_secs(5))?;
        let mut fut = pin!(client.get("http://127.0.0.1:1/test").send());
        let mut cx = Context::from_waker(Waker::noop());
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(Err(err)) => {
                assert!(
                    err.is_builder() || err.to_string().contains("https"),
                    "expected https_only rejection, got: {err}"
                );
            }
            other => {
                assert!(
                    matches!(other, Poll::Ready(Err(_))),
                    "expected immediate error for plaintext http URL"
                );
            }
        }
        Ok(())
    }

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
    fn decodes_api_envelope_error_payloads() -> Result<(), serde_json::Error> {
        let full: ApiEnvelopeError =
            serde_json::from_str(r#"{"code":"not_authorized","description":"missing scope"}"#)?;
        assert_eq!(full.code.as_deref(), Some("not_authorized"));
        assert_eq!(full.description.as_deref(), Some("missing scope"));

        let empty: ApiEnvelopeError = serde_json::from_str("{}")?;
        assert_eq!(empty.code, None);
        assert_eq!(empty.description, None);
        Ok(())
    }
}
