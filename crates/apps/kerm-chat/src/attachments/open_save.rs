//! Safe OS launcher, Downloads file saving, and post URL/media extraction helpers.

use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use kerm_chat_api::models::post::{FileInfo, Post, PostEmbed};
use kerm_core::{KermPaths, fs_security::restrict_dir_permissions};
use rust_i18n::t;

/// File extensions refused by external OS launch (`o`) to prevent accidental code execution.
const BLOCKED_OPEN_EXTENSIONS: &[&str] = &[
    "app", "bash", "bat", "cmd", "com", "command", "cpl", "desktop", "dll", "dmg", "exe", "hta",
    "jar", "js", "jse", "lnk", "msi", "msp", "pif", "pkg", "ps1", "psd1", "psm1", "reg", "scf",
    "scr", "sh", "sys", "url", "vbe", "vbs", "wsf", "wsh", "zsh",
];

/// Returns `true` if `filename` has an executable or script extension unsafe for direct OS launch.
#[must_use]
pub(crate) fn is_blocked_executable_extension(filename: &str) -> bool {
    Path::new(filename)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            BLOCKED_OPEN_EXTENSIONS
                .iter()
                .any(|blocked| ext.eq_ignore_ascii_case(blocked))
        })
}

/// Returns the first attached [`FileInfo`] on `post`, if any.
#[must_use]
pub(crate) fn first_post_file(post: &Post) -> Option<&FileInfo> {
    post.metadata.as_ref().and_then(|meta| meta.files.first())
}

/// Extracts the first `http://` or `https://` URL from `post`'s embeds or message text.
#[must_use]
pub(crate) fn extract_post_url(post: &Post) -> Option<String> {
    if let Some(meta) = &post.metadata {
        for embed in &meta.embeds {
            if let Some(url) = embed.url.as_deref().filter(|u| is_http_url(u)) {
                return Some(url.to_owned());
            }
        }
    }
    extract_first_http_url(&post.message)
}

/// Returns `true` if `post` has at least one downloadable file attachment or openable HTTP link.
#[must_use]
pub(crate) fn post_has_openable(post: &Post) -> bool {
    first_post_file(post).is_some() || extract_post_url(post).is_some()
}

/// Parsed `OpenGraph` embed metadata extracted from a [`PostEmbed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedEmbed {
    /// Non-empty embed title (`data.title`), if present.
    pub(crate) title: Option<String>,
    /// Non-empty site name (`data.site_name`), if present.
    pub(crate) site_name: Option<String>,
    /// Validated `http(s)://` thumbnail URL (`data.images[0].url`), if present.
    pub(crate) thumbnail_url: Option<String>,
    /// Validated `http(s)://` embed page URL (`embed.url`), if present.
    pub(crate) page_url: Option<String>,
}

/// Extracts structured fields and validated HTTP(S) URLs from a [`PostEmbed`].
#[must_use]
pub(crate) fn parse_embed(embed: &PostEmbed) -> ParsedEmbed {
    let title = embed
        .data
        .get("title")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned);
    let site_name = embed
        .data
        .get("site_name")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned);
    let thumbnail_url = embed
        .data
        .get("images")
        .and_then(serde_json::Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|v| v.get("url"))
        .and_then(serde_json::Value::as_str)
        .filter(|u| is_http_url(u))
        .map(str::to_owned);
    let page_url = embed.url.clone().filter(|u| is_http_url(u));
    ParsedEmbed {
        title,
        site_name,
        thumbnail_url,
        page_url,
    }
}

/// Returns `(title, image_url, page_url)` for the first `OpenGraph` embed with a thumbnail image.
#[must_use]
pub(crate) fn extract_embed_thumbnail(post: &Post) -> Option<(String, String, Option<String>)> {
    let meta = post.metadata.as_ref()?;
    for embed in &meta.embeds {
        let parsed = parse_embed(embed);
        let Some(img_url) = parsed.thumbnail_url else {
            continue;
        };
        let title = parsed
            .title
            .unwrap_or_else(|| t!("media.embed_fallback_title").into_owned());
        return Some((title, img_url, parsed.page_url));
    }
    None
}

/// Returns `true` if `file` is a supported raster image (PNG, JPEG, or GIF).
#[must_use]
pub(crate) fn is_image_file(file: &FileInfo) -> bool {
    let mime = file.mime_type.as_deref().unwrap_or_default();
    if matches!(mime, "image/png" | "image/jpeg" | "image/jpg" | "image/gif") {
        return true;
    }
    Path::new(&file.name).extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("png")
            || ext.eq_ignore_ascii_case("jpg")
            || ext.eq_ignore_ascii_case("jpeg")
            || ext.eq_ignore_ascii_case("gif")
    })
}

/// Returns `true` if `file` is a UTF-8 text or Markdown document suitable for in-TUI text preview.
#[must_use]
pub(crate) fn is_text_file(file: &FileInfo) -> bool {
    let mime = file.mime_type.as_deref().unwrap_or_default();
    if mime.starts_with("text/") || mime == "application/json" || mime == "application/toml" {
        return true;
    }
    Path::new(&file.name).extension().is_some_and(|ext| {
        [
            "md", "txt", "json", "toml", "yaml", "yml", "log", "rs", "py", "js", "ts",
        ]
        .iter()
        .any(|wanted| ext.eq_ignore_ascii_case(wanted))
    })
}

/// Returns `true` if `post` has a previewable file (image/GIF/text) or `OpenGraph` thumbnail.
#[must_use]
pub(crate) fn post_has_previewable(post: &Post) -> bool {
    first_post_file(post).is_some_and(|f| is_image_file(f) || is_text_file(f))
        || extract_embed_thumbnail(post).is_some()
}

/// Returns `true` if `url` starts with `http://` or `https://` and has no control characters.
#[must_use]
pub(crate) fn is_http_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.chars().any(char::is_control)
}

/// Sanitizes a remote filename to a safe single-segment basename across Windows/macOS/Linux.
#[must_use]
pub(crate) fn sanitize_filename(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("attachment")
        .trim();
    let cleaned: String = base
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        })
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']);
    if trimmed.is_empty() {
        "attachment".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Writes `bytes` into the user's Downloads directory (deduplicating collisions) and returns the path.
pub(crate) fn save_bytes_to_downloads(filename: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = resolve_downloads_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|_| t!("media.save_failed", name = filename).into_owned())?;
    let safe = sanitize_filename(filename);
    let dest = unique_dest_path(&dir, &safe);
    std::fs::write(&dest, bytes)
        .map_err(|_| t!("media.save_failed", name = filename).into_owned())?;
    Ok(dest)
}

/// Writes `bytes` into a user-private cache directory (`0700`/`0600` on Unix) for OS opening.
///
/// Refuses executable and script extensions so pressing `o` cannot directly execute remote files.
pub(crate) fn save_bytes_to_temp_open(filename: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let safe = sanitize_filename(filename);
    if is_blocked_executable_extension(&safe) {
        return Err(t!("media.open_blocked", name = safe.as_str()).into_owned());
    }
    let dir = resolve_private_open_dir();
    write_temp_open_in_dir(&dir, &safe, bytes)
        .map_err(|_| t!("media.open_failed", name = filename).into_owned())
}

fn resolve_private_open_dir() -> PathBuf {
    KermPaths::resolve().data_dir().join("open-cache")
}

fn write_temp_open_in_dir(dir: &Path, safe_name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    restrict_dir_permissions(dir)?;
    let dest = unique_dest_path(dir, safe_name);
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&dest)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(bytes)?;
    file.flush()?;
    Ok(dest)
}

/// Launches a local file path or `http(s)://` URL in the OS default application without shell parsing.
pub(crate) fn open_target_in_os(target: &str) -> Result<(), String> {
    if target.trim().is_empty() || target.chars().any(char::is_control) {
        return Err(t!("media.open_failed", name = target).into_owned());
    }
    spawn_os_open(target).map_err(|_| t!("media.open_failed", name = target).into_owned())
}

#[cfg(target_os = "windows")]
fn spawn_os_open(target: &str) -> std::io::Result<()> {
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Process -FilePath $env:KERM_OPEN_TARGET",
        ])
        .env("KERM_OPEN_TARGET", target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

#[cfg(target_os = "macos")]
fn spawn_os_open(target: &str) -> std::io::Result<()> {
    Command::new("open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn spawn_os_open(target: &str) -> std::io::Result<()> {
    Command::new("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

fn resolve_downloads_dir() -> PathBuf {
    directories::UserDirs::new()
        .and_then(|u| u.download_dir().map(Path::to_path_buf))
        .or_else(|| directories::UserDirs::new().map(|u| u.home_dir().to_path_buf()))
        .unwrap_or_else(std::env::temp_dir)
}

fn unique_dest_path(dir: &Path, filename: &str) -> PathBuf {
    let first = dir.join(filename);
    if !first.exists() {
        return first;
    }
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    let ext = path.extension().and_then(|e| e.to_str());
    for n in 1..=999_u16 {
        let candidate = match ext {
            Some(e) if !e.is_empty() => dir.join(format!("{stem} ({n}).{e}")),
            _ => dir.join(format!("{stem} ({n})")),
        };
        if !candidate.exists() {
            return candidate;
        }
    }
    first
}

fn extract_first_http_url(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        let cleaned = token.trim_matches(['<', '>', '(', ')', '[', ']']);
        let url = cleaned.trim_end_matches(['.', ',', ';', ':', '!', '?']);
        if is_http_url(url) {
            return Some(url.to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_filename_strips_paths_and_reserved_chars() {
        assert_eq!(sanitize_filename("../../evil/foo:bar*.png"), "foobar.png");
        assert_eq!(sanitize_filename("..."), "attachment");
    }

    #[test]
    fn extract_first_http_url_trims_punctuation() {
        assert_eq!(
            extract_first_http_url("Check https://github.com/ratatui/ratatui, cool!"),
            Some("https://github.com/ratatui/ratatui".to_owned())
        );
        assert_eq!(extract_first_http_url("no links here"), None);
    }

    #[test]
    fn blocks_executable_and_script_extensions_on_open() {
        for bad in [
            "invoice.pdf.exe",
            "SCRIPT.PS1",
            "run.bat",
            "launch.cmd",
            "shortcut.lnk",
            "evil.desktop",
            "shell.command",
        ] {
            assert!(is_blocked_executable_extension(bad), "should block {bad}");
            assert!(save_bytes_to_temp_open(bad, b"payload").is_err());
        }
        for ok in ["report.pdf", "photo.png", "notes.md", "archive.zip"] {
            assert!(!is_blocked_executable_extension(ok), "should allow {ok}");
        }
    }

    #[test]
    fn temp_open_writes_unique_private_files() -> std::io::Result<()> {
        let dir = std::env::temp_dir().join(format!("kerm-open-test-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        let first = write_temp_open_in_dir(&dir, "report.txt", b"hello")?;
        let second = write_temp_open_in_dir(&dir, "report.txt", b"world")?;
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first)?, b"hello");
        assert_eq!(std::fs::read(&second)?, b"world");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&dir)?.permissions().mode() & 0o777, 0o700);
            assert_eq!(
                std::fs::metadata(&first)?.permissions().mode() & 0o777,
                0o600
            );
        }
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn extract_embed_thumbnail_uses_localized_fallback_title_in_french()
    -> Result<(), serde_json::Error> {
        let _guard = crate::i18n::TestLocaleGuard::set("fr");
        let post: Post = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(1),
            "channel_id": uuid::Uuid::from_u128(2),
            "user_id": uuid::Uuid::from_u128(3),
            "message": "https://example.com",
            "create_at": 1_700_000_000_000_u64,
            "metadata": {
                "embeds": [{
                    "type": "opengraph",
                    "url": "https://example.com",
                    "data": {
                        "images": [{ "url": "https://example.com/thumb.png" }]
                    }
                }]
            }
        }))?;
        let extracted = extract_embed_thumbnail(&post);
        assert_eq!(
            extracted,
            Some((
                "Aperçu".to_owned(),
                "https://example.com/thumb.png".to_owned(),
                Some("https://example.com".to_owned()),
            ))
        );
        Ok(())
    }
}
