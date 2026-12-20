//! REST and `/broadcasting/auth` endpoint methods on [`ChatClient`].

use serde::Serialize;
use uuid::Uuid;

use super::{ChannelPostsQuery, ChatClient, PostPageCursor};
use crate::{
    ApiError, Subdomain,
    models::{
        broadcast::BroadcastAuth,
        channel::{
            Channel, ChannelCategoriesResponse, ChannelMember, TeamUnread, ViewChannelResponse,
        },
        post::{
            AddReactionRequest, CreatePostRequest, PatchPostRequest, Post, PostList, Reaction,
            StatusOkResponse,
        },
        server::Server,
        user::{CurrentUser, UpdateUserStatusRequest, User, UserStatus},
    },
    validation::{validate_non_empty, validate_per_page},
};

impl ChatClient {
    /// Lists all kChat workspaces accessible to the authenticated token.
    ///
    /// Targets the canonical root host (`GET /api/v4/users/me/servers?user=true&status=true`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_servers(&self) -> Result<Vec<Server>, ApiError> {
        let mut url = self.resolver.root_url("/api/v4/users/me/servers")?;
        url.query_pairs_mut()
            .append_pair("user", "true")
            .append_pair("status", "true");
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Fetches the current authenticated user for a workspace (`GET /api/v4/users/me`).
    /// # Errors
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn get_me(&self, subdomain: &Subdomain) -> Result<CurrentUser, ApiError> {
        let url = self.resolver.workspace_url(subdomain, "/api/v4/users/me")?;
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Fetches team-level unread counters (`GET /api/v4/users/me/teams/unread`).
    /// # Errors
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_team_unreads(
        &self,
        subdomain: &Subdomain,
    ) -> Result<Vec<TeamUnread>, ApiError> {
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/me/teams/unread")?;
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Lists all channels for the authenticated user in `team_id`.
    /// # Errors
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_team_channels(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
    ) -> Result<Vec<Channel>, ApiError> {
        let path = format!("/api/v4/users/me/teams/{team_id}/channels");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Lists per-channel membership snapshots in `team_id` (required for unread calculation).
    /// # Errors
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_channel_members(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
    ) -> Result<Vec<ChannelMember>, ApiError> {
        let path = format!("/api/v4/users/me/teams/{team_id}/channels/members");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Lists sidebar channel categories in `team_id`.
    /// # Errors
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_channel_categories(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
    ) -> Result<ChannelCategoriesResponse, ApiError> {
        let path = format!("/api/v4/users/me/teams/{team_id}/channels/categories");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Fetches a page of posts for `channel_id` (`GET /api/v4/channels/:channelId/posts`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `per_page` is outside `1..=200`, or [`ApiError`]
    /// on transport, HTTP status, or JSON decoding failure.
    pub async fn list_channel_posts(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        query: &ChannelPostsQuery,
    ) -> Result<PostList, ApiError> {
        let path = format!("/api/v4/channels/{channel_id}/posts");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;

        let cursor_param = match query.cursor {
            PostPageCursor::Latest => None,
            PostPageCursor::Before(id) => Some(("before", id)),
            PostPageCursor::After(id) => Some(("after", id)),
            PostPageCursor::Around(id) => Some(("around", id)),
        };
        if let Some((key, id)) = cursor_param {
            url.query_pairs_mut().append_pair(key, &id.to_string());
        }
        if let Some(per_page) = query.per_page {
            let valid = validate_per_page(per_page)?;
            url.query_pairs_mut()
                .append_pair("per_page", &valid.to_string());
        }

        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Fetches user profiles in batch (`POST /api/v4/users/ids`).
    ///
    /// Returns an empty vector without hitting the network when `user_ids` is empty.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn get_users_by_ids(
        &self,
        subdomain: &Subdomain,
        user_ids: &[Uuid],
    ) -> Result<Vec<User>, ApiError> {
        if user_ids.is_empty() {
            return Ok(Vec::new());
        }
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/ids")?;
        self.send_idempotent_json(self.http.post(url).json(user_ids))
            .await
    }

    /// Fetches user presence statuses in batch (`POST /api/v4/users/status/ids`).
    ///
    /// Returns an empty vector without hitting the network when `user_ids` is empty.
    /// # Errors
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn get_user_statuses_by_ids(
        &self,
        subdomain: &Subdomain,
        user_ids: &[Uuid],
    ) -> Result<Vec<UserStatus>, ApiError> {
        if user_ids.is_empty() {
            return Ok(Vec::new());
        }
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/status/ids")?;
        self.send_idempotent_json(self.http.post(url).json(user_ids))
            .await
    }

    /// Fetches the authenticated user's own presence status (`GET /api/v4/users/me/status`).
    /// # Errors
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn get_my_status(&self, subdomain: &Subdomain) -> Result<UserStatus, ApiError> {
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/me/status")?;
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Updates the authenticated user's presence status (`PUT /api/v4/users/me/status`).
    /// # Errors
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn update_my_status(
        &self,
        subdomain: &Subdomain,
        request: &UpdateUserStatusRequest,
    ) -> Result<UserStatus, ApiError> {
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/me/status")?;
        self.send_json(self.http.put(url).json(request)).await
    }

    /// Fetches a single post by UUID (`GET /api/v4/posts/{post_id}`).
    /// # Errors
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn get_post(&self, subdomain: &Subdomain, post_id: Uuid) -> Result<Post, ApiError> {
        let path = format!("/api/v4/posts/{post_id}");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Sends a new post (`POST /api/v4/posts`).
    /// # Errors
    /// Returns [`ApiError::InvalidInput`] if the message is empty and `file_ids` is empty,
    /// or [`ApiError`] on failure.
    pub async fn create_post(
        &self,
        subdomain: &Subdomain,
        request: &CreatePostRequest,
    ) -> Result<Post, ApiError> {
        if request.file_ids.is_empty() {
            validate_non_empty("message", &request.message)?;
        }
        let url = self.resolver.workspace_url(subdomain, "/api/v4/posts")?;
        self.send_json(self.http.post(url).json(request)).await
    }

    /// Partially updates an existing post (`PUT /api/v4/posts/:postId/patch`).
    /// # Errors
    /// Returns [`ApiError::InvalidInput`] if the message is empty, or [`ApiError`] on failure.
    pub async fn patch_post(
        &self,
        subdomain: &Subdomain,
        post_id: Uuid,
        request: &PatchPostRequest,
    ) -> Result<Post, ApiError> {
        validate_non_empty("message", &request.message)?;
        let path = format!("/api/v4/posts/{post_id}/patch");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_json(self.http.put(url).json(request)).await
    }

    /// Deletes an existing post (`DELETE /api/v4/posts/:postId`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn delete_post(
        &self,
        subdomain: &Subdomain,
        post_id: Uuid,
    ) -> Result<StatusOkResponse, ApiError> {
        let path = format!("/api/v4/posts/{post_id}");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        self.send_json(self.http.delete(url)).await
    }

    /// Adds an emoji reaction to a post (`POST /api/v4/reactions`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `emoji_name` is empty, or [`ApiError`] on failure.
    pub async fn add_reaction(
        &self,
        subdomain: &Subdomain,
        request: &AddReactionRequest,
    ) -> Result<Reaction, ApiError> {
        validate_non_empty("emoji_name", &request.emoji_name)?;
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/reactions")?;
        self.send_json(self.http.post(url).json(request)).await
    }

    /// Removes the authenticated user's emoji reaction from a post
    /// (`DELETE /api/v4/users/me/posts/:postId/reactions/:emojiName`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `emoji_name` is empty, or [`ApiError`] on failure.
    pub async fn remove_reaction(
        &self,
        subdomain: &Subdomain,
        post_id: Uuid,
        emoji_name: &str,
    ) -> Result<StatusOkResponse, ApiError> {
        let emoji_name = validate_non_empty("emoji_name", emoji_name)?;
        let path = format!("/api/v4/users/me/posts/{post_id}/reactions");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.push(emoji_name);
        }
        self.send_json(self.http.delete(url)).await
    }

    /// Marks `channel_id` as viewed (`POST /api/v4/channels/members/me/view`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn view_channel(
        &self,
        subdomain: &Subdomain,
        channel_id: Uuid,
        prev_channel_id: Option<Uuid>,
    ) -> Result<ViewChannelResponse, ApiError> {
        #[derive(Serialize)]
        struct Body {
            channel_id: Uuid,
            #[serde(skip_serializing_if = "Option::is_none")]
            prev_channel_id: Option<Uuid>,
        }

        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/channels/members/me/view")?;
        let body = Body {
            channel_id,
            prev_channel_id,
        };
        self.send_json(self.http.post(url).json(&body)).await
    }

    /// Authorizes a private or presence Pusher channel (`POST /broadcasting/auth`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `socket_id` or `channel_name` is empty, or
    /// [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn authorize_broadcasting_channel(
        &self,
        subdomain: &Subdomain,
        socket_id: &str,
        channel_name: &str,
    ) -> Result<BroadcastAuth, ApiError> {
        let socket_id = validate_non_empty("socket_id", socket_id)?;
        let channel_name = validate_non_empty("channel_name", channel_name)?;
        let url = self
            .resolver
            .workspace_url(subdomain, "/broadcasting/auth")?;

        let form = [("socket_id", socket_id), ("channel_name", channel_name)];
        self.send_json(self.http.post(url).form(&form)).await
    }
}
