//! Post, attachment metadata, and paginated post-list models.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub use super::attachment::{AttachmentField, MessageAttachment};
use super::attachment::{attachment_summary_from_props, parse_message_attachments};
use crate::quirks::{empty_array_or_map, has_limitation, null_or_default, optional_uuid};

/// Attachment metadata inside [`PostMetadata`].
#[derive(Debug, Clone, Deserialize)]
pub struct FileInfo {
    /// File identifier.
    pub id: String,
    /// Original filename.
    pub name: String,
    /// Optional file extension.
    #[serde(default)]
    pub extension: Option<String>,
    /// File size in bytes.
    #[serde(default)]
    pub size: Option<u64>,
    /// MIME type string.
    #[serde(default)]
    pub mime_type: Option<String>,
    /// Whether a raster preview image exists.
    #[serde(default, deserialize_with = "null_or_default")]
    pub has_preview_image: bool,
}

/// External embed entry inside [`PostMetadata`].
#[derive(Debug, Clone, Deserialize)]
pub struct PostEmbed {
    /// Embed type (`opengraph`, `image`, `link`, etc.).
    #[serde(rename = "type")]
    pub kind: String,
    /// Optional target URL.
    #[serde(default)]
    pub url: Option<String>,
    /// Arbitrary embed metadata (handles PHP `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub data: BTreeMap<String, Value>,
}

/// Emoji reaction attached to a [`Post`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Reaction {
    /// Reacting user UUID.
    pub user_id: Uuid,
    /// Target post UUID.
    pub post_id: Uuid,
    /// Emoji shortcode name (without colons).
    pub emoji_name: String,
    /// Creation timestamp in Unix milliseconds.
    #[serde(default)]
    pub create_at: Option<u64>,
}

/// Rich metadata attached to a [`Post`].
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PostMetadata {
    /// External link/image embeds.
    #[serde(default, deserialize_with = "null_or_default")]
    pub embeds: Vec<PostEmbed>,
    /// Attached files.
    #[serde(default, deserialize_with = "null_or_default")]
    pub files: Vec<FileInfo>,
    /// Reactions on this post.
    #[serde(default, deserialize_with = "null_or_default")]
    pub reactions: Vec<Reaction>,
}

/// Single chat message or system event in a kChat channel.
#[derive(Debug, Clone, Deserialize)]
pub struct Post {
    /// Post UUID.
    pub id: Uuid,
    /// Parent channel UUID.
    pub channel_id: Uuid,
    /// Author user UUID.
    pub user_id: Uuid,
    /// Root post UUID when this post is a thread reply (`None` for root messages).
    #[serde(default, deserialize_with = "optional_uuid")]
    pub root_id: Option<Uuid>,
    /// Raw Markdown message body.
    pub message: String,
    /// Post type (`None` or `""` for standard messages, `"system_*"` for system notices).
    #[serde(rename = "type", default)]
    pub kind: Option<String>,
    /// Creation timestamp in Unix milliseconds.
    pub create_at: u64,
    /// Last update timestamp in Unix milliseconds.
    #[serde(default)]
    pub update_at: Option<u64>,
    /// Last edit timestamp in Unix milliseconds.
    #[serde(default)]
    pub edit_at: Option<u64>,
    /// Deletion timestamp in Unix milliseconds (`Some(> 0)` when deleted).
    #[serde(default)]
    pub delete_at: Option<u64>,
    /// Whether the post is pinned.
    #[serde(default, deserialize_with = "null_or_default")]
    pub is_pinned: bool,
    /// Number of thread replies on a root post.
    #[serde(default, deserialize_with = "null_or_default")]
    pub reply_count: u64,
    /// Timestamp (ms) of the latest reply in this thread.
    #[serde(default)]
    pub last_reply_at: Option<u64>,
    /// Attached file IDs.
    #[serde(default, deserialize_with = "null_or_default")]
    pub file_ids: Vec<String>,
    /// Arbitrary post properties (handles PHP `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub props: BTreeMap<String, Value>,
    /// Optional structured metadata (files, embeds, reactions).
    #[serde(default)]
    pub metadata: Option<PostMetadata>,
}

impl Post {
    /// Returns `true` if this post is a `system_*` notice rather than a user message.
    #[must_use]
    pub fn is_system(&self) -> bool {
        self.kind
            .as_deref()
            .is_some_and(|kind| kind.starts_with("system_"))
    }

    /// Returns `true` if this post is a reply inside a thread.
    #[must_use]
    pub const fn is_thread_reply(&self) -> bool {
        self.root_id.is_some()
    }

    /// Parses structured Mattermost/Slack webhook attachments from `props["attachments"]`.
    #[must_use]
    pub fn message_attachments(&self) -> Vec<MessageAttachment> {
        self.props
            .get("attachments")
            .map_or_default(parse_message_attachments)
    }

    /// Returns the first non-empty attachment summary (`title`, `pretext`, `text`, or `fallback`).
    #[must_use]
    pub fn attachment_summary(&self) -> Option<String> {
        attachment_summary_from_props(&self.props)
    }
}

/// Paginated post list returned by `GET /api/v4/channels/:channelId/posts`.
#[derive(Debug, Clone, Deserialize)]
pub struct PostList {
    /// Ordered post UUIDs (typically newest-first from the server).
    #[serde(default, deserialize_with = "null_or_default")]
    pub order: Vec<Uuid>,
    /// Post map keyed by UUID (handles PHP empty array `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub posts: BTreeMap<Uuid, Post>,
    /// Cursor UUID for fetching newer posts.
    #[serde(default, deserialize_with = "optional_uuid")]
    pub next_post_id: Option<Uuid>,
    /// Cursor UUID for fetching older posts.
    #[serde(default, deserialize_with = "optional_uuid")]
    pub prev_post_id: Option<Uuid>,
    /// Whether more pages exist.
    #[serde(default, deserialize_with = "null_or_default")]
    pub has_next: bool,
    /// Whether history is truncated by the workspace's kSuite plan limit.
    #[serde(default, deserialize_with = "has_limitation")]
    pub has_limitation: bool,
}

/// Response returned by `POST /api/v4/files`.
#[derive(Debug, Clone, Deserialize)]
pub struct FileUploadResponse {
    /// Uploaded file metadata records.
    #[serde(default, deserialize_with = "null_or_default")]
    pub file_infos: Vec<FileInfo>,
    /// Client-supplied IDs echoed back by the server.
    #[serde(default, deserialize_with = "null_or_default")]
    pub client_ids: Vec<String>,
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
