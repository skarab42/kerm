//! Unauthenticated external image streaming downloader with strict byte-size caps.

use std::time::Duration;

use kerm_chat_api::{ApiError, ChatClient, Subdomain};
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

/// Borrowed HTTP clients and workspace proxy routing for [`fetch_external_image`].
#[derive(Debug, Clone, Copy)]
pub struct ExternalImageFetchContext<'a> {
    /// Optional authenticated workspace client used when `has_image_proxy` is enabled.
    pub api: Option<&'a ChatClient>,
    /// Optional unauthenticated HTTPS-only client used for direct fetches or HTTPS fallback.
    pub external_http: Option<&'a ExternalImageClient>,
    /// Active workspace subdomain for `/api/v4/image` proxy URL resolution.
    pub subdomain: &'a Subdomain,
    /// Whether the workspace advertises `HasImageProxy = true`.
    pub has_image_proxy: bool,
}

/// Fetches an external image using the workspace image proxy when available, falling back to
/// unauthenticated direct HTTPS only on non-size-cap proxy failures.
///
/// Never sends the workspace `Authorization: Bearer` token to third-party hosts, and never
/// performs unproxied plaintext `http://` direct fetches.
///
/// # Errors
///
/// Returns [`ExternalImageError::TooLarge`] if the proxied or direct response exceeds `max_bytes`,
/// or another [`ExternalImageError`] variant if fetching fails.
pub async fn fetch_external_image(
    ctx: ExternalImageFetchContext<'_>,
    url: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, ExternalImageError> {
    if ctx.has_image_proxy
        && let Some(api) = ctx.api
    {
        match api
            .download_proxied_image(ctx.subdomain, url, max_bytes)
            .await
        {
            Ok(bytes) => return Ok(bytes),
            Err(ApiError::InvalidInput {
                field: "response", ..
            }) => return Err(ExternalImageError::TooLarge),
            Err(err) => {
                debug!(
                    error = ?err,
                    "proxied external image fetch failed; checking direct HTTPS fallback"
                );
            }
        }
    }

    if !is_https_url(url) {
        return Err(ExternalImageError::Network);
    }
    let Some(client) = ctx.external_http else {
        return Err(ExternalImageError::Network);
    };
    client.fetch_bytes(url, max_bytes).await
}

fn is_https_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use kerm_chat_api::{BearerToken, ChatClient, HostResolver, RetryPolicy, Subdomain, Url};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::{
        ExternalImageClient, ExternalImageError, ExternalImageFetchContext, fetch_external_image,
    };

    async fn spawn_hit_counter_listener() -> Result<
        (
            std::net::SocketAddr,
            Arc<AtomicUsize>,
            tokio::task::JoinHandle<()>,
        ),
        std::io::Error,
    > {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_bg = Arc::clone(&hits);
        let handle = tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                hits_bg.fetch_add(1, Ordering::SeqCst);
                drop(sock);
            }
        });
        Ok((addr, hits, handle))
    }

    async fn spawn_single_reply_client(
        status: &'static str,
        body: Vec<u8>,
    ) -> Result<(ChatClient, tokio::task::JoinHandle<()>), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let handle = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut req = [0_u8; 1024];
                if sock.read(&mut req).await.is_err() {
                    return;
                }
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                if sock.write_all(head.as_bytes()).await.is_ok() {
                    drop(sock.write_all(&body).await);
                }
            }
        });
        let base = Url::parse(&format!("http://{addr}"))?;
        let token = BearerToken::parse("ik_ext_img_test_token")?;
        let api =
            ChatClient::with_resolver(&token, HostResolver::with_overrides(base.clone(), base))?
                .with_retry_policy(RetryPolicy::disabled());
        Ok((api, handle))
    }

    #[tokio::test]
    async fn fetch_external_image_uses_proxy_first_even_for_http_urls()
    -> Result<(), Box<dyn std::error::Error>> {
        let (api, server) = spawn_single_reply_client("200 OK", b"PROXIED-IMG".to_vec()).await?;
        let sub = Subdomain::parse("acme")?;
        let ctx = ExternalImageFetchContext {
            api: Some(&api),
            external_http: None,
            subdomain: &sub,
            has_image_proxy: true,
        };

        let bytes = fetch_external_image(ctx, "http://legacy.example.com/a.png", 1024).await?;
        assert_eq!(bytes, b"PROXIED-IMG");
        server.abort();
        Ok(())
    }

    #[tokio::test]
    async fn fetch_external_image_propagates_proxy_too_large_and_blocks_http_fallback()
    -> Result<(), Box<dyn std::error::Error>> {
        let sub = Subdomain::parse("acme")?;

        // Oversized proxied response returns TooLarge immediately without fallback.
        let (api_big, srv_big) = spawn_single_reply_client("200 OK", vec![b'Z'; 256]).await?;
        let res = fetch_external_image(
            ExternalImageFetchContext {
                api: Some(&api_big),
                external_http: None,
                subdomain: &sub,
                has_image_proxy: true,
            },
            "https://cdn.example.com/big.png",
            64,
        )
        .await;
        assert_eq!(res, Err(ExternalImageError::TooLarge));
        srv_big.abort();

        // Proxy error on http:// URL must NOT fall back to plaintext direct fetch.
        let (api_err, srv_err) =
            spawn_single_reply_client("502 Bad Gateway", b"bad gateway".to_vec()).await?;
        let direct = ExternalImageClient {
            client: kerm_core::http_client_builder("kerm-test/0.1", Duration::from_secs(5))
                .https_only(false)
                .build()?,
        };
        let res_http = fetch_external_image(
            ExternalImageFetchContext {
                api: Some(&api_err),
                external_http: Some(&direct),
                subdomain: &sub,
                has_image_proxy: true,
            },
            "http://127.0.0.1:9/never.png",
            1024,
        )
        .await;
        assert_eq!(res_http, Err(ExternalImageError::Network));
        srv_err.abort();

        // Unproxied http:// URL is rejected without calling direct client.
        let res_unproxied = fetch_external_image(
            ExternalImageFetchContext {
                api: None,
                external_http: Some(&direct),
                subdomain: &sub,
                has_image_proxy: false,
            },
            "http://127.0.0.1:9/never.png",
            1024,
        )
        .await;
        assert_eq!(res_unproxied, Err(ExternalImageError::Network));
        Ok(())
    }

    #[tokio::test]
    async fn fetch_external_image_hits_direct_https_on_proxy_failure_and_when_unproxied()
    -> Result<(), Box<dyn std::error::Error>> {
        let sub = Subdomain::parse("acme")?;
        let direct = ExternalImageClient::new("kerm-test/0.1")?;

        // (a) Proxy 502 on https:// falls back to direct external_http client.
        let (addr_fb, hits_fb, srv_fb) = spawn_hit_counter_listener().await?;
        let (api_err, srv_err) =
            spawn_single_reply_client("502 Bad Gateway", b"bad gateway".to_vec()).await?;
        let ctx_fb = ExternalImageFetchContext {
            api: Some(&api_err),
            external_http: Some(&direct),
            subdomain: &sub,
            has_image_proxy: true,
        };
        assert_eq!(
            fetch_external_image(ctx_fb, &format!("https://{addr_fb}/pic.png"), 1024).await,
            Err(ExternalImageError::Network)
        );
        assert_eq!(hits_fb.load(Ordering::SeqCst), 1);
        srv_fb.abort();
        srv_err.abort();

        // (b) has_image_proxy == false invokes external_http directly for https://.
        let (addr_dir, hits_dir, srv_dir) = spawn_hit_counter_listener().await?;
        let ctx_dir = ExternalImageFetchContext {
            api: None,
            external_http: Some(&direct),
            subdomain: &sub,
            has_image_proxy: false,
        };
        assert_eq!(
            fetch_external_image(ctx_dir, &format!("https://{addr_dir}/pic.png"), 1024).await,
            Err(ExternalImageError::Network)
        );
        assert_eq!(hits_dir.load(Ordering::SeqCst), 1);
        srv_dir.abort();
        Ok(())
    }

    #[tokio::test]
    async fn fetch_external_image_does_not_fall_back_on_proxy_too_large()
    -> Result<(), Box<dyn std::error::Error>> {
        let sub = Subdomain::parse("acme")?;
        let direct = ExternalImageClient::new("kerm-test/0.1")?;
        let (addr_cap, hits_cap, srv_cap) = spawn_hit_counter_listener().await?;
        let (api_big, srv_big) = spawn_single_reply_client("200 OK", vec![b'Z'; 256]).await?;
        let ctx = ExternalImageFetchContext {
            api: Some(&api_big),
            external_http: Some(&direct),
            subdomain: &sub,
            has_image_proxy: true,
        };
        assert_eq!(
            fetch_external_image(ctx, &format!("https://{addr_cap}/big.png"), 64).await,
            Err(ExternalImageError::TooLarge)
        );
        assert_eq!(hits_cap.load(Ordering::SeqCst), 0);
        srv_cap.abort();
        srv_big.abort();
        Ok(())
    }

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
