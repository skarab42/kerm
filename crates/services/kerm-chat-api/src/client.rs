//! Async HTTP client for Infomaniak kChat v4 REST and `/broadcasting/auth` endpoints.

mod channels;
mod commands;
mod conferences;
mod drafts;
mod endpoints;
mod files;
mod reminders;
mod scheduled;
mod search;
mod status;
mod threads;
mod users;

use std::{
    sync::{Arc, RwLock},
    time::Duration,
};

use kerm_core::ApiEnvelopeError;
use reqwest::{
    Client, RequestBuilder, StatusCode,
    header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue},
};
use serde::{Deserialize, de::DeserializeOwned};
use tracing::{debug, warn};
use uuid::Uuid;

/// Header name sent on HTTP requests to suppress Pusher echo back to the active WebSocket.
const SOCKET_ID_HEADER: HeaderName = HeaderName::from_static("x-socket-id");

pub use self::{
    search::SearchPostsPage,
    threads::{ThreadListQuery, ThreadPostsQuery},
};
use crate::{ApiError, BearerToken, HostResolver, Subdomain};

/// Default request timeout for kChat HTTP calls.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum diagnostic body snippet length included in [`ApiError::HttpStatus`].
const MAX_ERROR_BODY_LEN: usize = 256;

/// Pagination cursor for [`ChatClient::list_channel_posts`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PostPageCursor {
    /// Fetch the latest page of posts in the channel.
    #[default]
    Latest,
    /// Fetch posts strictly older than this post UUID (`before=<uuid>`).
    Before(Uuid),
    /// Fetch posts strictly newer than this post UUID (`after=<uuid>`).
    After(Uuid),
    /// Fetch a window of posts surrounding this post UUID (`around=<uuid>`).
    Around(Uuid),
}

/// Pagination options for [`ChatClient::list_channel_posts`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChannelPostsQuery {
    /// Cursor selecting which slice of channel history to fetch.
    pub cursor: PostPageCursor,
    /// Maximum number of posts to return (`1..=200`).
    pub per_page: Option<u16>,
}

/// Async HTTP client for the team chat API.
#[derive(Debug, Clone)]
pub struct ChatClient {
    http: Client,
    resolver: HostResolver,
    socket_id: Arc<RwLock<Option<HeaderValue>>>,
}

impl ChatClient {
    /// Creates a production client authenticated with `token`.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] if the auth header, default host URL, or HTTP client fails to build.
    pub fn new(token: &BearerToken) -> Result<Self, ApiError> {
        let resolver = HostResolver::production()?;
        Self::build(token, resolver, true)
    }

    /// Creates a client with a custom [`HostResolver`] (useful for deterministic tests).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] if the auth header or HTTP client fails to build.
    pub fn with_resolver(token: &BearerToken, resolver: HostResolver) -> Result<Self, ApiError> {
        Self::build(token, resolver, false)
    }

    fn build(
        token: &BearerToken,
        resolver: HostResolver,
        https_only: bool,
    ) -> Result<Self, ApiError> {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, token.to_header_value()?);

        let http = kerm_core::http_client_builder(
            concat!("kerm-chat/", env!("CARGO_PKG_VERSION")),
            DEFAULT_TIMEOUT,
        )
        .default_headers(headers)
        .https_only(https_only)
        .build()?;

        Ok(Self {
            http,
            resolver,
            socket_id: Arc::new(RwLock::new(None)),
        })
    }

    /// Sets or clears the active Pusher `X-Socket-Id` header across all clones of this client.
    ///
    /// When set, the kChat backend excludes this WebSocket connection from Pusher echo broadcasts
    /// triggered by HTTP mutations made through this client.
    pub fn set_socket_id(&self, socket_id: Option<&str>) {
        let parsed = socket_id.and_then(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return None;
            }
            match HeaderValue::from_str(trimmed) {
                Ok(val) => Some(val),
                Err(err) => {
                    warn!(error = %err, "ignoring invalid X-Socket-Id header value");
                    None
                }
            }
        });
        match self.socket_id.write() {
            Ok(mut guard) => *guard = parsed,
            Err(err) => warn!(error = %err, "failed to acquire X-Socket-Id write lock"),
        }
    }

    /// Clears the active Pusher `X-Socket-Id` header only if it still matches `expected`.
    ///
    /// Used by realtime session teardown so an exiting session never clears a newer session's
    /// `socket_id` during a workspace switch.
    pub fn clear_socket_id_if(&self, expected: &str) {
        let expected = expected.trim();
        match self.socket_id.write() {
            Ok(mut guard) => {
                if guard
                    .as_ref()
                    .is_some_and(|current| current.as_bytes() == expected.as_bytes())
                {
                    *guard = None;
                }
            }
            Err(err) => warn!(error = %err, "failed to acquire X-Socket-Id write lock"),
        }
    }

    /// Returns the currently configured Pusher `X-Socket-Id`, if any.
    #[must_use]
    pub fn socket_id(&self) -> Option<String> {
        self.current_socket_id()
            .and_then(|v| v.to_str().ok().map(str::to_owned))
    }

    fn current_socket_id(&self) -> Option<HeaderValue> {
        match self.socket_id.read() {
            Ok(guard) => guard.clone(),
            Err(err) => {
                warn!(error = %err, "failed to acquire X-Socket-Id read lock");
                None
            }
        }
    }

    async fn send_bytes(&self, request: RequestBuilder) -> Result<Vec<u8>, ApiError> {
        self.send_bytes_bounded(request, None, false).await
    }

    pub(super) async fn send_bytes_bounded(
        &self,
        request: RequestBuilder,
        max_bytes: Option<usize>,
        truncate_at_limit: bool,
    ) -> Result<Vec<u8>, ApiError> {
        let request = if let Some(socket_id) = self.current_socket_id() {
            request.header(SOCKET_ID_HEADER, socket_id)
        } else {
            request
        };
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

    async fn send_json<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, ApiError> {
        let bytes = self.send_bytes(request).await?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub(super) async fn get_json<T: DeserializeOwned>(
        &self,
        sub: &Subdomain,
        path: &str,
    ) -> Result<T, ApiError> {
        let url = self.resolver.workspace_url(sub, path)?;
        self.send_json(self.http.get(url)).await
    }

    pub(super) async fn post_json<B: serde::Serialize + Sync + ?Sized, T: DeserializeOwned>(
        &self,
        subdomain: &Subdomain,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        let url = self.resolver.workspace_url(subdomain, path)?;
        self.send_json(self.http.post(url).json(body)).await
    }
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
