//! Async HTTP client for Infomaniak kChat v4 REST and `/broadcasting/auth` endpoints.

use std::time::Duration;

use reqwest::{
    Client, RequestBuilder, StatusCode,
    header::{AUTHORIZATION, HeaderMap, RETRY_AFTER},
    redirect::Policy,
};
use serde::{Serialize, de::DeserializeOwned};
use uuid::Uuid;

use crate::{
    ApiError, BearerToken, HostResolver, Subdomain,
    models::{
        broadcast::BroadcastAuth,
        channel::{
            Channel, ChannelCategoriesResponse, ChannelMember, TeamUnread, ViewChannelResponse,
        },
        post::{CreatePostRequest, Post, PostList},
        server::Server,
        user::{CurrentUser, User, UserStatus},
    },
    validation::{validate_non_empty, validate_per_page},
};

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

    /// Lists all kChat workspaces accessible to the authenticated token.
    ///
    /// Targets the canonical root host (`GET /api/v4/users/me/servers?user=true&status=true`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_servers(&self) -> Result<Vec<Server>, ApiError> {
        let mut url = self.resolver.root_url("/api/v4/users/me/servers")?;
        url.query_pairs_mut()
            .append_pair("user", "true")
            .append_pair("status", "true");
        self.send_json(self.http.get(url)).await
    }

    /// Fetches the current authenticated user for a workspace (`GET /api/v4/users/me`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn get_me(&self, subdomain: &Subdomain) -> Result<CurrentUser, ApiError> {
        let url = self.resolver.workspace_url(subdomain, "/api/v4/users/me")?;
        self.send_json(self.http.get(url)).await
    }

    /// Fetches team-level unread counters (`GET /api/v4/users/me/teams/unread`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_team_unreads(
        &self,
        subdomain: &Subdomain,
    ) -> Result<Vec<TeamUnread>, ApiError> {
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/me/teams/unread")?;
        self.send_json(self.http.get(url)).await
    }

    /// Lists all channels for the authenticated user in `team_id`.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_team_channels(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
    ) -> Result<Vec<Channel>, ApiError> {
        let path = format!("/api/v4/users/me/teams/{team_id}/channels");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_json(self.http.get(url)).await
    }

    /// Lists per-channel membership snapshots in `team_id` (required for unread calculation).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_channel_members(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
    ) -> Result<Vec<ChannelMember>, ApiError> {
        let path = format!("/api/v4/users/me/teams/{team_id}/channels/members");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_json(self.http.get(url)).await
    }

    /// Lists sidebar channel categories in `team_id`.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_channel_categories(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
    ) -> Result<ChannelCategoriesResponse, ApiError> {
        let path = format!("/api/v4/users/me/teams/{team_id}/channels/categories");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_json(self.http.get(url)).await
    }

    /// Fetches a page of posts for `channel_id` (`GET /api/v4/channels/:channelId/posts`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `per_page` is outside `1..=200`, or [`ApiError`]
    /// on transport, HTTP status, or JSON decoding failure.
    pub async fn list_channel_posts(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        query: &ChannelPostsQuery,
    ) -> Result<PostList, ApiError> {
        let path = format!("/api/v4/channels/{channel_id}/posts");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;

        if let Some(before) = query.before {
            url.query_pairs_mut()
                .append_pair("before", &before.to_string());
        }
        if let Some(per_page) = query.per_page {
            let valid = validate_per_page(per_page)?;
            url.query_pairs_mut()
                .append_pair("per_page", &valid.to_string());
        }

        self.send_json(self.http.get(url)).await
    }

    /// Fetches user profiles in batch (`POST /api/v4/users/ids`).
    ///
    /// Returns an empty vector without hitting the network when `user_ids` is empty.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn get_users_by_ids(
        &self,
        subdomain: &Subdomain,
        user_ids: &[Uuid],
    ) -> Result<Vec<User>, ApiError> {
        if user_ids.is_empty() {
            return Ok(Vec::new());
        }
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/ids")?;
        self.send_json(self.http.post(url).json(user_ids)).await
    }

    /// Fetches user presence statuses in batch (`POST /api/v4/users/status/ids`).
    ///
    /// Returns an empty vector without hitting the network when `user_ids` is empty.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn get_user_statuses_by_ids(
        &self,
        subdomain: &Subdomain,
        user_ids: &[Uuid],
    ) -> Result<Vec<UserStatus>, ApiError> {
        if user_ids.is_empty() {
            return Ok(Vec::new());
        }
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/status/ids")?;
        self.send_json(self.http.post(url).json(user_ids)).await
    }

    /// Sends a new post (`POST /api/v4/posts`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if the message is empty, or [`ApiError`] on failure.
    pub async fn create_post(
        &self,
        subdomain: &Subdomain,
        request: &CreatePostRequest,
    ) -> Result<Post, ApiError> {
        validate_non_empty("message", &request.message)?;
        let url = self.resolver.workspace_url(subdomain, "/api/v4/posts")?;
        self.send_json(self.http.post(url).json(request)).await
    }

    /// Marks `channel_id` as viewed (`POST /api/v4/channels/members/me/view`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn view_channel(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        prev_channel_id: Option<Uuid>,
    ) -> Result<ViewChannelResponse, ApiError> {
        #[derive(Serialize)]
        struct Body {
            channel_id: Uuid,
            #[serde(skip_serializing_if = "Option::is_none")]
            prev_channel_id: Option<Uuid>,
        }

        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/channels/members/me/view")?;
        let body = Body {
            channel_id,
            prev_channel_id,
        };
        self.send_json(self.http.post(url).json(&body)).await
    }

    /// Authorizes a private or presence Pusher channel (`POST /broadcasting/auth`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `socket_id` or `channel_name` is empty, or
    /// [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn authorize_broadcasting_channel(
        &self,
        subdomain: &Subdomain,
        socket_id: &str,
        channel_name: &str,
    ) -> Result<BroadcastAuth, ApiError> {
        let socket_id = validate_non_empty("socket_id", socket_id)?;
        let channel_name = validate_non_empty("channel_name", channel_name)?;
        let url = self
            .resolver
            .workspace_url(subdomain, "/broadcasting/auth")?;

        let form = [("socket_id", socket_id), ("channel_name", channel_name)];
        self.send_json(self.http.post(url).form(&form)).await
    }

    async fn send_json<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, ApiError> {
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
