//! File attachment metadata, upload response, and voice transcript models.

use serde::Deserialize;
use uuid::Uuid;

use crate::quirks::{
    null_or_default, optional_empty_array_or_object, optional_non_negative_f64, optional_uuid,
};

/// Timed segment inside a voice message [`FileTranscript`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TranscriptSegment {
    /// Segment start offset in seconds.
    #[serde(default, deserialize_with = "optional_non_negative_f64")]
    pub start: Option<f64>,
    /// Segment end offset in seconds.
    #[serde(default, deserialize_with = "optional_non_negative_f64")]
    pub end: Option<f64>,
    /// Transcribed text for this segment.
    #[serde(default, deserialize_with = "null_or_default")]
    pub text: String,
}

/// Automatic speech transcription payload attached to a voice [`FileInfo`].
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct FileTranscript {
    /// Full transcribed text, if available.
    #[serde(default)]
    pub text: Option<String>,
    /// Timed transcript segments (handles `null` or missing field).
    #[serde(default, deserialize_with = "null_or_default")]
    pub segments: Vec<TranscriptSegment>,
}

/// Attachment metadata inside [`super::post::PostMetadata`] and [`super::search::FileSearchResults`].
#[derive(Debug, Clone, PartialEq, Deserialize)]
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
    /// Audio/video duration in seconds, if reported by kChat.
    #[serde(default, deserialize_with = "optional_non_negative_f64")]
    pub duration: Option<f64>,
    /// Optional automatic speech transcript attached to a voice message (handles PHP `[]` and `null`).
    #[serde(default, deserialize_with = "optional_empty_array_or_object")]
    pub transcript: Option<FileTranscript>,
    /// Parent post UUID when returned by file search.
    #[serde(default, deserialize_with = "optional_uuid")]
    pub post_id: Option<Uuid>,
    /// Parent channel UUID when returned by file search.
    #[serde(default, deserialize_with = "optional_uuid")]
    pub channel_id: Option<Uuid>,
    /// Uploader user UUID when returned by file search.
    #[serde(default, deserialize_with = "optional_uuid")]
    pub user_id: Option<Uuid>,
    /// Creation timestamp in Unix milliseconds (`0` when omitted or `null`).
    #[serde(default, deserialize_with = "null_or_default")]
    pub create_at: u64,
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
