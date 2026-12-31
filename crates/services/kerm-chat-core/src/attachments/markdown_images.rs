//! Markdown inline image and `image` embed extraction enriched with `post.metadata.images`.

use std::collections::HashSet;

use kerm_chat_api::models::post::Post;
use pulldown_cmark::{Event, Parser, Tag, TagEnd};

use super::post_media::{is_http_url, post_files};

/// External or Markdown-embedded image extracted from a [`Post`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownImage {
    /// Optional non-empty alt text from `![alt](url)`.
    pub alt: Option<String>,
    /// Validated `http(s)://` image URL.
    pub url: String,
    /// Optional image width in pixels (from `post.metadata.images`).
    pub width: Option<u32>,
    /// Optional image height in pixels (from `post.metadata.images`).
    pub height: Option<u32>,
    /// Optional image format string (from `post.metadata.images`, e.g. `"png"`, `"gif"`).
    pub format: Option<String>,
}

/// Builds a sanitized single-line display label for a [`MarkdownImage`].
///
/// Prefers non-empty `alt` text, falling back to the URL filename segment or host, and appends
/// `(WxH)` when dimensions are known (preferring `decoded_dims` over metadata hints).
#[must_use]
pub fn markdown_image_label(img: &MarkdownImage, decoded_dims: Option<(u32, u32)>) -> String {
    let base = img
        .alt
        .as_deref()
        .map(kerm_app::sanitize_display_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback_image_url_label(&img.url));
    let dims = decoded_dims
        .or_else(|| img.width.zip(img.height))
        .filter(|&(w, h)| w > 0 && h > 0);
    match dims {
        Some((w, h)) => format!("{base} ({w}x{h})"),
        None => base,
    }
}

fn fallback_image_url_label(url: &str) -> String {
    let clean = kerm_app::sanitize_display_text(url);
    let rest = clean
        .split_once("://")
        .map_or(clean.as_str(), |(_, after)| after);
    let without_query = rest.split(['?', '#']).next().unwrap_or(rest);
    if let Some((host, path)) = without_query.split_once('/') {
        if let Some(filename) = path
            .rsplit('/')
            .find(|seg| !seg.trim().is_empty())
            .map(str::trim)
        {
            return filename.to_owned();
        }
        if !host.is_empty() {
            return host.to_owned();
        }
    }
    without_query.to_owned()
}

/// Extracts validated `http(s)://` inline Markdown images and `type == "image"` embeds from `post`.
///
/// Results are deduplicated by URL in order of appearance and enriched with dimensions and format
/// from `post.metadata.images`. Ignores code blocks and inline code spans, rejects non-HTTP(S)
/// URLs, and skips workspace `/api/v4/files/<id>` URLs already present in `post.metadata.files`.
#[must_use]
pub fn extract_markdown_images(post: &Post) -> Vec<MarkdownImage> {
    let mut collector = MarkdownImageCollector {
        post,
        attached_ids: post_files(post).iter().map(|f| f.id.as_str()).collect(),
        seen: HashSet::new(),
        out: Vec::new(),
    };
    collector.collect_markdown_nodes();
    collector.collect_image_embeds();
    collector.out
}

struct MarkdownImageCollector<'a> {
    post: &'a Post,
    attached_ids: HashSet<&'a str>,
    seen: HashSet<String>,
    out: Vec<MarkdownImage>,
}

impl MarkdownImageCollector<'_> {
    fn collect_markdown_nodes(&mut self) {
        let mut active: Option<(String, String)> = None;
        let mut depth: usize = 0;

        for event in Parser::new(&self.post.message) {
            match event {
                Event::Start(Tag::Image { dest_url, .. }) => {
                    depth += 1;
                    if depth == 1 {
                        active = Some((dest_url.into_string(), String::new()));
                    }
                }
                Event::End(TagEnd::Image) => {
                    if depth == 1
                        && let Some((dest_url, alt_buf)) = active.take()
                    {
                        let alt = normalize_alt(&alt_buf);
                        self.push_candidate(&dest_url, alt);
                    }
                    depth = depth.saturating_sub(1);
                }
                Event::Text(text) | Event::Code(text) if depth > 0 => {
                    if let Some((_, alt_buf)) = active.as_mut() {
                        alt_buf.push_str(&text);
                    }
                }
                Event::SoftBreak | Event::HardBreak if depth > 0 => {
                    if let Some((_, alt_buf)) = active.as_mut() {
                        alt_buf.push(' ');
                    }
                }
                _ => {}
            }
        }
    }

    fn collect_image_embeds(&mut self) {
        let Some(meta) = self.post.metadata.as_ref() else {
            return;
        };
        for embed in &meta.embeds {
            if embed.kind == "image"
                && let Some(url) = embed.url.as_deref()
            {
                self.push_candidate(url, None);
            }
        }
    }

    fn push_candidate(&mut self, raw_url: &str, alt: Option<String>) {
        let trimmed = raw_url.trim();
        if !is_http_url(trimmed) || is_attached_file_url(trimmed, &self.attached_ids) {
            return;
        }
        if !self.seen.insert(trimmed.to_owned()) {
            return;
        }
        let meta = self
            .post
            .metadata
            .as_ref()
            .and_then(|m| m.images.get(trimmed));
        self.out.push(MarkdownImage {
            alt,
            url: trimmed.to_owned(),
            width: meta.and_then(|img| img.width),
            height: meta.and_then(|img| img.height),
            format: meta.and_then(|img| img.format.clone()),
        });
    }
}

fn normalize_alt(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn is_attached_file_url(url: &str, attached_ids: &HashSet<&str>) -> bool {
    if attached_ids.is_empty() {
        return false;
    }
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let Some((_, path_with_query)) = rest.split_once('/') else {
        return false;
    };
    let path = path_with_query
        .split(['?', '#'])
        .next()
        .unwrap_or(path_with_query)
        .trim_end_matches('/');
    let mut segs = path.split('/');
    if segs.next() != Some("api") || segs.next() != Some("v4") || segs.next() != Some("files") {
        return false;
    }
    let Some(file_id) = segs.next() else {
        return false;
    };
    let valid_tail =
        matches!(segs.next(), None | Some("preview" | "thumbnail")) && segs.next().is_none();
    valid_tail && attached_ids.contains(file_id)
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::post::Post;
    use serde_json::json;
    use uuid::Uuid;

    use super::{MarkdownImage, extract_markdown_images};

    fn make_post(message: &str, metadata: &serde_json::Value) -> Result<Post, serde_json::Error> {
        serde_json::from_value(json!({
            "id": Uuid::from_u128(1),
            "channel_id": Uuid::from_u128(2),
            "user_id": Uuid::from_u128(3),
            "message": message,
            "create_at": 1_700_000_000_000_u64,
            "metadata": metadata,
        }))
    }

    #[test]
    fn extracts_markdown_images_ignores_code_and_enriches_from_metadata()
    -> Result<(), serde_json::Error> {
        let md = "\
Look at ![Diagram `v2`](https://cdn.example.com/diag.png)
Inline code ignored: `![inline](https://cdn.example.com/inline.png)`
Duplicate ignored: ![dup](https://cdn.example.com/diag.png)
Invalid scheme ignored: ![bad](javascript:alert(1))
Plain link ignored: [link](https://cdn.example.com/link.png)
Empty alt: ![](http://legacy.example.com/photo.jpg)

```markdown
![fenced](https://cdn.example.com/fenced.png)
```
";
        let post = make_post(
            md,
            &json!({
                "images": {
                    "https://cdn.example.com/diag.png": {
                        "format": "png",
                        "width": 800,
                        "height": 600
                    }
                },
                "embeds": [
                    { "type": "image", "url": "https://cdn.example.com/embed-only.gif" },
                    { "type": "image", "url": "https://cdn.example.com/diag.png" },
                    { "type": "opengraph", "url": "https://example.com/page" }
                ]
            }),
        )?;

        let images = extract_markdown_images(&post);
        assert_eq!(images.len(), 3);
        assert_eq!(
            images[0],
            MarkdownImage {
                alt: Some("Diagram v2".to_owned()),
                url: "https://cdn.example.com/diag.png".to_owned(),
                width: Some(800),
                height: Some(600),
                format: Some("png".to_owned()),
            }
        );
        assert_eq!(images[1].alt, None);
        assert_eq!(images[1].url, "http://legacy.example.com/photo.jpg");
        assert_eq!(images[2].alt, None);
        assert_eq!(images[2].url, "https://cdn.example.com/embed-only.gif");
        Ok(())
    }

    #[test]
    fn skips_workspace_file_urls_already_present_as_file_attachments()
    -> Result<(), serde_json::Error> {
        let post = make_post(
            "![att](https://acme.kchat.infomaniak.com/api/v4/files/file-1/preview) \
             ![att-upper](HTTPS://ACME.KCHAT.INFOMANIAK.COM/api/v4/files/file-1/thumbnail) \
             ![unattached](https://acme.kchat.infomaniak.com/api/v4/files/file-other) \
             ![ext](https://cdn.example.com/pic.webp)",
            &json!({
                "files": [{ "id": "file-1", "name": "a.png", "mime_type": "image/png" }]
            }),
        )?;

        let images = extract_markdown_images(&post);
        let urls: Vec<&str> = images.iter().map(|img| img.url.as_str()).collect();
        assert_eq!(
            urls,
            vec![
                "https://acme.kchat.infomaniak.com/api/v4/files/file-other",
                "https://cdn.example.com/pic.webp",
            ]
        );
        Ok(())
    }

    #[test]
    fn markdown_image_label_prefers_alt_then_filename_then_host_with_dims() {
        let with_alt = MarkdownImage {
            alt: Some("Diagram \x1b[31m1\x1b[0m".to_owned()),
            url: "https://cdn.example.com/a/b.png?token=1".to_owned(),
            width: Some(800),
            height: Some(600),
            format: Some("png".to_owned()),
        };
        assert_eq!(
            super::markdown_image_label(&with_alt, None),
            "Diagram 1 (800x600)"
        );
        assert_eq!(
            super::markdown_image_label(&with_alt, Some((320, 240))),
            "Diagram 1 (320x240)"
        );

        let filename_fallback = MarkdownImage {
            alt: None,
            url: "https://cdn.example.com/assets/photo.webp?w=100#top".to_owned(),
            width: None,
            height: None,
            format: None,
        };
        assert_eq!(
            super::markdown_image_label(&filename_fallback, None),
            "photo.webp"
        );

        let host_fallback = MarkdownImage {
            alt: Some("   ".to_owned()),
            url: "https://images.example.com/".to_owned(),
            width: None,
            height: None,
            format: None,
        };
        assert_eq!(
            super::markdown_image_label(&host_fallback, None),
            "images.example.com"
        );
    }
}
