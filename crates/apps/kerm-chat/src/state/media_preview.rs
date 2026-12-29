//! In-TUI media preview modal state types (`v`).

use std::time::Duration;

use kerm_chat_core::attachments::{DecodedImageFrame, ImageDecodeError, PreviewItem};

/// Source for an asynchronous in-TUI media preview load (`v`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PreviewSource {
    /// Authenticated kChat attachment (`GET /api/v4/files/:fileId`).
    Attachment {
        file_id: String,
        filename: String,
        declared_size: Option<u64>,
        is_text: bool,
        is_markdown: bool,
    },
    /// Unauthenticated external HTTPS image (e.g. `OpenGraph` thumbnail).
    ExternalImage { url: String },
}

/// Decoded content displayed inside the centered media preview modal (`v`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MediaPreviewContent {
    Loading,
    Image {
        frames: Vec<DecodedImageFrame>,
        frame_idx: usize,
        width: u32,
        height: u32,
    },
    Text {
        raw: String,
        scroll: u16,
        scroll_x: u16,
        is_markdown: bool,
        truncated: bool,
    },
    DecodeError(ImageDecodeError),
    Error(String),
}

/// Active state of the in-TUI media preview modal (`v`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MediaPreviewState {
    pub(crate) request_id: u64,
    pub(crate) subdomain: kerm_chat_api::Subdomain,
    pub(crate) gallery: Vec<PreviewItem>,
    pub(crate) gallery_index: usize,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) content: MediaPreviewContent,
    pub(crate) open_file: Option<(String, String)>,
    pub(crate) open_url: Option<String>,
    pub(crate) text_cache: super::render_cache::MediaPreviewTextCache,
}

impl MediaPreviewState {
    /// Returns `(request_id, frame_idx, delay)` when displaying a multi-frame animation.
    #[must_use]
    pub(crate) fn animated_frame_delay(&self) -> Option<(u64, usize, Duration)> {
        let MediaPreviewContent::Image {
            frames, frame_idx, ..
        } = &self.content
        else {
            return None;
        };
        if frames.len() <= 1 {
            return None;
        }
        let delay = frames.get(*frame_idx)?.delay;
        Some((self.request_id, *frame_idx, delay))
    }
}
