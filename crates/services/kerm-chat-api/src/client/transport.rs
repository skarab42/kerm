//! Low-level HTTP request execution, status classification, and bounded body reading.

use kerm_core::{ApiEnvelopeError, BoundedBodyError, read_response_body_bounded};
use reqwest::{RequestBuilder, StatusCode};
use serde::Deserialize;
use tracing::debug;

use crate::ApiError;

/// Maximum diagnostic body snippet length included in [`ApiError::HttpStatus`].
const MAX_ERROR_BODY_LEN: usize = 256;

/// Hard upper bound for error response bodies read for diagnostic/envelope extraction (`16 KiB`).
const MAX_ERROR_BODY_BYTES: usize = 16 * 1024;

/// Sends a single HTTP request, maps non-2xx responses into [`ApiError`], and reads the body.
pub(super) async fn execute_once(
    request: RequestBuilder,
    max_bytes: usize,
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

async fn read_error_bytes(mut response: reqwest::Response) -> Vec<u8> {
    match read_response_body_bounded(&mut response, MAX_ERROR_BODY_BYTES, true).await {
        Ok(bytes) => bytes,
        Err(err) => {
            debug!(%err, "failed to read error response body");
            Vec::new()
        }
    }
}

async fn read_response_body(
    response: &mut reqwest::Response,
    max_bytes: usize,
    truncate_at_limit: bool,
) -> Result<Vec<u8>, ApiError> {
    read_response_body_bounded(response, max_bytes, truncate_at_limit)
        .await
        .map_err(|err| match err {
            BoundedBodyError::Http(http) => ApiError::from(http),
            BoundedBodyError::TooLarge { max_bytes } => ApiError::invalid_input(
                "response",
                format!("response exceeds maximum allowed size of {max_bytes} bytes"),
            ),
        })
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
    use std::time::Duration;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::{MAX_ERROR_BODY_LEN, execute_once, extract_error_details};
    use crate::ApiError;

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

    fn spawn_oversized_chunked_server(
        listener: TcpListener,
        statuses: &'static [&'static str],
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            for status in statuses {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut req_buf = [0_u8; 512];
                if stream.read(&mut req_buf).await.is_err() {
                    continue;
                }
                let headers = format!("{status}\r\nTransfer-Encoding: chunked\r\n\r\n");
                if stream.write_all(headers.as_bytes()).await.is_err() {
                    continue;
                }
                let chunk = format!("{:x}\r\n{}\r\n", 4096, "x".repeat(4096));
                for _ in 0..16 {
                    if stream.write_all(chunk.as_bytes()).await.is_err()
                        || stream.flush().await.is_err()
                    {
                        break;
                    }
                }
            }
        })
    }

    #[tokio::test]
    async fn execute_once_aborts_oversized_chunked_json_and_truncates_oversized_error_body()
    -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let server = spawn_oversized_chunked_server(
            listener,
            &["HTTP/1.1 200 OK", "HTTP/1.1 500 Internal Server Error"],
        );

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()?;
        let url = format!("http://{addr}/api/v4/test");

        let json_res = execute_once(client.get(&url), 1024, false).await;
        assert!(
            matches!(
                json_res,
                Err(ApiError::InvalidInput {
                    field: "response",
                    ..
                })
            ),
            "expected InvalidInput for oversized chunked 200 body, got {json_res:?}"
        );

        let err_res = execute_once(client.get(&url), 1024, false).await;
        match err_res {
            Err(ApiError::HttpStatus { status, message }) => {
                assert_eq!(status, 500);
                assert_eq!(message.chars().count(), MAX_ERROR_BODY_LEN);
                assert!(message.chars().all(|c| c == 'x'));
            }
            other => return Err(format!("expected HttpStatus 500, got {other:?}").into()),
        }

        server.abort();
        Ok(())
    }
}
