//! Post-level read-state, pin, acknowledgement, edit history, and thread-move endpoints on
//! [`ChatClient`].

use serde::Serialize;
use uuid::Uuid;

use super::{CONNECTION_ID_HEADER, ChatClient};
use crate::{
    ApiError, Subdomain,
    models::post::{Post, PostAcknowledgement},
};

#[derive(Serialize)]
struct SetPostUnreadBody {
    collapsed_threads_supported: bool,
}

#[derive(Serialize)]
struct MoveThreadBody {
    channel_id: Uuid,
}

fn post_ack_path(user_id: Uuid, post_id: Uuid) -> String {
    format!("/api/v4/users/{user_id}/posts/{post_id}/ack")
}

fn post_subpath(post_id: Uuid, suffix: &str) -> String {
    format!("/api/v4/posts/{post_id}/{suffix}")
}

impl ChatClient {
    /// Marks the channel containing `post_id` as unread starting from `post_id`
    /// (`POST /api/v4/users/:userId/posts/:postId/set_unread`).
    ///
    /// Sends `{"collapsed_threads_supported": true}` and discards the response body on any
    /// HTTP 2xx status so Mattermost `ChannelUnreadAt`, `{"status":"OK"}`, and empty `204`
    /// responses all succeed.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn mark_post_unread(
        &self,
        subdomain: &Subdomain,
        user_id: Uuid,
        post_id: Uuid,
    ) -> Result<(), ApiError> {
        let path = format!("/api/v4/users/{user_id}/posts/{post_id}/set_unread");
        self.post_json_discard(
            subdomain,
            &path,
            &SetPostUnreadBody {
                collapsed_threads_supported: true,
            },
        )
        .await
    }

    /// Pins `post_id` in its channel (`POST /api/v4/posts/:postId/pin`).
    ///
    /// Discards the response body on any HTTP 2xx status so `{"status":"OK"}`, empty `204`,
    /// and PHP/Laravel response quirks all succeed.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn pin_post(&self, subdomain: &Subdomain, post_id: Uuid) -> Result<(), ApiError> {
        let path = format!("/api/v4/posts/{post_id}/pin");
        self.post_empty_discard(subdomain, &path).await
    }

    /// Unpins `post_id` from its channel (`POST /api/v4/posts/:postId/unpin`).
    ///
    /// Discards the response body on any HTTP 2xx status so `{"status":"OK"}`, empty `204`,
    /// and PHP/Laravel response quirks all succeed.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn unpin_post(&self, subdomain: &Subdomain, post_id: Uuid) -> Result<(), ApiError> {
        let path = format!("/api/v4/posts/{post_id}/unpin");
        self.post_empty_discard(subdomain, &path).await
    }

    /// Records an acknowledgement by `user_id` on `post_id`
    /// (`POST /api/v4/users/:userId/posts/:postId/ack`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn acknowledge_post(
        &self,
        subdomain: &Subdomain,
        user_id: Uuid,
        post_id: Uuid,
    ) -> Result<PostAcknowledgement, ApiError> {
        let url = self
            .resolver
            .workspace_url(subdomain, &post_ack_path(user_id, post_id))?;
        self.send_json(self.http.post(url)).await
    }

    /// Removes `user_id`'s acknowledgement from `post_id`
    /// (`DELETE /api/v4/users/:userId/posts/:postId/ack`).
    ///
    /// Discards the response body on any HTTP 2xx status so `{"status":"OK"}`, empty `204`,
    /// and PHP/Laravel response quirks all succeed.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn unacknowledge_post(
        &self,
        subdomain: &Subdomain,
        user_id: Uuid,
        post_id: Uuid,
    ) -> Result<(), ApiError> {
        self.delete_discard(subdomain, &post_ack_path(user_id, post_id))
            .await
    }

    /// Moves the thread containing `post_id` into `channel_id`
    /// (`POST /api/v4/posts/:postId/move`).
    ///
    /// Sends `{"channel_id": channel_id}` and discards the response body on any HTTP 2xx
    /// status so `{"status":"OK"}`, empty `204`, and PHP/Laravel response quirks all succeed.
    /// This is a non-idempotent mutation and is never retried automatically.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure (for example `403 Forbidden`
    /// when lacking move permissions or `501 Not Implemented` when Wrangler is unavailable).
    pub async fn move_thread(
        &self,
        subdomain: &Subdomain,
        post_id: Uuid,
        channel_id: Uuid,
    ) -> Result<(), ApiError> {
        let body = MoveThreadBody { channel_id };
        self.post_json_discard(subdomain, &format!("/api/v4/posts/{post_id}/move"), &body)
            .await
    }

    /// Fetches the edit history revisions for `post_id`
    /// (`GET /api/v4/posts/:postId/edit_history`).
    ///
    /// Tolerates PHP `null` or `[]` responses by returning an empty `Vec`, while rejecting
    /// non-array JSON payloads. This is an idempotent read and uses the client's retry policy.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status (for example `403 Forbidden`), or JSON
    /// decoding failure.
    pub async fn get_post_edit_history(
        &self,
        subdomain: &Subdomain,
        post_id: Uuid,
    ) -> Result<Vec<Post>, ApiError> {
        let revisions: Option<Vec<Post>> = self
            .get_json(subdomain, &post_subpath(post_id, "edit_history"))
            .await?;
        Ok(revisions.unwrap_or_default())
    }

    /// Restores a previous edit-history revision `version_id` onto `post_id`
    /// (`POST /api/v4/posts/:postId/restore/:versionId`).
    ///
    /// Attaches the `Connection-Id` header alongside `X-Socket-Id` when a Pusher socket ID is
    /// configured on this client. This is a non-idempotent mutation and is never retried
    /// automatically.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status (for example `403 Forbidden` or
    /// `404 Not Found`), or JSON decoding failure.
    pub async fn restore_post_version(
        &self,
        subdomain: &Subdomain,
        post_id: Uuid,
        version_id: Uuid,
    ) -> Result<Post, ApiError> {
        let path = format!("/api/v4/posts/{post_id}/restore/{version_id}");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        let mut req = self.http.post(url);
        if let Some(socket_id) = self.current_socket_id() {
            req = req.header(CONNECTION_ID_HEADER, socket_id);
        }
        self.send_json(req).await
    }

    /// Fetches post info metadata for `post_id` (`GET /api/v4/posts/:postId/info`).
    ///
    /// This is an idempotent read and uses the client's retry policy.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn get_post_info(&self, sub: &Subdomain, post_id: Uuid) -> Result<Post, ApiError> {
        self.get_json(sub, &post_subpath(post_id, "info")).await
    }
}
