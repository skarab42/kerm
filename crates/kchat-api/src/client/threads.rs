//! Thread REST endpoint methods on [`KchatClient`].

use uuid::Uuid;

use super::KchatClient;
use crate::{ApiError, Subdomain, models::post::PostList, validation::validate_per_page};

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
        per_page: Option<u16>,
    ) -> Result<PostList, ApiError> {
        let path = format!("/api/v4/posts/{post_id}/thread");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        if let Some(per_page) = per_page {
            validate_per_page(per_page)?;
            url.query_pairs_mut()
                .append_pair("per_page", &per_page.to_string());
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
