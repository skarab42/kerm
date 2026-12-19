//! Unauthenticated external image streaming downloader with strict byte-size caps.

use std::time::Duration;

use thiserror::Error;
use tracing::debug;

/// Maximum bytes downloaded for unauthenticated external thumbnail preview (10 `MiB`).
pub const MAX_EXTERNAL_IMAGE_BYTES: usize = 10 * 1024 * 1024;

const EXTERNAL_IMAGE_TIMEOUT: Duration = Duration::from_secs(15);

/// Failure reasons when fetching an unauthenticated external preview image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ExternalImageError {
    /// Network, DNS, TLS, or timeout error before receiving a response.
    #[error("external image network request failed")]
    Network,
    /// Server returned a non-2xx HTTP status code.
    #[error("external image server returned non-success status")]
    HttpStatus,
    /// Response `Content-Length` or streamed body exceeded the configured byte cap.
    #[error("external image exceeds maximum allowed size")]
    TooLarge,
    /// Reading the HTTP response body stream failed.
    #[error("failed reading external image body")]
    ReadFailed,
}

/// Unauthenticated HTTPS-only HTTP client dedicated to external thumbnail previews.
#[derive(Debug, Clone)]
pub struct ExternalImageClient {
    client: reqwest::Client,
}

impl ExternalImageClient {
    /// Builds an HTTPS-only [`ExternalImageClient`] using `user_agent` and the default timeout.
    ///
    /// # Errors
    ///
    /// Returns [`kerm_core::CoreError`] if the underlying HTTP client fails to initialize.
    pub fn new(user_agent: &str) -> Result<Self, kerm_core::CoreError> {
        let client = kerm_core::build_http_client(user_agent, EXTERNAL_IMAGE_TIMEOUT)?;
        Ok(Self { client })
    }

    /// Streams at most `max_bytes` from `url`, aborting early if either `Content-Length` or the
    /// cumulative streamed payload exceeds `max_bytes`.
    ///
    /// # Errors
    ///
    /// Returns [`ExternalImageError`] on transport, status, size-cap, or body-read failure.
    pub async fn fetch_bytes(
        &self,
        url: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, ExternalImageError> {
        let mut resp = self.client.get(url).send().await.map_err(|err| {
            debug!(error = %err, "external image request failed");
            ExternalImageError::Network
        })?;
        if !resp.status().is_success() {
            debug!(
                status = resp.status().as_u16(),
                "external image returned non-success status"
            );
            return Err(ExternalImageError::HttpStatus);
        }
        if resp
            .content_length()
            .is_some_and(|len| len > max_bytes as u64)
        {
            return Err(ExternalImageError::TooLarge);
        }
        let mut out = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|err| {
            debug!(error = %err, "external image body stream failed");
            ExternalImageError::ReadFailed
        })? {
            if out.len().saturating_add(chunk.len()) > max_bytes {
                return Err(ExternalImageError::TooLarge);
            }
            out.extend_from_slice(&chunk);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::{ExternalImageClient, ExternalImageError};

    #[tokio::test]
    async fn fetch_external_image_aborts_streaming_body_exceeding_cap()
    -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;

        let server = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req = [0_u8; 512];
                if sock.read(&mut req).await.is_err() {
                    return;
                }
                let header = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
                if sock.write_all(header.as_bytes()).await.is_err() {
                    return;
                }
                let chunk = vec![b'A'; 4096];
                for _ in 0..8 {
                    let prefix = format!("{:x}\r\n", chunk.len());
                    if sock.write_all(prefix.as_bytes()).await.is_err() {
                        break;
                    }
                    if sock.write_all(&chunk).await.is_err() {
                        break;
                    }
                    if sock.write_all(b"\r\n").await.is_err() {
                        break;
                    }
                }
                drop(sock.write_all(b"0\r\n\r\n").await);
            }
        });

        let client = ExternalImageClient {
            client: kerm_core::http_client_builder("kerm-test/0.1", Duration::from_secs(5))
                .https_only(false)
                .build()?,
        };
        let res = client
            .fetch_bytes(&format!("http://{addr}/img"), 8192)
            .await;
        assert_eq!(res, Err(ExternalImageError::TooLarge));
        server.abort();
        Ok(())
    }
}
