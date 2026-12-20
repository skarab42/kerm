//! kChat conference (`/api/v4/conferences`) REST endpoints on [`ChatClient`].

use serde::Serialize;
use url::Url;

use super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::conference::{Conference, ConferenceJoin},
    validation::validate_path_segment,
};

impl ChatClient {
    /// Lists active kMeet conferences visible to the authenticated user
    /// (`GET /api/v4/conferences`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_conferences(&self, sub: &Subdomain) -> Result<Vec<Conference>, ApiError> {
        let req = self
            .http
            .get(self.resolver.workspace_url(sub, "/api/v4/conferences")?);
        self.send_idempotent_json(req).await
    }

    /// Starts a new kMeet conference in `channel_id` (`POST /api/v4/conferences`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `channel_id` is empty or contains invalid characters,
    /// or [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn start_conference(
        &self,
        subdomain: &Subdomain,
        channel_id: &str,
    ) -> Result<ConferenceJoin, ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            channel_id: &'a str,
        }

        let channel_id = validate_path_segment("channel_id", channel_id)?;
        self.post_json(subdomain, "/api/v4/conferences", &Body { channel_id })
            .await
    }

    /// Joins an active conference by `call_id` (`POST /api/v4/conferences/:callId/answer`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `call_id` is empty or contains invalid path characters,
    /// or [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn answer_conference(
        &self,
        sub: &Subdomain,
        id: &str,
    ) -> Result<ConferenceJoin, ApiError> {
        self.send_json(
            self.http
                .post(self.conference_action_url(sub, id, "answer")?),
        )
        .await
    }

    /// Cancels an active conference by `call_id` (`POST /api/v4/conferences/:callId/cancel`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `call_id` is empty or contains invalid path characters,
    /// or [`ApiError`] on transport or HTTP status failure.
    pub async fn cancel_conference(&self, sub: &Subdomain, id: &str) -> Result<(), ApiError> {
        self.post_conference_action(sub, id, "cancel").await
    }

    /// Declines an incoming conference by `call_id` (`POST /api/v4/conferences/:callId/decline`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `call_id` is empty or contains invalid path characters,
    /// or [`ApiError`] on transport or HTTP status failure.
    pub async fn decline_conference(&self, sub: &Subdomain, id: &str) -> Result<(), ApiError> {
        self.post_conference_action(sub, id, "decline").await
    }

    async fn post_conference_action(
        &self,
        subdomain: &Subdomain,
        call_id: &str,
        action: &str,
    ) -> Result<(), ApiError> {
        let url = self.conference_action_url(subdomain, call_id, action)?;
        self.send_bytes(self.http.post(url)).await?;
        Ok(())
    }

    fn conference_action_url(
        &self,
        subdomain: &Subdomain,
        call_id: &str,
        action: &str,
    ) -> Result<Url, ApiError> {
        let call_id = validate_path_segment("call_id", call_id)?;
        let mut url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/conferences")?;
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.push(call_id).push(action);
        }
        Ok(url)
    }
}
