//! Collapsed Reply Threads (CRT) summary models for `GET /api/v4/users/me/teams/:teamId/threads`.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::{
    attachment::attachment_summary_from_props, post::fallback_summary_from_kind_and_props,
};
use crate::quirks::{empty_array_or_map, null_or_default};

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
    /// Post type (`None` or `""` for standard messages, `"mail_attachment"` for forwarded emails).
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    /// Creation timestamp in Unix milliseconds.
    #[serde(default, deserialize_with = "null_or_default")]
    pub create_at: u64,
    /// Arbitrary post properties (handles PHP `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub props: BTreeMap<String, Value>,
}

impl ThreadRootPost {
    /// Returns the first non-empty attachment summary (`title`, `pretext`, `text`, or `fallback`).
    #[must_use]
    pub fn attachment_summary(&self) -> Option<String> {
        attachment_summary_from_props(&self.props)
    }

    /// Returns the canonical plain-text fallback summary for this thread root post when `message`
    /// is empty: structured email attachment summary (`props["mail_attachment"]` on
    /// `mail_attachment` posts), falling back to webhook attachment summary
    /// (`props["attachments"]`).
    #[must_use]
    pub fn fallback_summary(&self) -> Option<String> {
        fallback_summary_from_kind_and_props(self.kind.as_deref(), &self.props)
    }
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
