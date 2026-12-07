//! Custom user status REST endpoints on [`KchatClient`].

use super::KchatClient;
use crate::{
    ApiError, Subdomain,
    models::{post::StatusOkResponse, user::CustomStatus},
};

impl KchatClient {
    /// Sets the authenticated user's custom status (`PUT /api/v4/users/me/status/custom`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if both `emoji` and `text` are empty, or [`ApiError`]
    /// on transport, HTTP status, or JSON decoding failure.
    pub async fn set_custom_status(
        &self,
        subdomain: &Subdomain,
        status: &CustomStatus,
    ) -> Result<StatusOkResponse, ApiError> {
        if status.is_empty() {
            return Err(ApiError::InvalidInput {
                field: "custom_status",
                reason: "emoji or text must be non-empty".to_owned(),
            });
        }
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/me/status/custom")?;
        self.send_json(self.http.put(url).json(status)).await
    }

    /// Clears the authenticated user's custom status (`DELETE /api/v4/users/me/status/custom`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn clear_custom_status(
        &self,
        subdomain: &Subdomain,
    ) -> Result<StatusOkResponse, ApiError> {
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/me/status/custom")?;
        self.send_json(self.http.delete(url)).await
    }
}
