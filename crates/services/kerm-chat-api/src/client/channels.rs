//! Channel notification properties, lifecycle, and sidebar category mutation endpoints on
//! [`ChatClient`].

mod lifecycle;
mod members;

use std::collections::BTreeMap;

use serde::Serialize;
use uuid::Uuid;

use super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::{
        channel::{
            BatchUpdatedCategory, Channel, ChannelCategory, ChannelStats,
            CreateChannelCategoryRequest, UpdateChannelCategoryRequest,
            UpdateChannelNotifyPropsRequest, ViewChannelResponse,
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

    /// Creates a new sidebar channel category
    /// (`POST /api/v4/users/me/teams/:teamId/channels/categories`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `request.display_name` is empty, or [`ApiError`] on
    /// transport, HTTP status, or JSON decoding failure.
    pub async fn create_channel_category(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        request: &CreateChannelCategoryRequest,
    ) -> Result<ChannelCategory, ApiError> {
        validate_non_empty("display_name", &request.display_name)?;
        let path = format!("/api/v4/users/me/teams/{team_id}/channels/categories");
        self.post_json(subdomain, &path, request).await
    }

    /// Updates a sidebar channel category (including its `muted`, `collapsed`, and `sorting` flags)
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

    /// Batch-updates multiple sidebar channel categories
    /// (`PUT /api/v4/users/me/teams/:teamId/channels/categories`).
    ///
    /// Returns partial [`BatchUpdatedCategory`] records (`id`, `sorting`, `channel_ids`) matching
    /// real kChat responses, which omit `type`, `display_name`, `collapsed`, `muted`, `user_id`,
    /// and `team_id`. Short-circuits with an empty vector without hitting the network when
    /// `categories` is empty.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if any category ID is empty or contains unsafe path
    /// characters, or [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn update_channel_categories(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        categories: &[UpdateChannelCategoryRequest],
    ) -> Result<Vec<BatchUpdatedCategory>, ApiError> {
        if categories.is_empty() {
            return Ok(Vec::new());
        }
        for category in categories {
            validate_category_id(&category.id)?;
        }
        let path = format!("/api/v4/users/me/teams/{team_id}/channels/categories");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_json(self.http.put(url).json(categories)).await
    }

    /// Deletes a custom sidebar channel category
    /// (`DELETE /api/v4/users/me/teams/:teamId/channels/categories/:categoryId`).
    ///
    /// Discards the response body on any HTTP 2xx status.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `category_id` is empty or contains unsafe path
    /// characters, or [`ApiError`] on transport or HTTP status failure.
    pub async fn delete_channel_category(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        category_id: &str,
    ) -> Result<(), ApiError> {
        let category_id = validate_category_id(category_id)?;
        let path = format!("/api/v4/users/me/teams/{team_id}/channels/categories");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.push(category_id);
        }
        self.send_bytes(self.http.delete(url)).await?;
        Ok(())
    }

    /// Updates the display order of sidebar channel categories
    /// (`PUT /api/v4/users/me/teams/:teamId/channels/categories/order`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if any category ID in `order` is empty or contains
    /// unsafe path characters, or [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn update_channel_category_order(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        order: &[String],
    ) -> Result<Vec<String>, ApiError> {
        for id in order {
            validate_category_id(id)?;
        }
        let path = format!("/api/v4/users/me/teams/{team_id}/channels/categories/order");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_json(self.http.put(url).json(order)).await
    }

    /// Marks multiple channels as read in a single batch request
    /// (`POST /api/v4/channels/members/me/mark_read`).
    ///
    /// Short-circuits without hitting the network when `channel_ids` is empty.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn mark_channels_read(
        &self,
        subdomain: &Subdomain,
        channel_ids: &[Uuid],
    ) -> Result<ViewChannelResponse, ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            channel_ids: &'a [Uuid],
        }

        if channel_ids.is_empty() {
            return Ok(ViewChannelResponse {
                status: "OK".to_owned(),
                last_viewed_at_times: BTreeMap::new(),
            });
        }
        self.post_json(
            subdomain,
            "/api/v4/channels/members/me/mark_read",
            &Body { channel_ids },
        )
        .await
    }

    /// Fetches per-channel statistics (member, guest, pinned post, and file counts)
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
