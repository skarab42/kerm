//! Post URL, file type, `OpenGraph` embed, and webhook attachment media extraction helpers.

mod permalink;

use std::{collections::HashSet, ffi::OsStr, path::Path};

use kerm_chat_api::models::post::{FileInfo, MessageAttachment, Post, PostEmbed};

pub use self::permalink::{PermalinkTarget, extract_permalink_targets};

/// Previewable media item extracted from a [`Post`] for the in-TUI media preview gallery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewItem {
    /// Authenticated kChat image, GIF, or text/Markdown file attachment.
    Attachment(FileInfo),
    /// External HTTP(S) image from an `OpenGraph` embed or webhook attachment.
    ExternalImage {
        /// Optional human-readable title (embed title or webhook attachment summary).
        title: Option<String>,
        /// Validated `http(s)://` image URL to fetch and render.
        image_url: String,
        /// Optional validated `http(s)://` page URL to open in the browser.
        page_url: Option<String>,
    },
}

/// Openable file attachment or HTTP(S) link extracted from a [`Post`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenableItem {
    /// Attached kChat file downloadable via the authenticated files API.
    File(FileInfo),
    /// Validated `http(s)://` URL extracted from embeds, message text, or webhook attachments.
    Link {
        /// Optional display label (e.g. `OpenGraph` title or webhook attachment summary).
        label: Option<String>,
        /// Validated `http(s)://` target URL.
        url: String,
    },
}

/// Returns all attached [`FileInfo`] entries on `post`.
#[must_use]
pub fn post_files(post: &Post) -> &[FileInfo] {
    post.metadata
        .as_ref()
        .map_or(&[], |meta| meta.files.as_slice())
}

/// Returns the first attached [`FileInfo`] on `post`, if any.
#[must_use]
pub fn first_post_file(post: &Post) -> Option<&FileInfo> {
    post_files(post).first()
}

/// Extracts all previewable items (image/text attachments, `OpenGraph` thumbnails, and webhook
/// attachment images) from `post` in display order, deduplicating external images by URL.
#[must_use]
pub fn extract_preview_items(post: &Post) -> Vec<PreviewItem> {
    let mut items: Vec<PreviewItem> = post_files(post)
        .iter()
        .filter(|file| is_image_file(file) || is_text_file(file))
        .cloned()
        .map(PreviewItem::Attachment)
        .collect();
    collect_external_preview_images(post, &mut items);
    items
}

fn collect_external_preview_images(post: &Post, out: &mut Vec<PreviewItem>) {
    let mut seen = HashSet::new();
    if let Some(meta) = post.metadata.as_ref() {
        for embed in &meta.embeds {
            let parsed = parse_embed(embed);
            if let Some(image_url) = parsed.thumbnail_url
                && seen.insert(image_url.clone())
            {
                out.push(PreviewItem::ExternalImage {
                    title: parsed.title,
                    image_url,
                    page_url: parsed.page_url,
                });
            }
        }
    }
    for attachment in post.message_attachments() {
        if let Some(img_url) = attachment_image_url(&attachment)
            && seen.insert(img_url.to_owned())
        {
            let title = attachment.summary().map(str::to_owned);
            let page_url = valid_http_url(attachment.title_link.as_deref())
                .or_else(|| valid_http_url(attachment.author_link.as_deref()))
                .map(str::to_owned);
            out.push(PreviewItem::ExternalImage {
                title,
                image_url: img_url.to_owned(),
                page_url,
            });
        }
    }
}

/// Extracts all openable items (attached files followed by deduplicated HTTP(S) links from
/// `OpenGraph` embeds, message text, and webhook attachments) from `post`.
#[must_use]
pub fn extract_openable_items(post: &Post) -> Vec<OpenableItem> {
    let mut items: Vec<OpenableItem> = post_files(post)
        .iter()
        .cloned()
        .map(OpenableItem::File)
        .collect();
    let mut seen_urls = HashSet::new();
    if let Some(meta) = post.metadata.as_ref() {
        for embed in &meta.embeds {
            let parsed = parse_embed(embed);
            if let Some(url) = parsed.page_url {
                push_unique_link(&mut items, &mut seen_urls, parsed.title, url);
            }
        }
    }
    push_text_urls(&mut items, &mut seen_urls, &post.message);
    for attachment in &post.message_attachments() {
        collect_attachment_links(attachment, &mut items, &mut seen_urls);
    }
    items
}

fn push_unique_link(
    items: &mut Vec<OpenableItem>,
    seen: &mut HashSet<String>,
    label: Option<String>,
    url: String,
) {
    if seen.insert(url.clone()) {
        items.push(OpenableItem::Link { label, url });
    }
}

fn push_text_urls(items: &mut Vec<OpenableItem>, seen: &mut HashSet<String>, text: &str) {
    for (_, url) in kerm_app::find_http_urls(text) {
        push_unique_link(items, seen, None, url.to_owned());
    }
}

fn collect_attachment_links(
    attachment: &MessageAttachment,
    items: &mut Vec<OpenableItem>,
    seen: &mut HashSet<String>,
) {
    if let Some(url) = valid_http_url(attachment.title_link.as_deref()) {
        let label = attachment.summary().map(str::to_owned);
        push_unique_link(items, seen, label, url.to_owned());
    }
    if let Some(url) = valid_http_url(attachment.author_link.as_deref()) {
        push_unique_link(items, seen, None, url.to_owned());
    }
    for text_field in [
        attachment.text.as_deref(),
        attachment.pretext.as_deref(),
        attachment.fallback.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        push_text_urls(items, seen, text_field);
    }
    for field in &attachment.fields {
        if let Some(value) = field.value.as_deref() {
            push_text_urls(items, seen, value);
        }
    }
    if let Some(url) = attachment_image_url(attachment) {
        push_unique_link(items, seen, None, url.to_owned());
    }
}

/// Extracts the first `http://` or `https://` URL from `post`'s embeds, message text, or webhook
/// attachments (`title_link`, `author_link`, `text`, `pretext`, `fallback`, `fields[].value`,
/// `image_url`, `thumb_url`).
#[must_use]
pub fn extract_post_url(post: &Post) -> Option<String> {
    extract_openable_items(post)
        .into_iter()
        .find_map(|item| match item {
            OpenableItem::Link { url, .. } => Some(url),
            OpenableItem::File(_) => None,
        })
}

/// Returns `true` if `post` has at least one downloadable file attachment or openable HTTP link.
#[must_use]
pub fn post_has_openable(post: &Post) -> bool {
    !extract_openable_items(post).is_empty()
}

/// Parsed `OpenGraph` embed metadata extracted from a [`PostEmbed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedEmbed {
    /// Non-empty embed title (`data.title`), if present.
    pub title: Option<String>,
    /// Non-empty site name (`data.site_name`), if present.
    pub site_name: Option<String>,
    /// Validated `http(s)://` thumbnail URL (`data.images[0].url`), if present.
    pub thumbnail_url: Option<String>,
    /// Validated `http(s)://` embed page URL (`embed.url`), if present.
    pub page_url: Option<String>,
}

/// Extracts structured fields and validated HTTP(S) URLs from a [`PostEmbed`].
#[must_use]
pub fn parse_embed(embed: &PostEmbed) -> ParsedEmbed {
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

/// Returns `(optional_title, image_url, page_url)` for the first `OpenGraph` embed or webhook
/// attachment with a validated HTTP(S) image/thumbnail URL.
#[must_use]
pub fn extract_embed_thumbnail(post: &Post) -> Option<(Option<String>, String, Option<String>)> {
    let mut external = Vec::new();
    collect_external_preview_images(post, &mut external);
    external.into_iter().find_map(|item| match item {
        PreviewItem::ExternalImage {
            title,
            image_url,
            page_url,
        } => Some((title, image_url, page_url)),
        PreviewItem::Attachment(_) => None,
    })
}

/// Returns the first validated HTTP(S) `image_url` or `thumb_url` on `attachment`.
#[must_use]
pub fn attachment_image_url(attachment: &MessageAttachment) -> Option<&str> {
    valid_http_url(attachment.image_url.as_deref())
        .or_else(|| valid_http_url(attachment.thumb_url.as_deref()))
}

/// Returns `true` if `file` is a supported raster image (PNG, JPEG, or GIF).
#[must_use]
pub fn is_image_file(file: &FileInfo) -> bool {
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

fn matches_ci(value: &str, candidates: &[&str]) -> bool {
    candidates
        .iter()
        .any(|wanted| value.eq_ignore_ascii_case(wanted))
}

/// Returns `true` if `file` is a UTF-8 text, code, config, SVG, or Markdown document suitable for
/// in-TUI text preview.
#[must_use]
pub fn is_text_file(file: &FileInfo) -> bool {
    let mime = file
        .mime_type
        .as_deref()
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim();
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

/// Returns `true` if `post` has a previewable file (image/GIF/text), `OpenGraph` thumbnail, or
/// webhook attachment image.
#[must_use]
pub fn post_has_previewable(post: &Post) -> bool {
    !extract_preview_items(post).is_empty()
}

/// Returns `true` if `url` starts with `http://` or `https://` and has no control characters.
#[must_use]
pub(super) fn is_http_url(url: &str) -> bool {
    kerm_app::is_http_url(url)
}

fn valid_http_url(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|url| is_http_url(url))
}

#[cfg(test)]
mod tests;
