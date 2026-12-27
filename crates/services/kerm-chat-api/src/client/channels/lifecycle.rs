//! Channel lifecycle endpoints on [`ChatClient`] (create, browse/search, join, patch, archive,
//! restore, privacy conversion).

use std::collections::HashSet;

use uuid::Uuid;

use super::super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::channel::{
        Channel, ChannelMember, ChannelType, ConvertGroupMessageRequest, CreateChannelRequest,
        PatchChannelRequest, SearchChannelsRequest, SearchChannelsResponse,
        UpdateChannelPrivacyRequest,
    },
    validation::{
        MAX_GROUP_CHANNEL_USERS, MAX_PER_PAGE, MIN_GROUP_CHANNEL_USERS, validate_non_empty,
        validate_per_page,
    },
};

impl ChatClient {
    /// Creates a new public or private channel in a team (`POST /api/v4/channels`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `name` or `display_name` is empty or if `kind` is
    /// not [`ChannelType::Public`] / [`ChannelType::Private`], or [`ApiError`] on transport,
    /// HTTP status, or JSON decoding failure.
    pub async fn create_channel(
        &self,
        subdomain: &Subdomain,
        request: &CreateChannelRequest,
    ) -> Result<Channel, ApiError> {
        validate_non_empty("name", &request.name)?;
        validate_non_empty("display_name", &request.display_name)?;
        validate_public_or_private("type", request.kind)?;
        self.post_json(subdomain, "/api/v4/channels", request).await
    }

    async fn list_paginated_team_channels(
        &self,
        subdomain: &Subdomain,
        path: &str,
        page: u32,
        per_page: u32,
    ) -> Result<Vec<Channel>, ApiError> {
        let per_page_u16 = u16::try_from(per_page).map_err(|_| {
            ApiError::invalid_input("per_page", format!("must be between 1 and {MAX_PER_PAGE}"))
        })?;
        let valid_per_page = validate_per_page(per_page_u16)?;
        let mut url = self.resolver.workspace_url(subdomain, path)?;
        url.query_pairs_mut()
            .append_pair("page", &page.to_string())
            .append_pair("per_page", &valid_per_page.to_string());
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Lists paginated public channels in `team_id`
    /// (`GET /api/v4/teams/:teamId/channels?page=:page&per_page=:perPage`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `per_page` is outside `1..=200`, or [`ApiError`]
    /// on transport, HTTP status, or JSON decoding failure.
    pub async fn list_public_team_channels(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        page: u32,
        per_page: u32,
    ) -> Result<Vec<Channel>, ApiError> {
        let path = format!("/api/v4/teams/{team_id}/channels");
        self.list_paginated_team_channels(subdomain, &path, page, per_page)
            .await
    }

    /// Lists paginated archived (soft-deleted) channels in `team_id`
    /// (`GET /api/v4/teams/:teamId/channels/deleted?page=:page&per_page=:perPage`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `per_page` is outside `1..=200`, or [`ApiError`]
    /// on transport, HTTP status, or JSON decoding failure.
    pub async fn list_deleted_team_channels(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        page: u32,
        per_page: u32,
    ) -> Result<Vec<Channel>, ApiError> {
        let mut path = format!("/api/v4/teams/{team_id}/channels");
        path.push_str("/deleted");
        self.list_paginated_team_channels(subdomain, &path, page, per_page)
            .await
    }

    /// Searches channels across teams (`POST /api/v4/channels/search`).
    ///
    /// Short-circuits with an empty vector without hitting the network when `request.term` is
    /// blank (live Infomaniak kChat returns HTTP `422` when `term` is empty).
    /// Tolerates both bare JSON arrays `[Channel, ...]` and wrapped objects
    /// `{"channels": [Channel, ...]}`.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn search_channels(
        &self,
        subdomain: &Subdomain,
        request: &SearchChannelsRequest,
    ) -> Result<Vec<Channel>, ApiError> {
        if request.term.trim().is_empty() {
            return Ok(Vec::new());
        }
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/channels/search")?;
        let response: SearchChannelsResponse = self
            .send_idempotent_json(self.http.post(url).json(request))
            .await?;
        Ok(response.into_channels())
    }

    /// Adds `user_id` as a member of `channel_id` (`POST /api/v4/channels/:channelId/members`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn join_channel(
        &self,
        sub: &Subdomain,
        channel_id: Uuid,
        user_id: Uuid,
    ) -> Result<ChannelMember, ApiError> {
        let body = serde_json::json!({ "user_id": user_id });
        let url = self
            .resolver
            .workspace_url(sub, &format!("/api/v4/channels/{channel_id}/members"))?;
        self.send_json(self.http.post(url).json(&body)).await
    }

    /// Partially updates a channel's metadata (`PUT /api/v4/channels/:channelId/patch`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `request` has no fields set, or [`ApiError`] on
    /// transport, HTTP status, or JSON decoding failure.
    pub async fn patch_channel(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        request: &PatchChannelRequest,
    ) -> Result<Channel, ApiError> {
        if request.is_empty() {
            return Err(ApiError::invalid_input(
                "patch",
                "must specify at least one field to update",
            ));
        }
        let path = format!("/api/v4/channels/{channel_id}/patch");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_json(self.http.put(url).json(request)).await
    }

    /// Archives (soft-deletes) a channel (`DELETE /api/v4/channels/:channelId`).
    ///
    /// Discards the response body on any HTTP 2xx status.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn archive_channel(&self, sub: &Subdomain, id: Uuid) -> Result<(), ApiError> {
        self.delete_discard(sub, &format!("/api/v4/channels/{id}"))
            .await
    }

    /// Restores an archived channel (`POST /api/v4/channels/:channelId/restore`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn restore_channel(&self, sub: &Subdomain, id: Uuid) -> Result<Channel, ApiError> {
        let p = format!("/api/v4/channels/{id}/restore");
        self.send_json(self.http.post(self.resolver.workspace_url(sub, &p)?))
            .await
    }

    /// Converts a channel between public (`"O"`) and private (`"P"`)
    /// (`PUT /api/v4/channels/:channelId/privacy`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `privacy` is not [`ChannelType::Public`] /
    /// [`ChannelType::Private`], or [`ApiError`] on transport, HTTP status, or JSON decoding
    /// failure.
    pub async fn update_channel_privacy(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        privacy: ChannelType,
    ) -> Result<Channel, ApiError> {
        validate_public_or_private("privacy", privacy)?;
        let path = format!("/api/v4/channels/{channel_id}/privacy");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        let body = UpdateChannelPrivacyRequest { privacy };
        self.send_json(self.http.put(url).json(&body)).await
    }

    /// Creates or retrieves a group direct message channel for `user_ids`
    /// (`POST /api/v4/channels/group`).
    ///
    /// Mattermost/kChat requires between 3 and 8 distinct user IDs (including the current user).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `user_ids` has fewer than 3 or more than 8 entries
    /// or contains duplicate IDs, or [`ApiError`] on transport, HTTP status, or JSON decoding
    /// failure.
    pub async fn create_group_channel(
        &self,
        subdomain: &Subdomain,
        user_ids: &[Uuid],
    ) -> Result<Channel, ApiError> {
        if !(MIN_GROUP_CHANNEL_USERS..=MAX_GROUP_CHANNEL_USERS).contains(&user_ids.len()) {
            return Err(ApiError::invalid_input(
                "user_ids",
                format!(
                    "must contain between {MIN_GROUP_CHANNEL_USERS} and {MAX_GROUP_CHANNEL_USERS} user IDs"
                ),
            ));
        }
        let unique: HashSet<Uuid> = user_ids.iter().copied().collect();
        if unique.len() != user_ids.len() {
            return Err(ApiError::invalid_input(
                "user_ids",
                "must not contain duplicate user IDs",
            ));
        }
        self.post_json(subdomain, "/api/v4/channels/group", user_ids)
            .await
    }

    /// Searches group direct message channels matching `term`
    /// (`POST /api/v4/channels/group/search`).
    ///
    /// Short-circuits with an empty vector without hitting the network when `term` is blank.
    /// Tolerates both bare JSON arrays `[Channel, ...]` and wrapped objects
    /// `{"channels": [Channel, ...]}`.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn search_group_channels(
        &self,
        subdomain: &Subdomain,
        term: &str,
    ) -> Result<Vec<Channel>, ApiError> {
        let trimmed = term.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/channels/group/search")?;
        let body = serde_json::json!({ "term": trimmed });
        let response: SearchChannelsResponse = self
            .send_idempotent_json(self.http.post(url).json(&body))
            .await?;
        Ok(response.into_channels())
    }

    /// Converts a group direct message channel into a private channel in `request.team_id`
    /// (`POST /api/v4/channels/:channelId/convert_to_channel?team_id=:teamId`).
    ///
    /// Sends `team_id` in both the query string and the JSON body to match Mattermost v10.5.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `display_name` or `name` is empty, or [`ApiError`]
    /// on transport, HTTP status, or JSON decoding failure.
    pub async fn convert_group_message_to_private_channel(
        &self,
        subdomain: &Subdomain,
        request: &ConvertGroupMessageRequest,
    ) -> Result<Channel, ApiError> {
        validate_non_empty("display_name", &request.display_name)?;
        validate_non_empty("name", &request.name)?;
        let path = format!("/api/v4/channels/{}/convert_to_channel", request.channel_id);
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        url.query_pairs_mut()
            .append_pair("team_id", &request.team_id.to_string());
        self.send_json(self.http.post(url).json(request)).await
    }
}

fn validate_public_or_private(field: &'static str, kind: ChannelType) -> Result<(), ApiError> {
    match kind {
        ChannelType::Public | ChannelType::Private => Ok(()),
        ChannelType::Direct | ChannelType::Group => Err(ApiError::invalid_input(
            field,
            "must be public ('O') or private ('P')",
        )),
    }
}
