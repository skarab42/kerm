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

pub(crate) const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];

pub(crate) const TEXT_MIME_TYPES: &[&str] = &[
    "application/json",
    "application/toml",
    "application/xml",
    "application/x-yaml",
    "application/yaml",
    "application/javascript",
    "application/x-sh",
    "image/svg+xml",
];

pub(crate) const DOC_TEXT_EXTENSIONS: &[&str] = &["md", "txt"];

pub(crate) const SPREADSHEET_TEXT_EXTENSIONS: &[&str] = &["csv"];

pub(crate) const CODE_EXTENSIONS: &[&str] = &[
    "json", "jsonc", "toml", "yaml", "yml", "log", "rs", "py", "js", "mjs", "cjs", "jsx", "ts",
    "tsx", "sh", "bash", "zsh", "c", "h", "cpp", "hpp", "cc", "go", "java", "kt", "rb", "php",
    "sql", "css", "scss", "html", "htm", "xml", "svg", "ini", "cfg", "conf", "diff", "patch",
    "nix", "env",
];

pub(crate) const TEXT_FILENAMES: &[&str] = &["dockerfile", "makefile", ".env"];

pub(crate) fn mime_base(file: &FileInfo) -> &str {
    file.mime_type
        .as_deref()
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
}

pub(crate) fn matches_ci(value: &str, candidates: &[&str]) -> bool {
    candidates
        .iter()
        .any(|wanted| value.eq_ignore_ascii_case(wanted))
}

pub(crate) fn starts_with_ci(value: &str, prefix: &str) -> bool {
    value
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

pub(crate) fn file_extension(file: &FileInfo) -> Option<&str> {
    if let Some(ext) = file
        .extension
        .as_deref()
        .map(|raw| raw.trim().trim_start_matches('.'))
        .filter(|ext| !ext.is_empty())
    {
        return Some(ext);
    }
    Path::new(&file.name).extension().and_then(OsStr::to_str)
}

/// Returns `true` if `file` is a supported raster image (PNG, JPEG, GIF, or `WebP`).
#[must_use]
pub fn is_image_file(file: &FileInfo) -> bool {
    if matches_ci(mime_base(file), IMAGE_MIME_TYPES) {
        return true;
    }
    file_extension(file).is_some_and(|ext| matches_ci(ext, IMAGE_EXTENSIONS))
}

/// Returns `true` if `file` is a UTF-8 text, code, config, SVG, or Markdown document suitable for
/// in-TUI text preview.
#[must_use]
pub fn is_text_file(file: &FileInfo) -> bool {
    let mime = mime_base(file);
    if starts_with_ci(mime, "text/") || matches_ci(mime, TEXT_MIME_TYPES) {
        return true;
    }
    let ext_matches = file_extension(file).is_some_and(|ext| {
        matches_ci(ext, DOC_TEXT_EXTENSIONS)
            || matches_ci(ext, SPREADSHEET_TEXT_EXTENSIONS)
            || matches_ci(ext, CODE_EXTENSIONS)
    });
    ext_matches
        || Path::new(&file.name)
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| matches_ci(name, TEXT_FILENAMES))
}
