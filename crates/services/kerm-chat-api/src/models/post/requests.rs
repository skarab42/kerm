//! Paginated post-list response and post/reaction write request payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{CreatePostMetadata, Post};
use crate::quirks::{empty_array_or_map, has_limitation, null_or_default, optional_uuid};

/// Paginated post list returned by `GET /api/v4/channels/:channelId/posts`.
#[derive(Debug, Clone, Deserialize)]
pub struct PostList {
    /// Ordered post UUIDs (typically newest-first from the server).
    #[serde(default, deserialize_with = "null_or_default")]
    pub order: Vec<Uuid>,
    /// Post map keyed by UUID (handles PHP empty array `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub posts: BTreeMap<Uuid, Post>,
    /// Cursor UUID pointing to older posts beyond the tail of `order` (newest-first).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub next_post_id: Option<Uuid>,
    /// Cursor UUID pointing to newer posts beyond the head of `order` (non-empty when detached from live tail).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub prev_post_id: Option<Uuid>,
    /// Whether more pages exist.
    #[serde(default, deserialize_with = "null_or_default")]
    pub has_next: bool,
    /// Whether history is truncated by the workspace's kSuite plan limit.
    #[serde(default, deserialize_with = "has_limitation")]
    pub has_limitation: bool,
}

/// Request payload for `POST /api/v4/posts`.
#[derive(Debug, Clone, Serialize)]
pub struct CreatePostRequest {
    /// Target channel UUID.
    pub channel_id: Uuid,
    /// Markdown message body (may be empty when `file_ids` is non-empty).
    pub message: String,
    /// Optional root post UUID when replying in a thread.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_id: Option<Uuid>,
    /// Optional uploaded file IDs to attach to the post.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_ids: Vec<String>,
    /// Optional structured post metadata (such as priority and acknowledgement flags).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<CreatePostMetadata>,
}

/// Request payload for `PUT /api/v4/posts/:postId/patch`.
#[derive(Debug, Clone, Serialize)]
pub struct PatchPostRequest {
    /// Updated Markdown message body.
    pub message: String,
}

/// Request payload for `POST /api/v4/reactions`.
#[derive(Debug, Clone, Serialize)]
pub struct AddReactionRequest {
    /// Reacting user UUID.
    pub user_id: Uuid,
    /// Target post UUID.
    pub post_id: Uuid,
    /// Emoji shortcode name without colons (e.g. `"+1"`, `"rocket"`).
    pub emoji_name: String,
}

/// Standard `{ "status": "OK" }` acknowledgement returned by kChat write endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct StatusOkResponse {
    /// Status string (typically `"OK"`).
    pub status: String,
}
