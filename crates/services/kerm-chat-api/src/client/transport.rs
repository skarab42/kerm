//! Low-level HTTP request execution, status classification, and bounded body reading.

use kerm_core::ApiEnvelopeError;
use reqwest::{RequestBuilder, StatusCode};
use serde::Deserialize;
use tracing::debug;

use crate::ApiError;

/// Maximum diagnostic body snippet length included in [`ApiError::HttpStatus`].
const MAX_ERROR_BODY_LEN: usize = 256;

/// Sends a single HTTP request, maps non-2xx responses into [`ApiError`], and reads the body.
pub(super) async fn execute_once(
    request: RequestBuilder,
    max_bytes: Option<usize>,
    truncate_at_limit: bool,
) -> Result<Vec<u8>, ApiError> {
    let mut response = request.send().await?;
    let status = response.status();

    if status == StatusCode::UNAUTHORIZED {
        let bytes = read_error_bytes(response).await;
        let (code, reason) = extract_error_details(&bytes);
        return Err(ApiError::Unauthorized { code, reason });
    }

    if status == StatusCode::FORBIDDEN {
        let bytes = read_error_bytes(response).await;
        let (code, reason) = extract_error_details(&bytes);
        return Err(ApiError::Forbidden { code, reason });
    }

    if status == StatusCode::TOO_MANY_REQUESTS {
        let retry_after_secs = kerm_core::parse_retry_after(response.headers());
        return Err(ApiError::RateLimited { retry_after_secs });
    }

    if !status.is_success() {
        let bytes = read_error_bytes(response).await;
        let snippet = String::from_utf8_lossy(&bytes);
        let message = snippet.chars().take(MAX_ERROR_BODY_LEN).collect();
        return Err(ApiError::HttpStatus {
            status: status.as_u16(),
            message,
        });
    }

    read_response_body(&mut response, max_bytes, truncate_at_limit).await
}

async fn read_error_bytes(response: reqwest::Response) -> Vec<u8> {
    match response.bytes().await {
        Ok(bytes) => bytes.to_vec(),
        Err(err) => {
            debug!(%err, "failed to read error response body");
            Vec::new()
        }
    }
}

async fn read_response_body(
    response: &mut reqwest::Response,
    max_bytes: Option<usize>,
    truncate_at_limit: bool,
) -> Result<Vec<u8>, ApiError> {
    if let Some(limit) = max_bytes
        && !truncate_at_limit
        && response
            .content_length()
            .is_some_and(|len| len > limit as u64)
    {
        return Err(ApiError::invalid_input(
            "response",
            format!("response exceeds maximum allowed size of {limit} bytes"),
        ));
    }

    let mut out = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if let Some(limit) = max_bytes {
            let remaining = limit.saturating_sub(out.len());
            if chunk.len() > remaining {
                if truncate_at_limit {
                    out.extend_from_slice(&chunk[..remaining]);
                    break;
                }
                return Err(ApiError::invalid_input(
                    "response",
                    format!("response exceeds maximum allowed size of {limit} bytes"),
                ));
            }
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

#[derive(Deserialize)]
struct ErrorBody {
    #[serde(default)]
    error: Option<ApiEnvelopeError>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    message: Option<String>,
}

/// Extracts `(code, reason)` from either Infomaniak (`{ error: { code, description } }`)
/// or Mattermost (`{ id, message }`) JSON error bodies.
fn extract_error_details(bytes: &[u8]) -> (Option<String>, Option<String>) {
    let Ok(body) = serde_json::from_slice::<ErrorBody>(bytes) else {
        return (None, None);
    };

    if let Some(err) = body.error
        && (err.code.is_some() || err.description.is_some())
    {
        return (err.code, err.description);
    }

    (body.id, body.message)
}

#[cfg(test)]
mod tests {
    use super::extract_error_details;

    #[test]
    fn extracts_nested_error_top_level_fallback_and_non_json() {
        assert_eq!(
            extract_error_details(
                br#"{"result":"error","error":{"code":"not_authorized","description":"Expired"}}"#
            ),
            (
                Some("not_authorized".to_owned()),
                Some("Expired".to_owned())
            )
        );
        assert_eq!(
            extract_error_details(br#"{"error":{},"id":"mm.err","message":"Denied"}"#),
            (Some("mm.err".to_owned()), Some("Denied".to_owned()))
        );
        assert_eq!(
            extract_error_details(br#"{"id":"mm.err","message":"Denied"}"#),
            (Some("mm.err".to_owned()), Some("Denied".to_owned()))
        );
        assert_eq!(extract_error_details(b"<html>401</html>"), (None, None));
    }
}
