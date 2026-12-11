//! Channel notification properties and sidebar category mutation endpoints on [`ChatClient`].

use uuid::Uuid;

use super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::channel::{
        ChannelCategory, UpdateChannelCategoryRequest, UpdateChannelNotifyPropsRequest,
    },
    validation::validate_non_empty,
};

impl ChatClient {
    /// Updates per-channel notification properties (including mute state via `mark_unread`)
    /// (`PUT /api/v4/channels/:channelId/members/:userId/notify_props`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn update_channel_notify_props(
        &self,
        subdomain: &Subdomain,
        body: &UpdateChannelNotifyPropsRequest,
    ) -> Result<(), ApiError> {
        let path = format!(
            "/api/v4/channels/{}/members/{}/notify_props",
            body.channel_id, body.user_id
        );
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_bytes(self.http.put(url).json(body)).await?;
        Ok(())
    }

    /// Updates a sidebar channel category (including its `muted` and `collapsed` flags)
    /// (`PUT /api/v4/users/me/teams/:teamId/channels/categories/:categoryId`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `category.id` is empty or contains unsafe path
    /// characters, or [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn update_channel_category(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        category: &UpdateChannelCategoryRequest,
    ) -> Result<ChannelCategory, ApiError> {
        let category_id = validate_category_id(&category.id)?;
        let path = format!("/api/v4/users/me/teams/{team_id}/channels/categories");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.push(category_id);
        }
        self.send_json(self.http.put(url).json(category)).await
    }
}

fn validate_category_id(raw: &str) -> Result<&str, ApiError> {
    let trimmed = validate_non_empty("category_id", raw)?;
    let unsafe_segment = trimmed == "."
        || trimmed == ".."
        || trimmed.contains(['/', '\\', '?', '#'])
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace());
    if unsafe_segment {
        return Err(ApiError::invalid_input(
            "category_id",
            "must be a single safe URL path segment",
        ));
    }
    Ok(trimmed)
}
