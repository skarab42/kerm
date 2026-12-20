//! Thread REST endpoint methods on [`ChatClient`].

use reqwest::Method;
use uuid::Uuid;

use super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::{post::PostList, thread::UserThreadsResponse},
    validation::validate_per_page,
};

/// Pagination options for [`ChatClient::get_post_thread`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThreadPostsQuery {
    /// Fetch thread replies relative to this post UUID (`fromPost`).
    pub from_post: Option<Uuid>,
    /// Maximum number of replies to return (`1..=200`, encoded as `perPage`).
    pub per_page: Option<u16>,
    /// Pagination direction (`"up"` for older replies, `"down"` for newer).
    pub direction: Option<&'static str>,
}

/// Query options for [`ChatClient::list_threads`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThreadListQuery {
    /// When `true`, restrict results to threads with unread replies or mentions (`unread=true`).
    pub unread: bool,
    /// Maximum number of threads to return (`1..=200`, encoded as `per_page`).
    pub per_page: Option<u16>,
    /// Fetch threads older than this thread/root-post UUID (`before=<uuid>`).
    pub before: Option<Uuid>,
}

impl ThreadListQuery {
    /// Queries all followed threads.
    #[must_use]
    pub fn all() -> Self {
        Self::default()
    }

    /// Queries only unread followed threads.
    #[must_use]
    pub fn unread() -> Self {
        Self {
            unread: true,
            ..Self::default()
        }
    }

    /// Sets the `per_page` limit (`1..=200`).
    #[must_use]
    pub const fn per_page(mut self, limit: u16) -> Self {
        self.per_page = Some(limit);
        self
    }

    /// Sets the `before` cursor for paginating older threads.
    #[must_use]
    pub const fn before(mut self, thread_id: Uuid) -> Self {
        self.before = Some(thread_id);
        self
    }
}

impl ChatClient {
    /// Fetches a post and its thread replies (`GET /api/v4/posts/{post_id}/thread`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `per_page` is outside `1..=200`, or [`ApiError`]
    /// on transport, HTTP status, or JSON decoding failure.
    pub async fn get_post_thread(
        &self,
        subdomain: &Subdomain,
        post_id: Uuid,
        query: &ThreadPostsQuery,
    ) -> Result<PostList, ApiError> {
        let path = format!("/api/v4/posts/{post_id}/thread");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        {
            let mut pairs = url.query_pairs_mut();
            if let Some(per_page) = query.per_page {
                validate_per_page(per_page)?;
                pairs.append_pair("perPage", &per_page.to_string());
            }
            if let Some(from_post) = query.from_post {
                pairs.append_pair("fromPost", &from_post.to_string());
            }
            if let Some(direction) = query.direction {
                pairs.append_pair("direction", direction);
            }
        }
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Lists followed threads in `team_id`
    /// (`GET /api/v4/users/me/teams/{team_id}/threads?extended=true[&unread=true][&per_page=N][&before=UUID]`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `per_page` is outside `1..=200`, or [`ApiError`]
    /// on transport, HTTP status, or JSON decoding failure.
    pub async fn list_threads(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        query: &ThreadListQuery,
    ) -> Result<UserThreadsResponse, ApiError> {
        let path = format!("/api/v4/users/me/teams/{team_id}/threads");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("extended", "true");
            if query.unread {
                pairs.append_pair("unread", "true");
            }
            if let Some(limit) = query.per_page {
                validate_per_page(limit)?;
                pairs.append_pair("per_page", &limit.to_string());
            }
            if let Some(before) = query.before {
                pairs.append_pair("before", &before.to_string());
            }
        }
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Lists unread followed threads in `team_id`
    /// (`GET /api/v4/users/me/teams/{team_id}/threads?extended=true&unread=true`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `per_page` is outside `1..=200`, or [`ApiError`]
    /// on transport, HTTP status, or JSON decoding failure.
    pub async fn list_unread_threads(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        per_page: Option<u16>,
    ) -> Result<UserThreadsResponse, ApiError> {
        let query = ThreadListQuery {
            unread: true,
            per_page,
            before: None,
        };
        self.list_threads(subdomain, team_id, &query).await
    }

    /// Marks `thread_id` as read up to `timestamp_ms`
    /// (`PUT /api/v4/users/me/teams/{team_id}/threads/{thread_id}/read/{timestamp_ms}`).
    ///
    /// Infomaniak kChat returns a full thread object whose nested `post.metadata` may contain
    /// PHP empty-string placeholders (`""`) instead of arrays (or an empty `204` body on some
    /// deployments), so the raw response body is read and discarded once HTTP 2xx is verified.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn mark_thread_read(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        thread_id: Uuid,
        timestamp_ms: u64,
    ) -> Result<(), ApiError> {
        let suffix = format!("{thread_id}/read/{timestamp_ms}");
        self.send_thread_mutation(subdomain, team_id, Method::PUT, &suffix)
            .await
    }

    /// Marks all followed threads in `team` as read
    /// (`PUT /api/v4/users/me/teams/{team}/threads/read`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn mark_all_threads_read(&self, sub: &Subdomain, team: Uuid) -> Result<(), ApiError> {
        self.send_thread_mutation(sub, team, Method::PUT, "read")
            .await
    }

    /// Marks `thread_id` as unread starting from `post_id`
    /// (`POST /api/v4/users/me/teams/{team_id}/threads/{thread_id}/set_unread/{post_id}`).
    ///
    /// Reads and discards the raw response body once HTTP 2xx is verified, tolerating both PHP
    /// `post.metadata` quirks and empty `204` bodies.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn mark_thread_unread(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        thread_id: Uuid,
        post_id: Uuid,
    ) -> Result<(), ApiError> {
        self.send_thread_mutation(
            subdomain,
            team_id,
            Method::POST,
            &format!("{thread_id}/set_unread/{post_id}"),
        )
        .await
    }

    /// Follows (`PUT`) or unfollows (`DELETE`) `thread_id` in `team_id`
    /// (`/api/v4/users/me/teams/{team_id}/threads/{thread_id}/following`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn set_thread_following(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        thread_id: Uuid,
        following: bool,
    ) -> Result<(), ApiError> {
        let method = if following {
            Method::PUT
        } else {
            Method::DELETE
        };
        let suffix = format!("{thread_id}/following");
        self.send_thread_mutation(subdomain, team_id, method, &suffix)
            .await
    }

    async fn send_thread_mutation(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        method: Method,
        suffix: &str,
    ) -> Result<(), ApiError> {
        let path = format!("/api/v4/users/me/teams/{team_id}/threads/{suffix}");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_bytes(self.http.request(method, url))
            .await
            .map(|_| ())
    }
}
