//! Channel notification properties and sidebar category mutation endpoints on [`ChatClient`].

use uuid::Uuid;

use super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::{
        channel::{
            Channel, ChannelCategory, ChannelStats, UpdateChannelCategoryRequest,
            UpdateChannelNotifyPropsRequest,
        },
        post::PostList,
    },
    validation::validate_non_empty,
};

impl ChatClient {
    /// Creates or retrieves the 1-on-1 direct message channel between two team users
    /// (`POST /api/v4/channels/direct`).
    ///
    /// Idempotent: if a direct channel between `user_id_a` and `user_id_b` already exists, the
    /// server returns the existing channel.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn create_direct_channel(
        &self,
        subdomain: &Subdomain,
        user_id_a: Uuid,
        user_id_b: Uuid,
    ) -> Result<Channel, ApiError> {
        self.post_json(
            subdomain,
            "/api/v4/channels/direct",
            &[user_id_a, user_id_b],
        )
        .await
    }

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

    /// Lists IDs of posts deleted in `channel_id` since `since_ms` (Unix milliseconds)
    /// (`GET /api/v4/channels/:channelId/deleted_posts?since=:sinceMs`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_deleted_posts(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        since_ms: u64,
    ) -> Result<Vec<Uuid>, ApiError> {
        let path = format!("/api/v4/channels/{channel_id}/deleted_posts");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        url.query_pairs_mut()
            .append_pair("since", &since_ms.to_string());
        self.send_idempotent_json(self.http.get(url)).await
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

    /// Fetches per-channel statistics including `member_count`
    /// (`GET /api/v4/channels/:channelId/stats`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn get_channel_stats(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
    ) -> Result<ChannelStats, ApiError> {
        self.get_json(subdomain, &format!("/api/v4/channels/{channel_id}/stats"))
            .await
    }

    /// Lists pinned posts in channel `id` (`GET /api/v4/channels/:channelId/pinned`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_pinned_posts(&self, sub: &Subdomain, id: Uuid) -> Result<PostList, ApiError> {
        self.get_json(sub, &format!("/api/v4/channels/{id}/pinned"))
            .await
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
