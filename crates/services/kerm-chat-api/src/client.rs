//! Async HTTP client for Infomaniak kChat v4 REST and `/broadcasting/auth` endpoints.

mod channels;
mod commands;
mod conferences;
mod config;
mod drafts;
mod endpoints;
mod files;
mod posts;
mod reminders;
mod retry;
mod scheduled;
mod search;
mod status;
mod threads;
mod transport;
mod users;

use std::{
    sync::{Arc, RwLock},
    time::Duration,
};

use reqwest::{
    Client, RequestBuilder,
    header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue},
};
use serde::de::DeserializeOwned;
use tracing::warn;
use uuid::Uuid;

/// Header name sent on HTTP requests to suppress Pusher echo back to the active WebSocket.
const SOCKET_ID_HEADER: HeaderName = HeaderName::from_static("x-socket-id");

/// Header name sent on post version restore mutations to identify the caller's WebSocket connection.
const CONNECTION_ID_HEADER: HeaderName = HeaderName::from_static("connection-id");

use self::{retry::RetryMode, transport::execute_once};
pub use self::{
    retry::RetryPolicy,
    search::SearchOptions,
    threads::{ThreadListQuery, ThreadPostsQuery},
};
use crate::{ApiError, BearerToken, HostResolver, Subdomain};

/// Default request timeout for kChat HTTP calls.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Hard upper bound for JSON REST responses (16 `MiB`).
const MAX_JSON_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// Hard upper bound for discarded mutation response bodies (1 `MiB`).
const MAX_DISCARD_RESPONSE_BYTES: usize = 1024 * 1024;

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
    retry_policy: RetryPolicy,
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
            retry_policy: RetryPolicy::default(),
        })
    }

    /// Configures the bounded HTTP retry policy used for idempotent requests.
    #[must_use]
    pub const fn with_retry_policy(mut self, policy: RetryPolicy) -> Self {
        self.retry_policy = policy;
        self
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
        self.send_bytes_bounded(request, MAX_DISCARD_RESPONSE_BYTES, true, RetryMode::None)
            .await
    }

    async fn send_bytes_bounded(
        &self,
        request: RequestBuilder,
        max_bytes: usize,
        truncate_at_limit: bool,
        retry_mode: RetryMode,
    ) -> Result<Vec<u8>, ApiError> {
        let request = if let Some(socket_id) = self.current_socket_id() {
            request.header(SOCKET_ID_HEADER, socket_id)
        } else {
            request
        };

        if retry_mode == RetryMode::None || self.retry_policy.max_retries == 0 {
            return execute_once(request, max_bytes, truncate_at_limit).await;
        }

        Box::pin(retry::execute_with_retry(
            self.retry_policy,
            request,
            |req| async move { execute_once(req, max_bytes, truncate_at_limit).await },
        ))
        .await
    }

    async fn decode_json<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
        retry_mode: RetryMode,
    ) -> Result<T, ApiError> {
        let bytes = self
            .send_bytes_bounded(request, MAX_JSON_RESPONSE_BYTES, false, retry_mode)
            .await?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    async fn send_json<T: DeserializeOwned>(&self, req: RequestBuilder) -> Result<T, ApiError> {
        self.decode_json(req, RetryMode::None).await
    }

    async fn send_idempotent_json<T: DeserializeOwned>(
        &self,
        req: RequestBuilder,
    ) -> Result<T, ApiError> {
        self.decode_json(req, RetryMode::Idempotent).await
    }

    async fn get_json<T: DeserializeOwned>(
        &self,
        sub: &Subdomain,
        path: &str,
    ) -> Result<T, ApiError> {
        let url = self.resolver.workspace_url(sub, path)?;
        self.send_idempotent_json(self.http.get(url)).await
    }

    async fn post_json<B: serde::Serialize + Sync + ?Sized, T: DeserializeOwned>(
        &self,
        subdomain: &Subdomain,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        let url = self.resolver.workspace_url(subdomain, path)?;
        self.send_json(self.http.post(url).json(body)).await
    }

    async fn post_json_discard<B: serde::Serialize + Sync + ?Sized>(
        &self,
        subdomain: &Subdomain,
        path: &str,
        body: &B,
    ) -> Result<(), ApiError> {
        let url = self.resolver.workspace_url(subdomain, path)?;
        self.send_bytes(self.http.post(url).json(body))
            .await
            .map(|_| ())
    }

    async fn post_empty_discard(&self, subdomain: &Subdomain, path: &str) -> Result<(), ApiError> {
        let url = self.resolver.workspace_url(subdomain, path)?;
        self.send_bytes(self.http.post(url)).await.map(|_| ())
    }

    fn workspace_url_with_segment(
        &self,
        subdomain: &Subdomain,
        path: &str,
        segment: &str,
    ) -> Result<url::Url, ApiError> {
        let mut url = self.resolver.workspace_url(subdomain, path)?;
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.push(segment);
        }
        Ok(url)
    }

    async fn delete_discard(&self, subdomain: &Subdomain, path: &str) -> Result<(), ApiError> {
        let url = self.resolver.workspace_url(subdomain, path)?;
        self.delete_url_discard(url).await
    }

    async fn delete_url_discard(&self, url: url::Url) -> Result<(), ApiError> {
        self.send_bytes(self.http.delete(url)).await.map(|_| ())
    }
}
