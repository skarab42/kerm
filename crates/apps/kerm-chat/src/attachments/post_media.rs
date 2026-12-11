//! Post URL, file type, `OpenGraph` embed, and webhook attachment media extraction helpers.

use std::path::Path;

use kerm_chat_api::models::post::{FileInfo, MessageAttachment, Post, PostEmbed};
use rust_i18n::t;

/// Returns the first attached [`FileInfo`] on `post`, if any.
#[must_use]
pub(crate) fn first_post_file(post: &Post) -> Option<&FileInfo> {
    post.metadata.as_ref().and_then(|meta| meta.files.first())
}

/// Extracts the first `http://` or `https://` URL from `post`'s embeds, message text, or webhook
/// attachments (`title_link`, `author_link`, `text`, `pretext`, `fallback`, `fields[].value`,
/// `image_url`, `thumb_url`).
#[must_use]
pub(crate) fn extract_post_url(post: &Post) -> Option<String> {
    if let Some(meta) = &post.metadata {
        for embed in &meta.embeds {
            if let Some(url) = embed.url.as_deref().filter(|u| is_http_url(u)) {
                return Some(url.to_owned());
            }
        }
    }
    if let Some(url) = extract_first_http_url(&post.message) {
        return Some(url);
    }
    post.message_attachments()
        .iter()
        .find_map(extract_attachment_url)
}

fn extract_attachment_url(attachment: &MessageAttachment) -> Option<String> {
    for direct in [
        attachment.title_link.as_deref(),
        attachment.author_link.as_deref(),
    ] {
        if let Some(url) = valid_http_url(direct) {
            return Some(url.to_owned());
        }
    }
    for text_field in [
        attachment.text.as_deref(),
        attachment.pretext.as_deref(),
        attachment.fallback.as_deref(),
    ] {
        if let Some(url) = text_field.and_then(extract_first_http_url) {
            return Some(url);
        }
    }
    for field in &attachment.fields {
        if let Some(url) = field.value.as_deref().and_then(extract_first_http_url) {
            return Some(url);
        }
    }
    attachment_image_url(attachment).map(str::to_owned)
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

/// Returns `(title, image_url, page_url)` for the first `OpenGraph` embed or webhook attachment
/// with a validated HTTP(S) image/thumbnail URL.
#[must_use]
pub(crate) fn extract_embed_thumbnail(post: &Post) -> Option<(String, String, Option<String>)> {
    if let Some(meta) = post.metadata.as_ref() {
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
    }
    for attachment in post.message_attachments() {
        let Some(img_url) = attachment_image_url(&attachment) else {
            continue;
        };
        let title = attachment.summary().map_or_else(
            || t!("media.embed_fallback_title").into_owned(),
            str::to_owned,
        );
        let page_url = valid_http_url(attachment.title_link.as_deref())
            .or_else(|| valid_http_url(attachment.author_link.as_deref()))
            .map(str::to_owned);
        return Some((title, img_url.to_owned(), page_url));
    }
    None
}

/// Returns the first validated HTTP(S) `image_url` or `thumb_url` on `attachment`.
#[must_use]
pub(crate) fn attachment_image_url(attachment: &MessageAttachment) -> Option<&str> {
    valid_http_url(attachment.image_url.as_deref())
        .or_else(|| valid_http_url(attachment.thumb_url.as_deref()))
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

/// Returns `true` if `post` has a previewable file (image/GIF/text), `OpenGraph` thumbnail, or
/// webhook attachment image.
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

fn valid_http_url(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|url| is_http_url(url))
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
    use kerm_chat_api::models::post::Post;
    use uuid::Uuid;

    use super::{
        extract_embed_thumbnail, extract_first_http_url, extract_post_url, post_has_openable,
        post_has_previewable,
    };

    fn webhook_post(id: u128, attachments: &serde_json::Value) -> Result<Post, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id),
            "channel_id": Uuid::from_u128(20),
            "user_id": Uuid::from_u128(30),
            "message": "",
            "create_at": 1_700_000_000_000_u64,
            "props": { "attachments": attachments }
        }))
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
    fn extract_embed_thumbnail_uses_localized_fallback_title_in_french()
    -> Result<(), serde_json::Error> {
        let _guard = crate::i18n::TestLocaleGuard::set("fr");
        let post: Post = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(1),
            "channel_id": Uuid::from_u128(2),
            "user_id": Uuid::from_u128(3),
            "message": "https://example.com",
            "create_at": 1_700_000_000_000_u64,
            "metadata": {
                "embeds": [{
                    "type": "opengraph",
                    "url": "https://example.com",
                    "data": { "images": [{ "url": "https://example.com/thumb.png" }] }
                }]
            }
        }))?;
        assert_eq!(
            extract_embed_thumbnail(&post),
            Some((
                "Aperçu".to_owned(),
                "https://example.com/thumb.png".to_owned(),
                Some("https://example.com".to_owned()),
            ))
        );
        Ok(())
    }

    #[test]
    fn extract_post_url_falls_back_to_webhook_links_fields_and_images()
    -> Result<(), serde_json::Error> {
        let with_title_link = webhook_post(
            10,
            &serde_json::json!([{
                "title": "Alert",
                "title_link": "https://grafana.example.com/alert/1",
                "author_link": "https://alerts.example.com"
            }]),
        )?;
        assert_eq!(
            extract_post_url(&with_title_link).as_deref(),
            Some("https://grafana.example.com/alert/1")
        );
        assert!(post_has_openable(&with_title_link));

        let with_field_url = webhook_post(
            11,
            &serde_json::json!([{
                "title_link": "javascript:alert(1)",
                "fields": [{ "title": "Runbook", "value": "See https://docs.example.com/runbook." }]
            }]),
        )?;
        assert_eq!(
            extract_post_url(&with_field_url).as_deref(),
            Some("https://docs.example.com/runbook")
        );

        let image_only = webhook_post(
            12,
            &serde_json::json!([{ "image_url": "https://grafana.example.com/panel.png" }]),
        )?;
        assert_eq!(
            extract_post_url(&image_only).as_deref(),
            Some("https://grafana.example.com/panel.png")
        );
        Ok(())
    }

    #[test]
    fn webhook_attachment_image_supports_preview_and_rejects_non_http()
    -> Result<(), serde_json::Error> {
        let grafana = webhook_post(
            13,
            &serde_json::json!([{
                "title": "CPU Panel",
                "title_link": "https://grafana.example.com/d/cpu",
                "image_url": "https://grafana.example.com/render/cpu.png"
            }]),
        )?;
        assert!(post_has_previewable(&grafana));
        assert_eq!(
            extract_embed_thumbnail(&grafana),
            Some((
                "CPU Panel".to_owned(),
                "https://grafana.example.com/render/cpu.png".to_owned(),
                Some("https://grafana.example.com/d/cpu".to_owned()),
            ))
        );

        let evil = webhook_post(
            14,
            &serde_json::json!([{
                "image_url": "javascript:alert(1)",
                "thumb_url": "file:///etc/passwd"
            }]),
        )?;
        assert!(!post_has_previewable(&evil));
        assert_eq!(extract_embed_thumbnail(&evil), None);
        assert_eq!(extract_post_url(&evil), None);
        Ok(())
    }
}
