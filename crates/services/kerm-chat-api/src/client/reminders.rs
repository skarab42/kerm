//! Message reminder and cloud limits REST endpoint methods on [`ChatClient`].

use uuid::Uuid;

use super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::reminder::{CloudLimits, PostReminder, ReminderTarget, SetPostReminderRequest},
};

impl ChatClient {
    /// Sets a reminder on `post_id` (`POST /api/v4/users/me/posts/{post_id}/reminder`).
    ///
    /// Discards the raw response body once HTTP 2xx is verified (live kChat returns
    /// `201 {"status":"pending"}`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure (e.g. `422` for an invalid
    /// target time or `403` when custom reminder dates are restricted by the workspace plan).
    pub async fn set_post_reminder(
        &self,
        subdomain: &Subdomain,
        post_id: Uuid,
        target: ReminderTarget,
    ) -> Result<(), ApiError> {
        let path = format!("/api/v4/users/me/posts/{post_id}/reminder");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        let body = SetPostReminderRequest {
            target_time: target,
        };
        self.send_bytes(self.http.post(url).json(&body))
            .await
            .map(|_| ())
    }

    /// Lists active post reminders for the authenticated user (`GET /api/v4/users/me/reminders`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_reminders(
        &self,
        subdomain: &Subdomain,
    ) -> Result<Vec<PostReminder>, ApiError> {
        self.get_json(subdomain, "/api/v4/users/me/reminders").await
    }

    /// Deletes/cancels a post reminder (`DELETE /api/v4/users/me/reminders/{reminder_id}`).
    ///
    /// Discards the raw response body once HTTP 2xx is verified (live kChat returns
    /// `200 {"status":"OK"}`; empty `204` is also tolerated).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn delete_reminder(
        &self,
        subdomain: &Subdomain,
        reminder_id: Uuid,
    ) -> Result<(), ApiError> {
        let path = format!("/api/v4/users/me/reminders/{reminder_id}");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_bytes(self.http.delete(url)).await.map(|_| ())
    }

    /// Fetches workspace plan feature limits (`GET /api/v4/cloud/limits`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn get_cloud_limits(&self, subdomain: &Subdomain) -> Result<CloudLimits, ApiError> {
        self.get_json(subdomain, "/api/v4/cloud/limits").await
    }
}
