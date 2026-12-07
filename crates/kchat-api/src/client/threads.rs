//! Thread REST endpoint methods on [`KchatClient`].

use uuid::Uuid;

use super::KchatClient;
use crate::{
    ApiError, Subdomain,
    models::{post::PostList, thread::UserThreadsResponse},
    validation::validate_per_page,
};

/// Pagination options for [`KchatClient::get_post_thread`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThreadPostsQuery {
    /// Fetch thread replies relative to this post UUID (`fromPost`).
    pub from_post: Option<Uuid>,
    /// Maximum number of replies to return (`1..=200`, encoded as `perPage`).
    pub per_page: Option<u16>,
    /// Pagination direction (`"up"` for older replies, `"down"` for newer).
    pub direction: Option<&'static str>,
}

impl KchatClient {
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
        self.send_json(self.http.get(url)).await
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
        let path = format!("/api/v4/users/me/teams/{team_id}/threads");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("extended", "true");
            pairs.append_pair("unread", "true");
            if let Some(limit) = per_page {
                validate_per_page(limit)?;
                pairs.append_pair("per_page", &limit.to_string());
            }
        }
        self.send_json(self.http.get(url)).await
    }

    /// Marks `thread_id` as read up to `timestamp_ms`
    /// (`PUT /api/v4/users/me/teams/{team_id}/threads/{thread_id}/read/{timestamp_ms}`).
    ///
    /// Infomaniak kChat returns a full thread object whose nested `post.metadata` may contain
    /// PHP empty-string placeholders (`""`) instead of arrays, so the response body is decoded
    /// generically as JSON and discarded once HTTP success is verified.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn mark_thread_read(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        thread_id: Uuid,
        timestamp_ms: u64,
    ) -> Result<(), ApiError> {
        let path =
            format!("/api/v4/users/me/teams/{team_id}/threads/{thread_id}/read/{timestamp_ms}");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        let _ignored: serde_json::Value = self.send_json(self.http.put(url)).await?;
        Ok(())
    }
}
