//! Post metadata, embed, external image, and reaction models.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::{FileInfo, PostAcknowledgement, PostPriority, priority};
use crate::quirks::{
    empty_array_or_map, null_or_default, optional_non_empty_string, optional_non_negative_u32,
};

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

/// Emoji reaction attached to a [`Post`](super::Post).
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

/// External image metadata returned in [`PostMetadata::images`] keyed by image URL.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct PostImage {
    /// Image format string (e.g. `"png"`, `"jpeg"`, `"gif"`, `"webp"`).
    #[serde(default, deserialize_with = "optional_non_empty_string")]
    pub format: Option<String>,
    /// Image width in pixels.
    #[serde(default, deserialize_with = "optional_non_negative_u32")]
    pub width: Option<u32>,
    /// Image height in pixels.
    #[serde(default, deserialize_with = "optional_non_negative_u32")]
    pub height: Option<u32>,
    /// Animation frame count (`> 1` for animated GIF/WebP).
    #[serde(
        default,
        alias = "frameCount",
        deserialize_with = "optional_non_negative_u32"
    )]
    pub frame_count: Option<u32>,
}

/// Rich metadata attached to a [`Post`](super::Post).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PostMetadata {
    /// External link/image embeds.
    #[serde(default, deserialize_with = "null_or_default")]
    pub embeds: Vec<PostEmbed>,
    /// Attached files.
    #[serde(default, deserialize_with = "null_or_default")]
    pub files: Vec<FileInfo>,
    /// External image dimensions and format metadata keyed by image URL (handles PHP `[]`).
    #[serde(default, deserialize_with = "empty_array_or_map")]
    pub images: BTreeMap<String, PostImage>,
    /// Reactions on this post.
    #[serde(default, deserialize_with = "null_or_default")]
    pub reactions: Vec<Reaction>,
    /// Optional message priority and acknowledgement/persistent-notification flags.
    #[serde(
        default,
        deserialize_with = "priority::deserialize_optional_post_priority"
    )]
    pub priority: Option<PostPriority>,
    /// User acknowledgements recorded on this post.
    #[serde(default, deserialize_with = "null_or_default")]
    pub acknowledgements: Vec<PostAcknowledgement>,
}
