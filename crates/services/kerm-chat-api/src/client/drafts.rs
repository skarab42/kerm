//! Draft REST endpoint methods on [`ChatClient`].

use uuid::Uuid;

use super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::draft::{Draft, UpsertDraftRequest},
};

impl ChatClient {
    /// Lists the authenticated user's drafts in `team_id`
    /// (`GET /api/v4/users/me/teams/{team_id}/drafts`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_drafts(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
    ) -> Result<Vec<Draft>, ApiError> {
        let url = self.resolver.workspace_url(
            subdomain,
            &format!("/api/v4/users/me/teams/{team_id}/drafts"),
        )?;
        self.send_json(self.http.get(url)).await
    }

    /// Creates or updates a channel or thread draft (`POST /api/v4/drafts`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn upsert_draft(
        &self,
        subdomain: &Subdomain,
        body: &UpsertDraftRequest,
    ) -> Result<Draft, ApiError> {
        let req = self
            .http
            .post(self.resolver.workspace_url(subdomain, "/api/v4/drafts")?)
            .json(body);
        self.send_json(req).await
    }

    /// Deletes a channel or thread draft
    /// (`DELETE /api/v4/users/me/channels/{channel_id}/drafts[?root_id={root_id}]`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn delete_draft(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        root_id: Option<Uuid>,
    ) -> Result<(), ApiError> {
        let path = format!("/api/v4/users/me/channels/{channel_id}/drafts");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        if let Some(root_id) = root_id {
            url.query_pairs_mut()
                .append_pair("root_id", &root_id.to_string());
        }
        let _ignored: serde_json::Value = self.send_json(self.http.delete(url)).await?;
        Ok(())
    }
}
