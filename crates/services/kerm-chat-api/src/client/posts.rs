//! Post-level read-state and pin mutation endpoints on [`ChatClient`].

use serde::Serialize;
use uuid::Uuid;

use super::ChatClient;
use crate::{ApiError, Subdomain};

#[derive(Serialize)]
struct SetPostUnreadBody {
    collapsed_threads_supported: bool,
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
}
