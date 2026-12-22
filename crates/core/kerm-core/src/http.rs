//! Shared HTTP client construction, `Retry-After` parsing, and API error payload types.

use std::time::Duration;

use reqwest::header::HeaderMap;
use serde::Deserialize;
use thiserror::Error;

use crate::CoreError;

/// Failure while reading a bounded HTTP response body.
#[derive(Debug, Error)]
pub enum BoundedBodyError {
    /// Underlying HTTP stream read error.
    #[error("HTTP response body read failed: {0}")]
    Http(#[from] reqwest::Error),
    /// Response body exceeded the configured byte cap.
    #[error("response exceeds maximum allowed size of {max_bytes} bytes")]
    TooLarge {
        /// Maximum permitted payload size in bytes.
        max_bytes: usize,
    },
}

/// Streams an HTTP response body into memory up to `max_bytes`.
///
/// When `truncate_at_limit` is `false`, returns [`BoundedBodyError::TooLarge`] as soon as
/// `Content-Length` or the streamed byte count exceeds `max_bytes`.
/// When `truncate_at_limit` is `true`, stops reading as soon as `max_bytes` bytes have been
/// collected and returns the truncated prefix.
///
/// # Errors
///
/// Returns [`BoundedBodyError::Http`] on transport/stream errors, or
/// [`BoundedBodyError::TooLarge`] when `truncate_at_limit` is `false` and the body exceeds
/// `max_bytes`.
pub async fn read_response_body_bounded(
    response: &mut reqwest::Response,
    max_bytes: usize,
    truncate_at_limit: bool,
) -> Result<Vec<u8>, BoundedBodyError> {
    if truncate_at_limit && max_bytes == 0 {
        return Ok(Vec::new());
    }
    if !truncate_at_limit
        && let Some(len) = response.content_length()
        && usize::try_from(len).map_or(true, |n| n > max_bytes)
    {
        return Err(BoundedBodyError::TooLarge { max_bytes });
    }

    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        let remaining = max_bytes.saturating_sub(out.len());
        if chunk.len() > remaining {
            if truncate_at_limit {
                out.extend_from_slice(&chunk[..remaining]);
                break;
            }
            return Err(BoundedBodyError::TooLarge { max_bytes });
        }
        out.extend_from_slice(&chunk);
        if truncate_at_limit && out.len() >= max_bytes {
            break;
        }
    }
    Ok(out)
}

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
    use tokio::{io::AsyncWriteExt, net::TcpListener};

    use super::{
        ApiEnvelopeError, BoundedBodyError, build_http_client, parse_retry_after,
        read_response_body_bounded,
    };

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

    #[tokio::test]
    async fn read_response_body_bounded_aborts_and_truncates_oversized_chunked_streams()
    -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut req_buf = [0_u8; 512];
                if tokio::io::AsyncReadExt::read(&mut stream, &mut req_buf)
                    .await
                    .is_err()
                {
                    continue;
                }
                let headers = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
                if stream.write_all(headers.as_bytes()).await.is_err() {
                    continue;
                }
                // Stream 64-byte chunks; client must abort/truncate at 100 bytes without waiting
                // for the final chunk.
                let chunk = format!("40\r\n{}\r\n", "a".repeat(64));
                for _ in 0..8 {
                    if stream.write_all(chunk.as_bytes()).await.is_err()
                        || stream.flush().await.is_err()
                    {
                        break;
                    }
                }
            }
        });

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()?;
        let url = format!("http://{addr}/stream");

        let mut strict_resp = client.get(&url).send().await?;
        let err = read_response_body_bounded(&mut strict_resp, 100, false).await;
        assert!(matches!(
            err,
            Err(BoundedBodyError::TooLarge { max_bytes: 100 })
        ));

        let mut trunc_resp = client.get(&url).send().await?;
        let prefix = read_response_body_bounded(&mut trunc_resp, 100, true).await?;
        assert_eq!(prefix.len(), 100);
        assert!(prefix.iter().all(|&b| b == b'a'));

        server.abort();
        Ok(())
    }
}
