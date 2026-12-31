//! Local file attachment metadata, drag-and-drop path detection, and clipboard image capture.

mod clipboard;
pub mod decoder;
mod inline_cache;
mod markdown_images;
mod open_save;
mod path_complete;
pub(crate) mod post_media;
mod preview;

use std::path::{Path, PathBuf};

use thiserror::Error;

pub use self::{
    clipboard::{ClipboardImageError, read_clipboard_image},
    decoder::{DecodedImageFrame, ImageDecodeError, decode_image_frames},
    inline_cache::{InlineImageCache, InlineImageEntry, MAX_INLINE_IMAGE_CACHE_ENTRIES},
    markdown_images::{MarkdownImage, extract_markdown_images, markdown_image_label},
    open_save::{
        FileSaveError, open_target_in_os, save_bytes_to_downloads, save_bytes_to_temp_open,
    },
    path_complete::{complete_attach_candidates, expand_tilde_path},
    post_media::{
        CollapsiblePostItem, OpenableItem, ParsedEmbed, PermalinkTarget, PreviewItem,
        attachment_image_url, collect_post_collapsible_items, extract_embed_thumbnail,
        extract_openable_items, extract_permalink_targets, extract_post_url, extract_preview_items,
        first_post_file, is_image_file, is_text_file, parse_embed, parse_same_workspace_permalink,
        post_files, post_has_collapsible_embed, post_has_openable, post_has_previewable,
    },
    preview::{
        MAX_TEXT_PREVIEW_BYTES, TextPreviewContent, decode_text_preview_bytes,
        extract_workspace_file_ids_in_markdown, parse_workspace_file_id_from_url,
    },
};

/// Maximum uploadable file size (100 `MiB`, matching Infomaniak kChat's `MaxFileSize`).
pub const MAX_ATTACHMENT_BYTES: u64 = 100 * 1024 * 1024;

/// Validation failure for an attachment byte length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum AttachmentSizeError {
    /// File is 0 bytes.
    #[error("attachment file is empty")]
    Empty,
    /// File exceeds [`MAX_ATTACHMENT_BYTES`].
    #[error("attachment exceeds maximum upload size")]
    TooLarge,
}

/// Locale-agnostic validation failure when attaching a local file.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AttachmentError {
    /// Local file does not exist or cannot be stat'd.
    #[error("attachment file not found: {}", .0.display())]
    NotFound(PathBuf),
    /// Path points to a directory or lacks a valid filename.
    #[error("attachment path is not a regular file: {}", .0.display())]
    NotAFile(PathBuf),
    /// File is 0 bytes.
    #[error("attachment file is empty")]
    Empty,
    /// File exceeds [`MAX_ATTACHMENT_BYTES`].
    #[error("attachment exceeds maximum upload size")]
    TooLarge,
}

impl From<AttachmentSizeError> for AttachmentError {
    fn from(err: AttachmentSizeError) -> Self {
        if err == AttachmentSizeError::Empty {
            return Self::Empty;
        }
        Self::TooLarge
    }
}

/// Validates that an attachment byte length is non-empty and within [`MAX_ATTACHMENT_BYTES`].
///
/// # Errors
///
/// Returns [`AttachmentSizeError::Empty`] if `size == 0`, or [`AttachmentSizeError::TooLarge`]
/// if `size > MAX_ATTACHMENT_BYTES`.
pub const fn check_attachment_size(size: u64) -> Result<(), AttachmentSizeError> {
    if size == 0 {
        return Err(AttachmentSizeError::Empty);
    }
    if size > MAX_ATTACHMENT_BYTES {
        return Err(AttachmentSizeError::TooLarge);
    }
    Ok(())
}

/// Backing data source for a [`PendingAttachment`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachmentSource {
    /// Local file on disk read asynchronously when the message is sent.
    Path(PathBuf),
    /// In-memory PNG bytes captured from the OS clipboard.
    Bytes(Vec<u8>),
}

/// File queued on the active composer waiting to be uploaded with the next post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingAttachment {
    /// Display and upload filename (e.g. `"screenshot.png"`).
    pub filename: String,
    /// Backing file path or in-memory bytes.
    pub source: AttachmentSource,
    /// Byte length displayed in the attachment chip.
    pub size: u64,
}

impl PendingAttachment {
    /// Validates a local file path and constructs a [`PendingAttachment`].
    ///
    /// # Errors
    ///
    /// Returns a locale-agnostic [`AttachmentError`] if the file does not exist,
    /// is a directory, is empty, or exceeds [`MAX_ATTACHMENT_BYTES`].
    pub fn from_path(path: PathBuf) -> Result<Self, AttachmentError> {
        let meta = std::fs::metadata(&path).map_err(|err| {
            let filename = kerm_core::log_filename(&path);
            if err.kind() == std::io::ErrorKind::NotFound {
                tracing::debug!(%filename, error = %err, "attachment file not found");
            } else {
                tracing::warn!(%filename, error = %err, "failed to read attachment metadata");
            }
            AttachmentError::NotFound(path.clone())
        })?;
        if !meta.is_file() {
            return Err(AttachmentError::NotAFile(path));
        }
        let size = meta.len();
        check_attachment_size(size)?;
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(|| AttachmentError::NotAFile(path.clone()))?;

        Ok(Self {
            filename,
            source: AttachmentSource::Path(path),
            size,
        })
    }

    /// Wraps in-memory PNG bytes as a [`PendingAttachment`].
    #[must_use]
    pub const fn from_bytes(filename: String, bytes: Vec<u8>) -> Self {
        let size = bytes.len() as u64;
        Self {
            filename,
            source: AttachmentSource::Bytes(bytes),
            size,
        }
    }
}

/// Attempts to interpret pasted terminal text (such as a drag-and-drop event) as an existing
/// local file path.
///
/// Strips surrounding quotes, `file://` URIs, and POSIX backslash-escaped spaces, then verifies
/// that the resulting path points to an existing regular file on disk.
#[must_use]
pub fn parse_dropped_file_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(['\n', '\r']) {
        return None;
    }

    let unquoted = strip_matching_quotes(trimmed);
    let from_uri = strip_file_uri(unquoted);
    let is_explicit_path =
        from_uri.is_some() || is_windows_path(unquoted) || unquoted.contains(['/', '\\']);
    if !is_explicit_path {
        return None;
    }
    let candidate = from_uri.unwrap_or_else(|| {
        if is_windows_path(unquoted) {
            unquoted.to_owned()
        } else {
            unescape_posix_spaces(unquoted)
        }
    });

    let path = Path::new(&candidate);
    path.is_file().then(|| path.to_path_buf())
}

/// Strips matching surrounding single or double quotes from a path argument.
#[must_use]
pub fn strip_matching_quotes(raw: &str) -> &str {
    raw.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(raw)
}

fn strip_file_uri(input: &str) -> Option<String> {
    let rest = input
        .strip_prefix("file://localhost/")
        .or_else(|| input.strip_prefix("file:///"))?;
    let decoded = percent_decode_utf8(rest);
    if is_windows_drive_prefix(&decoded) {
        Some(decoded)
    } else {
        Some(format!("/{decoded}"))
    }
}

fn is_windows_path(s: &str) -> bool {
    is_windows_drive_prefix(s) || s.starts_with(r"\\")
}

const fn is_windows_drive_prefix(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

fn unescape_posix_spaces(s: &str) -> String {
    s.replace(r"\ ", " ")
}

fn percent_decode_utf8(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_dropped_file_path_handles_quotes_and_file_uri() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let file_path = tmp.path().join("drop-test.txt");
        std::fs::write(&file_path, b"hello")?;

        let quoted = format!("\"{}\"", file_path.display());
        assert_eq!(parse_dropped_file_path(&quoted), Some(file_path.clone()));

        let uri_slashes = file_path.display().to_string().replace('\\', "/");
        let uri = if uri_slashes.starts_with('/') {
            format!("file://{uri_slashes}")
        } else {
            format!("file:///{uri_slashes}")
        };
        assert_eq!(parse_dropped_file_path(&uri), Some(file_path));

        assert_eq!(parse_dropped_file_path("line1\nline2"), None);
        assert_eq!(parse_dropped_file_path("not_a_real_file_xyz_12345"), None);
        // Bare filenames in CWD must not be intercepted as dropped file paths.
        assert_eq!(parse_dropped_file_path("Cargo.toml"), None);

        Ok(())
    }

    #[test]
    fn percent_decode_decodes_spaces() {
        assert_eq!(percent_decode_utf8("my%20photo%201.png"), "my photo 1.png");
    }

    #[test]
    fn check_attachment_size_distinguishes_empty_from_too_large() {
        assert_eq!(check_attachment_size(0), Err(AttachmentSizeError::Empty));
        assert_eq!(check_attachment_size(1), Ok(()));
        assert_eq!(check_attachment_size(MAX_ATTACHMENT_BYTES), Ok(()));
        assert_eq!(
            check_attachment_size(MAX_ATTACHMENT_BYTES + 1),
            Err(AttachmentSizeError::TooLarge)
        );
    }

    #[test]
    fn from_path_rejects_empty_file_with_empty_error() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let file_path = tmp.path().join("empty-attach.txt");
        std::fs::write(&file_path, b"")?;

        let result = PendingAttachment::from_path(file_path);
        assert_eq!(result.err(), Some(AttachmentError::Empty));
        Ok(())
    }
}
