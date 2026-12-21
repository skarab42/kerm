//! Previewable image and text/code file classification helpers.

use std::{ffi::OsStr, path::Path};

use kerm_chat_api::models::post::FileInfo;

const IMAGE_MIME_TYPES: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/jpg",
    "image/gif",
    "image/webp",
];

const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];

const TEXT_MIME_TYPES: &[&str] = &[
    "application/json",
    "application/toml",
    "application/xml",
    "application/x-yaml",
    "application/yaml",
    "application/javascript",
    "application/x-sh",
    "image/svg+xml",
];

const TEXT_EXTENSIONS: &[&str] = &[
    "md", "txt", "json", "jsonc", "toml", "yaml", "yml", "log", "rs", "py", "js", "mjs", "cjs",
    "jsx", "ts", "tsx", "sh", "bash", "zsh", "c", "h", "cpp", "hpp", "cc", "go", "java", "kt",
    "rb", "php", "sql", "css", "scss", "html", "htm", "xml", "svg", "ini", "cfg", "conf", "diff",
    "patch", "nix", "csv", "env",
];

const TEXT_FILENAMES: &[&str] = &["dockerfile", "makefile", ".env"];

fn mime_base(file: &FileInfo) -> &str {
    file.mime_type
        .as_deref()
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
}

fn matches_ci(value: &str, candidates: &[&str]) -> bool {
    candidates
        .iter()
        .any(|wanted| value.eq_ignore_ascii_case(wanted))
}

/// Returns `true` if `file` is a supported raster image (PNG, JPEG, GIF, or `WebP`).
#[must_use]
pub fn is_image_file(file: &FileInfo) -> bool {
    if matches_ci(mime_base(file), IMAGE_MIME_TYPES) {
        return true;
    }
    Path::new(&file.name)
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| matches_ci(ext, IMAGE_EXTENSIONS))
}

/// Returns `true` if `file` is a UTF-8 text, code, config, SVG, or Markdown document suitable for
/// in-TUI text preview.
#[must_use]
pub fn is_text_file(file: &FileInfo) -> bool {
    let mime = mime_base(file);
    if mime.starts_with("text/") || matches_ci(mime, TEXT_MIME_TYPES) {
        return true;
    }
    let path = Path::new(&file.name);
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| matches_ci(ext, TEXT_EXTENSIONS))
        || path
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| matches_ci(name, TEXT_FILENAMES))
}
