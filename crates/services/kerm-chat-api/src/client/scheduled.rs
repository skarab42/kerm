//! Scheduled post REST endpoint methods on [`ChatClient`].

use uuid::Uuid;

use super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::scheduled::{
        CreateScheduledPostRequest, ScheduledPost, ScheduledPostsResponse,
        UpdateScheduledPostRequest,
    },
};

impl ChatClient {
    /// Lists the authenticated user's scheduled posts in `team_id` including direct channels
    /// (`GET /api/v4/posts/scheduled/team/{team_id}?includeDirectChannels=true`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_scheduled_posts(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
    ) -> Result<Vec<ScheduledPost>, ApiError> {
        let path = format!("/api/v4/posts/scheduled/team/{team_id}");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        url.query_pairs_mut()
            .append_pair("includeDirectChannels", "true");
        let response: ScheduledPostsResponse =
            self.send_idempotent_json(self.http.get(url)).await?;
        Ok(response.into_posts())
    }

    /// Creates a new scheduled post (`POST /api/v4/posts/schedule`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status (including `403` when the workspace plan
    /// does not permit scheduled messages), or JSON decoding failure.
    pub async fn create_scheduled_post(
        &self,
        subdomain: &Subdomain,
        body: &CreateScheduledPostRequest,
    ) -> Result<ScheduledPost, ApiError> {
        self.send_scheduled_json(reqwest::Method::POST, subdomain, "", body)
            .await
    }

    /// Updates an existing scheduled post (`PUT /api/v4/posts/schedule/{id}`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn update_scheduled_post(
        &self,
        subdomain: &Subdomain,
        id: Uuid,
        body: &UpdateScheduledPostRequest,
    ) -> Result<ScheduledPost, ApiError> {
        self.send_scheduled_json(reqwest::Method::PUT, subdomain, &format!("/{id}"), body)
            .await
    }

    /// Cancels/deletes a scheduled post (`DELETE /api/v4/posts/schedule/{id}`).
    ///
    /// Reads and discards the raw response body once HTTP 2xx is verified so `200` (returning
    /// the deleted post or `{"status":"OK"}`) and empty `204` responses are all tolerated.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn delete_scheduled_post(
        &self,
        subdomain: &Subdomain,
        id: Uuid,
    ) -> Result<(), ApiError> {
        let url = self.schedule_url(subdomain, &format!("/{id}"))?;
        self.send_bytes(self.http.delete(url)).await.map(|_| ())
    }

    async fn send_scheduled_json<B: serde::Serialize + Sync>(
        &self,
        method: reqwest::Method,
        subdomain: &Subdomain,
        suffix: &str,
        body: &B,
    ) -> Result<ScheduledPost, ApiError> {
        let url = self.schedule_url(subdomain, suffix)?;
        self.send_json(self.http.request(method, url).json(body))
            .await
    }

    fn schedule_url(&self, subdomain: &Subdomain, suffix: &str) -> Result<url::Url, ApiError> {
        self.resolver
            .workspace_url(subdomain, &format!("/api/v4/posts/schedule{suffix}"))
    }
}
