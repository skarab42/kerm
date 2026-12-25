//! OS-native clipboard image capture (returns raw PNG bytes without extra crate dependencies).

use std::process::Command;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::{
    path::PathBuf,
    process::Stdio,
    sync::atomic::{AtomicU64, Ordering},
};

use jiff::Zoned;
use thiserror::Error;

use super::{AttachmentSizeError, PendingAttachment, check_attachment_size};

/// PNG file signature (`\x89PNG\r\n\x1a\n`).
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Monotonic counter for unique temporary clipboard capture files.
#[cfg(any(target_os = "windows", target_os = "macos"))]
static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Locale-agnostic failure when capturing an image from the OS clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ClipboardImageError {
    /// OS clipboard helper could not be invoked or failed to read clipboard image data.
    #[error("clipboard image access unavailable")]
    Unavailable,
    /// Captured clipboard image failed attachment size validation.
    #[error("clipboard image failed size validation: {0}")]
    Size(#[from] AttachmentSizeError),
}

/// Reads an image from the OS clipboard and returns it as a PNG [`PendingAttachment`].
///
/// Returns `Ok(None)` when the clipboard does not currently hold an image.
///
/// # Errors
///
/// Returns [`ClipboardImageError::Unavailable`] when clipboard access fails, or
/// [`ClipboardImageError::Size`] if the captured PNG fails attachment size validation.
pub fn read_clipboard_image() -> Result<Option<PendingAttachment>, ClipboardImageError> {
    let Some(bytes) = capture_png_bytes()? else {
        return Ok(None);
    };
    check_attachment_size(bytes.len() as u64)?;
    let filename = clipboard_filename();
    Ok(Some(PendingAttachment::from_bytes(filename, bytes)))
}

fn clipboard_filename() -> String {
    let now = Zoned::now();
    format!(
        "clipboard-{:04}{:02}{:02}-{:02}{:02}{:02}.png",
        now.year(),
        now.month(),
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
    )
}

#[cfg(target_os = "windows")]
fn build_clipboard_command(temp_path: &std::path::Path) -> Command {
    let script = concat!(
        "Add-Type -AssemblyName System.Windows.Forms; ",
        "$img = [System.Windows.Forms.Clipboard]::GetImage(); ",
        "if ($null -eq $img) { exit 2 }; ",
        "$img.Save($env:KERM_CLIP_OUT, [System.Drawing.Imaging.ImageFormat]::Png)"
    );
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
        .env("KERM_CLIP_OUT", temp_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    kerm_core::strip_credential_env_vars(&mut cmd);
    cmd
}

#[cfg(target_os = "windows")]
fn capture_png_bytes() -> Result<Option<Vec<u8>>, ClipboardImageError> {
    let temp_path = next_temp_png_path();
    let status = build_clipboard_command(&temp_path)
        .status()
        .map_err(|err| {
            tracing::debug!(error = %err, "failed to invoke Windows clipboard helper");
            ClipboardImageError::Unavailable
        })?;

    read_and_cleanup_temp_png(&temp_path, status.code())
}

#[cfg(target_os = "macos")]
fn build_clipboard_command(temp_path: &std::path::Path) -> Command {
    let mut cmd = Command::new("osascript");
    cmd.args([
        "-e",
        r#"set outFile to (POSIX file (system attribute "KERM_CLIP_OUT"))"#,
        "-e",
        "try",
        "-e",
        "set imgData to the clipboard as «class PNGf»",
        "-e",
        "on error",
        "-e",
        "error number 2",
        "-e",
        "end try",
        "-e",
        "set fp to open for access outFile with write permission",
        "-e",
        "set eof fp to 0",
        "-e",
        "write imgData to fp",
        "-e",
        "close access fp",
    ])
    .env("KERM_CLIP_OUT", temp_path)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    kerm_core::strip_credential_env_vars(&mut cmd);
    cmd
}

#[cfg(target_os = "macos")]
fn capture_png_bytes() -> Result<Option<Vec<u8>>, ClipboardImageError> {
    let temp_path = next_temp_png_path();
    let status = build_clipboard_command(&temp_path)
        .status()
        .map_err(|err| {
            tracing::debug!(error = %err, "failed to invoke macOS clipboard helper");
            ClipboardImageError::Unavailable
        })?;

    if !status.success() {
        remove_temp_file(&temp_path);
        return Ok(None);
    }
    read_and_cleanup_temp_png(&temp_path, Some(0))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn build_clipboard_command(use_wayland: bool) -> Command {
    let mut cmd = if use_wayland {
        let mut c = Command::new("wl-paste");
        c.args(["--no-newline", "--type", "image/png"]);
        c
    } else {
        let mut c = Command::new("xclip");
        c.args(["-selection", "clipboard", "-t", "image/png", "-o"]);
        c
    };
    kerm_core::strip_credential_env_vars(&mut cmd);
    cmd
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn capture_png_bytes() -> Result<Option<Vec<u8>>, ClipboardImageError> {
    let output = build_clipboard_command(std::env::var_os("WAYLAND_DISPLAY").is_some())
        .output()
        .map_err(|err| {
            tracing::debug!(error = %err, "failed to invoke Linux clipboard helper");
            ClipboardImageError::Unavailable
        })?;

    if !output.status.success() || !output.stdout.starts_with(PNG_MAGIC) {
        return Ok(None);
    }
    Ok(Some(output.stdout))
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn next_temp_png_path() -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("kerm-clip-{}-{seq}.png", std::process::id()))
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn remove_temp_file(path: &std::path::Path) {
    if let Err(err) = std::fs::remove_file(path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        let filename = kerm_core::log_filename(path);
        tracing::debug!(
            %filename,
            error = %err,
            "failed to remove temporary clipboard PNG"
        );
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn read_and_cleanup_temp_png(
    path: &PathBuf,
    exit_code: Option<i32>,
) -> Result<Option<Vec<u8>>, ClipboardImageError> {
    if exit_code == Some(2) {
        remove_temp_file(path);
        return Ok(None);
    }
    if exit_code != Some(0) {
        remove_temp_file(path);
        return Err(ClipboardImageError::Unavailable);
    }
    let bytes = std::fs::read(path).map_err(|err| {
        let filename = kerm_core::log_filename(path);
        tracing::debug!(
            %filename,
            error = %err,
            "failed to read temporary clipboard PNG"
        );
        ClipboardImageError::Unavailable
    });
    remove_temp_file(path);
    let bytes = bytes?;
    if !bytes.starts_with(PNG_MAGIC) {
        return Ok(None);
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::{
        AttachmentSizeError, ClipboardImageError, build_clipboard_command, clipboard_filename,
    };

    #[test]
    fn clipboard_filename_matches_expected_timestamp_pattern() {
        let name = clipboard_filename();
        assert!(name.starts_with("clipboard-"));
        assert_eq!(
            std::path::Path::new(&name)
                .extension()
                .and_then(|ext| ext.to_str()),
            Some("png")
        );
        assert_eq!(name.len(), "clipboard-YYYYMMDD-HHMMSS.png".len());
    }

    #[test]
    fn size_errors_map_to_clipboard_image_error() {
        assert_eq!(
            ClipboardImageError::from(AttachmentSizeError::Empty),
            ClipboardImageError::Size(AttachmentSizeError::Empty)
        );
        assert_eq!(
            ClipboardImageError::from(AttachmentSizeError::TooLarge),
            ClipboardImageError::Size(AttachmentSizeError::TooLarge)
        );
    }

    #[test]
    fn clipboard_command_strips_kerm_credential_env_vars() {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        let cmd = build_clipboard_command(std::path::Path::new("dummy.png"));
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let cmd = build_clipboard_command(false);

        let envs: Vec<(&OsStr, Option<&OsStr>)> = cmd.get_envs().collect();
        for key in kerm_core::CREDENTIAL_ENV_VARS {
            assert!(
                envs.iter()
                    .any(|(k, v)| *k == OsStr::new(key) && v.is_none()),
                "expected credential env var {key} to be explicitly removed"
            );
        }
    }
}
