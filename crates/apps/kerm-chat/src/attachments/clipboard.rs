//! OS-native clipboard image capture (returns raw PNG bytes without extra crate dependencies).

use std::process::Command;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::{
    path::PathBuf,
    process::Stdio,
    sync::atomic::{AtomicU64, Ordering},
};

use rust_i18n::t;
use time::OffsetDateTime;

use super::{MAX_ATTACHMENT_BYTES, PendingAttachment};

/// PNG file signature (`\x89PNG\r\n\x1a\n`).
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Monotonic counter for unique temporary clipboard capture files.
#[cfg(any(target_os = "windows", target_os = "macos"))]
static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Reads an image from the OS clipboard and returns it as a PNG [`PendingAttachment`].
///
/// Returns `Ok(None)` when the clipboard does not currently hold an image, or `Err(message)`
/// with a localized diagnostic string when clipboard access fails.
pub(crate) fn read_clipboard_image() -> Result<Option<PendingAttachment>, String> {
    let Some(bytes) = capture_png_bytes()? else {
        return Ok(None);
    };
    if bytes.len() as u64 > MAX_ATTACHMENT_BYTES {
        return Err(t!("attach.too_large").into_owned());
    }
    let filename = clipboard_filename();
    Ok(Some(PendingAttachment::from_bytes(filename, bytes)))
}

fn clipboard_filename() -> String {
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    format!(
        "clipboard-{:04}{:02}{:02}-{:02}{:02}{:02}.png",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
    )
}

#[cfg(target_os = "windows")]
fn capture_png_bytes() -> Result<Option<Vec<u8>>, String> {
    let temp_path = next_temp_png_path();
    let script = concat!(
        "Add-Type -AssemblyName System.Windows.Forms; ",
        "$img = [System.Windows.Forms.Clipboard]::GetImage(); ",
        "if ($null -eq $img) { exit 2 }; ",
        "$img.Save($env:KERM_CLIP_OUT, [System.Drawing.Imaging.ImageFormat]::Png)"
    );

    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
        .env("KERM_CLIP_OUT", &temp_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| t!("attach.clipboard_unavailable").into_owned())?;

    read_and_cleanup_temp_png(&temp_path, status.code())
}

#[cfg(target_os = "macos")]
fn capture_png_bytes() -> Result<Option<Vec<u8>>, String> {
    let temp_path = next_temp_png_path();
    let status = Command::new("osascript")
        .args([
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
        .env("KERM_CLIP_OUT", &temp_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| t!("attach.clipboard_unavailable").into_owned())?;

    if !status.success() {
        remove_temp_file(&temp_path);
        return Ok(None);
    }
    read_and_cleanup_temp_png(&temp_path, Some(0))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn capture_png_bytes() -> Result<Option<Vec<u8>>, String> {
    let output = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        Command::new("wl-paste")
            .args(["--no-newline", "--type", "image/png"])
            .output()
    } else {
        Command::new("xclip")
            .args(["-selection", "clipboard", "-t", "image/png", "-o"])
            .output()
    }
    .map_err(|_| t!("attach.clipboard_unavailable").into_owned())?;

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
        tracing::debug!(
            path = %path.display(),
            error = %err,
            "failed to remove temporary clipboard PNG"
        );
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn read_and_cleanup_temp_png(
    path: &PathBuf,
    exit_code: Option<i32>,
) -> Result<Option<Vec<u8>>, String> {
    if exit_code == Some(2) {
        remove_temp_file(path);
        return Ok(None);
    }
    if exit_code != Some(0) {
        remove_temp_file(path);
        return Err(t!("attach.clipboard_unavailable").into_owned());
    }
    let bytes = std::fs::read(path).map_err(|err| {
        tracing::debug!(
            path = %path.display(),
            error = %err,
            "failed to read temporary clipboard PNG"
        );
        t!("attach.clipboard_unavailable").into_owned()
    });
    remove_temp_file(path);
    let bytes = bytes?;
    if !bytes.starts_with(PNG_MAGIC) {
        return Ok(None);
    }
    Ok(Some(bytes))
}
