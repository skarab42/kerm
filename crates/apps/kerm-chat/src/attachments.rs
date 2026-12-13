//! Local file attachment metadata, drag-and-drop path detection, and clipboard image capture.

mod clipboard;
pub(crate) mod decoder;
mod open_save;
mod path_complete;
mod post_media;

use std::path::{Path, PathBuf};

use rust_i18n::t;

pub(crate) use self::{
    clipboard::read_clipboard_image,
    decoder::{DecodedImageFrame, decode_image_frames},
    open_save::{open_target_in_os, save_bytes_to_downloads, save_bytes_to_temp_open},
    path_complete::{complete_attach_candidates, expand_tilde_path},
    post_media::{
        ParsedEmbed, attachment_image_url, extract_embed_thumbnail, extract_post_url,
        first_post_file, is_image_file, is_text_file, parse_embed, post_has_openable,
        post_has_previewable,
    },
};

/// Maximum uploadable file size (100 `MiB`, matching Infomaniak kChat's `MaxFileSize`).
pub(crate) const MAX_ATTACHMENT_BYTES: u64 = 100 * 1024 * 1024;

/// Validates that an attachment byte length is non-empty and within [`MAX_ATTACHMENT_BYTES`].
///
/// Returns a localized user-facing error message when `size == 0` or `size > MAX_ATTACHMENT_BYTES`.
pub(crate) fn validate_attachment_size(size: u64) -> Result<(), String> {
    if size == 0 {
        return Err(t!("attach.empty_file").into_owned());
    }
    if size > MAX_ATTACHMENT_BYTES {
        return Err(t!("attach.too_large").into_owned());
    }
    Ok(())
}

/// Backing data source for a [`PendingAttachment`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AttachmentSource {
    /// Local file on disk read asynchronously when the message is sent.
    Path(PathBuf),
    /// In-memory PNG bytes captured from the OS clipboard.
    Bytes(Vec<u8>),
}

/// File queued on the active composer waiting to be uploaded with the next post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingAttachment {
    /// Display and upload filename (e.g. `"screenshot.png"`).
    pub(crate) filename: String,
    /// Backing file path or in-memory bytes.
    pub(crate) source: AttachmentSource,
    /// Byte length displayed in the attachment chip.
    pub(crate) size: u64,
}

impl PendingAttachment {
    /// Validates a local file path and constructs a [`PendingAttachment`].
    ///
    /// Returns a localized user-facing error message if the file does not exist,
    /// is a directory, is empty, or exceeds [`MAX_ATTACHMENT_BYTES`].
    pub(crate) fn from_path(path: PathBuf) -> Result<Self, String> {
        let meta = std::fs::metadata(&path)
            .map_err(|_| t!("attach.not_found", path = path.display().to_string()).into_owned())?;
        if !meta.is_file() {
            return Err(t!("attach.not_a_file", path = path.display().to_string()).into_owned());
        }
        let size = meta.len();
        validate_attachment_size(size)?;
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(|| {
                t!("attach.not_a_file", path = path.display().to_string()).into_owned()
            })?;

        Ok(Self {
            filename,
            source: AttachmentSource::Path(path),
            size,
        })
    }

    /// Wraps in-memory PNG bytes as a [`PendingAttachment`].
    #[must_use]
    pub(crate) const fn from_bytes(filename: String, bytes: Vec<u8>) -> Self {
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
pub(crate) fn parse_dropped_file_path(raw: &str) -> Option<PathBuf> {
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
pub(crate) fn strip_matching_quotes(raw: &str) -> &str {
    raw.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(raw)
}

/// Formats a byte count into a compact localized string (e.g. `"24 KB"` / `"24 Ko"`).
#[must_use]
pub(crate) fn format_byte_size(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    if bytes >= MIB {
        let tenths = bytes.saturating_mul(10) / MIB;
        let whole = tenths / 10;
        let frac = tenths % 10;
        format!("{whole}.{frac} {}", t!("attach.unit_mb"))
    } else if bytes >= KIB {
        let kb = bytes.div_ceil(KIB);
        format!("{kb} {}", t!("attach.unit_kb"))
    } else {
        format!("{bytes} {}", t!("attach.unit_b"))
    }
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
    fn parse_dropped_file_path_handles_quotes_and_file_uri() {
        let dir = std::env::temp_dir();
        let file_path = dir.join(format!("kerm-chat-drop-test-{}.txt", std::process::id()));
        assert!(std::fs::write(&file_path, b"hello").is_ok());

        let quoted = format!("\"{}\"", file_path.display());
        assert_eq!(parse_dropped_file_path(&quoted), Some(file_path.clone()));

        let uri_slashes = file_path.display().to_string().replace('\\', "/");
        let uri = if uri_slashes.starts_with('/') {
            format!("file://{uri_slashes}")
        } else {
            format!("file:///{uri_slashes}")
        };
        assert_eq!(parse_dropped_file_path(&uri), Some(file_path.clone()));

        assert_eq!(parse_dropped_file_path("line1\nline2"), None);
        assert_eq!(parse_dropped_file_path("not_a_real_file_xyz_12345"), None);
        // Bare filenames in CWD must not be intercepted as dropped file paths.
        assert_eq!(parse_dropped_file_path("Cargo.toml"), None);

        assert!(std::fs::remove_file(&file_path).is_ok());
    }

    #[test]
    fn percent_decode_decodes_spaces() {
        assert_eq!(percent_decode_utf8("my%20photo%201.png"), "my photo 1.png");
    }

    #[test]
    fn validate_attachment_size_distinguishes_empty_from_too_large() {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let empty_msg = t!("attach.empty_file").into_owned();
        let too_large_msg = t!("attach.too_large").into_owned();
        assert_ne!(empty_msg, too_large_msg);

        assert_eq!(validate_attachment_size(0), Err(empty_msg));
        assert_eq!(validate_attachment_size(1), Ok(()));
        assert_eq!(validate_attachment_size(MAX_ATTACHMENT_BYTES), Ok(()));
        assert_eq!(
            validate_attachment_size(MAX_ATTACHMENT_BYTES + 1),
            Err(too_large_msg)
        );
    }

    #[test]
    fn from_path_rejects_empty_file_with_empty_file_message() {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let file_path = std::env::temp_dir().join(format!(
            "kerm-chat-empty-attach-test-{}.txt",
            std::process::id()
        ));
        assert!(std::fs::write(&file_path, b"").is_ok());

        let result = PendingAttachment::from_path(file_path.clone());
        assert!(std::fs::remove_file(&file_path).is_ok());

        let err = result.err();
        assert_eq!(err.as_deref(), Some(t!("attach.empty_file").as_ref()));
        assert_ne!(err.as_deref(), Some(t!("attach.too_large").as_ref()));
    }
}
