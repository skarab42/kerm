//! Channel membership, group, and guest management endpoints on [`ChatClient`].

use serde::Serialize;
use url::Url;
use uuid::Uuid;

use super::super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::{
        channel::{
            ChannelGroup, ChannelGroupsResponse, ChannelMember, PendingGuestInvite,
            UpdateSchemeRolesRequest,
        },
        user::User,
    },
    validation::{validate_non_empty, validate_per_page},
};

macro_rules! define_channel_get {
    (
        $(#[$meta:meta])*
        $fn_name:ident, $suffix:literal -> $response:ty
    ) => {
        $(#[$meta])*
        pub async fn $fn_name(
            &self,
            subdomain: &Subdomain,
            channel_id: Uuid,
        ) -> Result<$response, ApiError> {
            self.get_json(subdomain, &format!("/api/v4/channels/{channel_id}/{}", $suffix))
                .await
        }
    };
}

impl ChatClient {
    fn channel_member_url(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        user_id: Uuid,
        suffix: &str,
    ) -> Result<Url, ApiError> {
        let path = format!("/api/v4/channels/{channel_id}/members/{user_id}{suffix}");
        self.resolver.workspace_url(subdomain, &path)
    }

    /// Lists paginated members of `channel_id`
    /// (`GET /api/v4/channels/:channelId/members?page=:page&per_page=:perPage`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `per_page` is outside `1..=200`, or [`ApiError`]
    /// on transport, HTTP status, or JSON decoding failure.
    pub async fn get_channel_members(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        page: u32,
        per_page: u16,
    ) -> Result<Vec<ChannelMember>, ApiError> {
        let valid_per_page = validate_per_page(per_page)?;
        let path = format!("/api/v4/channels/{channel_id}/members");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        url.query_pairs_mut()
            .append_pair("page", &page.to_string())
            .append_pair("per_page", &valid_per_page.to_string());
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Removes `user_id` from `channel_id`
    /// (`DELETE /api/v4/channels/:channelId/members/:userId`).
    ///
    /// Discards the response body on any HTTP 2xx status.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn remove_channel_member(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        user_id: Uuid,
    ) -> Result<(), ApiError> {
        let url = self.channel_member_url(subdomain, channel_id, user_id, "")?;
        self.send_bytes(self.http.delete(url)).await.map(|_| ())
    }

    /// Updates scheme roles (`scheme_user`, `scheme_admin`) for `user_id` in `channel_id`
    /// (`PUT /api/v4/channels/:channelId/members/:userId/schemeRoles`).
    ///
    /// Discards the response body on any HTTP 2xx status.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn update_channel_member_scheme_roles(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        user_id: Uuid,
        request: &UpdateSchemeRolesRequest,
    ) -> Result<(), ApiError> {
        let url = self.channel_member_url(subdomain, channel_id, user_id, "/schemeRoles")?;
        self.send_bytes(self.http.put(url).json(request)).await?;
        Ok(())
    }

    /// Lists user groups linked to `channel_id` (`GET /api/v4/channels/:channelId/groups`).
    ///
    /// Tolerates both Infomaniak's bare JSON array `[ChannelGroup, ...]` and standard
    /// Mattermost's wrapped object `{"groups": [ChannelGroup, ...], "total_group_count": ...}`.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_channel_groups(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
    ) -> Result<Vec<ChannelGroup>, ApiError> {
        let path = format!("/api/v4/channels/{channel_id}/groups");
        let response: ChannelGroupsResponse = self.get_json(subdomain, &path).await?;
        Ok(response.into_groups())
    }

    define_channel_get!(
        /// Lists external guest users in `channel_id`
        /// (`GET /api/v4/channels/:channelId/members/list_guest`).
        ///
        /// # Errors
        ///
        /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
        list_channel_guests, "members/list_guest" -> Vec<User>
    );

    define_channel_get!(
        /// Lists pending external guest email invitations for `channel_id`
        /// (`GET /api/v4/channels/:channelId/members/pending_guest`).
        ///
        /// # Errors
        ///
        /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
        list_channel_pending_guests, "members/pending_guest" -> Vec<PendingGuestInvite>
    );

    /// Cancels a pending guest email invitation (`DELETE /api/v4/teams/invites/email`).
    ///
    /// Sends `{ "id": invite_id }` as the JSON request body and discards the response body on
    /// any HTTP 2xx status.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `invite_id` is empty or whitespace-only, or
    /// [`ApiError`] on transport or HTTP status failure.
    pub async fn cancel_pending_guest_invite(
        &self,
        subdomain: &Subdomain,
        invite_id: &str,
    ) -> Result<(), ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            id: &'a str,
        }

        let invite_id = validate_non_empty("invite_id", invite_id)?;
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/teams/invites/email")?;
        self.send_bytes(self.http.delete(url).json(&Body { id: invite_id }))
            .await?;
        Ok(())
    }
}
