//! Collapsed Reply Threads (CRT) summary models for `GET /api/v4/users/me/teams/:teamId/threads`.

use serde::Deserialize;
use uuid::Uuid;

use crate::quirks::null_or_default;

/// Minimal root-post payload embedded in a [`ThreadSummary`].
///
/// Intentionally omits `metadata` so PHP empty-string placeholders (`""`) returned on some
/// Infomaniak thread endpoints never fail deserialization.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ThreadRootPost {
    /// Post UUID (matches [`ThreadSummary::id`]).
    pub id: Uuid,
    /// Channel containing the root post.
    pub channel_id: Uuid,
    /// Author UUID of the root post.
    pub user_id: Uuid,
    /// Markdown body of the root post.
    #[serde(default, deserialize_with = "null_or_default")]
    pub message: String,
    /// Creation timestamp in Unix milliseconds.
    #[serde(default, deserialize_with = "null_or_default")]
    pub create_at: u64,
}

/// Summary of a followed thread returned by the CRT threads list endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ThreadSummary {
    /// Root post UUID (also the thread identifier).
    pub id: Uuid,
    /// Total number of replies in the thread.
    #[serde(default, deserialize_with = "null_or_default")]
    pub reply_count: u64,
    /// Timestamp of the latest reply in Unix milliseconds.
    #[serde(default, deserialize_with = "null_or_default")]
    pub last_reply_at: u64,
    /// Timestamp when the user last viewed the thread in Unix milliseconds.
    #[serde(default, deserialize_with = "null_or_default")]
    pub last_viewed_at: u64,
    /// Number of unread replies in this thread.
    #[serde(default, deserialize_with = "null_or_default")]
    pub unread_replies: u64,
    /// Number of unread mentions in this thread.
    #[serde(default, deserialize_with = "null_or_default")]
    pub unread_mentions: u64,
    /// Embedded root post preview.
    pub post: ThreadRootPost,
}

/// Response payload for `GET /api/v4/users/me/teams/:teamId/threads`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct UserThreadsResponse {
    /// Total number of matching threads.
    #[serde(default, deserialize_with = "null_or_default")]
    pub total: u64,
    /// Total unread followed threads in the team.
    #[serde(default, deserialize_with = "null_or_default")]
    pub total_unread_threads: u64,
    /// Total unread mentions across followed threads in the team.
    #[serde(default, deserialize_with = "null_or_default")]
    pub total_unread_mentions: u64,
    /// Page of thread summaries.
    #[serde(default, deserialize_with = "null_or_default")]
    pub threads: Vec<ThreadSummary>,
}
