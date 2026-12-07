//! Async HTTP client for Infomaniak kChat v4 REST and `/broadcasting/auth` endpoints.

mod endpoints;
mod files;
mod status;
mod threads;

use std::time::Duration;

use reqwest::{
    Client, RequestBuilder, StatusCode,
    header::{AUTHORIZATION, HeaderMap, RETRY_AFTER},
    redirect::Policy,
};
use serde::de::DeserializeOwned;
use uuid::Uuid;

pub use self::threads::ThreadPostsQuery;
use crate::{ApiError, BearerToken, HostResolver};

/// Default request timeout for kChat HTTP calls.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum diagnostic body snippet length included in [`ApiError::HttpStatus`].
const MAX_ERROR_BODY_LEN: usize = 256;

/// Pagination options for [`KchatClient::list_channel_posts`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChannelPostsQuery {
    /// Fetch posts older than this post UUID.
    pub before: Option<Uuid>,
    /// Maximum number of posts to return (`1..=200`).
    pub per_page: Option<u16>,
}

/// Async HTTP client for the Infomaniak kChat API.
#[derive(Debug, Clone)]
pub struct KchatClient {
    http: Client,
    resolver: HostResolver,
}

impl KchatClient {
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

        let http = Client::builder()
            .default_headers(headers)
            .timeout(DEFAULT_TIMEOUT)
            .redirect(Policy::none())
            .https_only(https_only)
            .user_agent(concat!("kirck/", env!("CARGO_PKG_VERSION")))
            .build()?;

        Ok(Self { http, resolver })
    }

    async fn send_bytes(&self, request: RequestBuilder) -> Result<Vec<u8>, ApiError> {
        let response = request.send().await?;
        let status = response.status();

        if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
            let bytes = response.bytes().await.unwrap_or_default();
            let (code, reason) = extract_error_details(&bytes);
            return Err(ApiError::Unauthorized {
                status: status.as_u16(),
                code,
                reason,
            });
        }

        if status == StatusCode::TOO_MANY_REQUESTS {
            let retry_after_secs = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok());
            return Err(ApiError::RateLimited { retry_after_secs });
        }

        let bytes = response.bytes().await?;
        if !status.is_success() {
            let snippet = String::from_utf8_lossy(&bytes);
            let message = snippet.chars().take(MAX_ERROR_BODY_LEN).collect();
            return Err(ApiError::HttpStatus {
                status: status.as_u16(),
                message,
            });
        }

        Ok(bytes.to_vec())
    }

    async fn send_json<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, ApiError> {
        let bytes = self.send_bytes(request).await?;
        Ok(serde_json::from_slice(&bytes)?)
    }
}

/// Extracts `(code, reason)` from either Infomaniak (`{ error: { code, description } }`)
/// or Mattermost (`{ id, message }`) JSON error bodies.
fn extract_error_details(bytes: &[u8]) -> (Option<String>, Option<String>) {
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return (None, None);
    };

    if let Some(err_obj) = json.get("error") {
        let code = err_obj
            .get("code")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        let desc = err_obj
            .get("description")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        if code.is_some() || desc.is_some() {
            return (code, desc);
        }
    }

    let code = json
        .get("id")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let msg = json
        .get("message")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    (code, msg)
}
