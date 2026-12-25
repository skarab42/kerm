//! Bounded text preview decoding and strict workspace file URL parsing helpers.

use std::collections::HashSet;

use kerm_chat_api::hosts::KCHAT_DOMAIN_SUFFIX;
use pulldown_cmark::{Event, Parser, Tag};

/// Maximum bytes decoded for in-TUI text/Markdown preview (64 `KiB`).
pub const MAX_TEXT_PREVIEW_BYTES: usize = 64 * 1024;

/// Decoded bounded text preview payload produced by [`decode_text_preview_bytes`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPreviewContent {
    /// Lossily UTF-8-decoded preview text (empty when [`Self::is_binary`] is `true`).
    pub text: String,
    /// Whether the source file was truncated at [`MAX_TEXT_PREVIEW_BYTES`].
    pub truncated: bool,
    /// Whether the inspected prefix contained a NUL (`0x00`) byte indicating binary content.
    pub is_binary: bool,
    /// Optional syntax-highlighting language hint passed through from the caller.
    pub lang_hint: Option<String>,
}

/// Decodes a bounded file prefix for text preview, rejecting NUL-bearing binary payloads.
///
/// When `bytes` contains a `0x00` byte, returns `is_binary: true`, an empty `text`, and
/// `truncated: false` while preserving `lang_hint`. Otherwise decodes UTF-8 lossily and marks
/// `truncated` when `bytes.len() >= MAX_TEXT_PREVIEW_BYTES` or `declared_size` exceeds
/// [`MAX_TEXT_PREVIEW_BYTES`].
#[must_use]
pub fn decode_text_preview_bytes(
    bytes: &[u8],
    declared_size: Option<u64>,
    lang_hint: Option<String>,
) -> TextPreviewContent {
    if bytes.contains(&0) {
        return TextPreviewContent {
            text: String::new(),
            truncated: false,
            is_binary: true,
            lang_hint,
        };
    }

    let truncated = bytes.len() >= MAX_TEXT_PREVIEW_BYTES
        || declared_size.is_some_and(|sz| sz > MAX_TEXT_PREVIEW_BYTES as u64);
    let text = String::from_utf8_lossy(bytes).into_owned();

    TextPreviewContent {
        text,
        truncated,
        is_binary: false,
        lang_hint,
    }
}

/// Strictly parses a workspace file ID from an authenticated kChat file URL.
///
/// Accepts only `https://<subdomain>.kchat.infomaniak.com/api/v4/files/<file_id>` with an
/// optional `/preview` or `/thumbnail` suffix (plus optional query/fragment or trailing slash).
/// Rejects `http://`, mismatched or blank subdomains, external hosts, path traversal, extra path
/// segments, and non-ASCII-alphanumeric/`-`/`_` file IDs.
#[must_use]
pub fn parse_workspace_file_id_from_url(
    url: &str,
    active_subdomain: Option<&str>,
) -> Option<String> {
    let subdomain = active_subdomain?.trim();
    if subdomain.is_empty() {
        return None;
    }
    let expected_host = format!("{subdomain}.{KCHAT_DOMAIN_SUFFIX}");
    let rest = url.trim().strip_prefix("https://")?;
    let (host, path_with_query) = rest.split_once('/')?;
    if !host.eq_ignore_ascii_case(&expected_host) {
        return None;
    }

    let path = path_with_query
        .split(['?', '#'])
        .next()
        .unwrap_or(path_with_query)
        .trim_end_matches('/');
    let mut segments = path.split('/');
    if segments.next() != Some("api")
        || segments.next() != Some("v4")
        || segments.next() != Some("files")
    {
        return None;
    }
    let file_id = segments.next()?;
    if !is_valid_file_id(file_id) {
        return None;
    }
    match segments.next() {
        None => Some(file_id.to_owned()),
        Some("preview" | "thumbnail") if segments.next().is_none() => Some(file_id.to_owned()),
        Some(_) => None,
    }
}

/// Extracts workspace file IDs referenced by Markdown image nodes (`![alt](url)`) in `markdown`,
/// deduplicated in order of first appearance.
///
/// Uses `pulldown-cmark` and inspects only [`Tag::Image`] destinations, ignoring regular links,
/// inline code spans, and fenced/indented code blocks.
#[must_use]
pub fn extract_workspace_file_ids_in_markdown(markdown: &str, subdomain: &str) -> Vec<String> {
    if subdomain.trim().is_empty() {
        return Vec::new();
    }

    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for event in Parser::new(markdown) {
        if let Event::Start(Tag::Image { dest_url, .. }) = event
            && let Some(file_id) = parse_workspace_file_id_from_url(&dest_url, Some(subdomain))
            && seen.insert(file_id.clone())
        {
            ids.push(file_id);
        }
    }
    ids
}

fn is_valid_file_id(file_id: &str) -> bool {
    !file_id.is_empty()
        && file_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_text_preview_bytes_handles_utf8_lossy_and_truncation() {
        let small = decode_text_preview_bytes(b"hello world", Some(11), Some("txt".to_owned()));
        assert_eq!(
            small,
            TextPreviewContent {
                text: "hello world".to_owned(),
                truncated: false,
                is_binary: false,
                lang_hint: Some("txt".to_owned()),
            }
        );

        let lossy = decode_text_preview_bytes(b"ok-\xff-end", None, None);
        assert!(!lossy.is_binary);
        assert!(!lossy.truncated);
        assert_eq!(lossy.text, "ok-\u{FFFD}-end");

        let by_declared = decode_text_preview_bytes(
            b"prefix",
            Some(MAX_TEXT_PREVIEW_BYTES as u64 + 1),
            Some("rs".to_owned()),
        );
        assert!(by_declared.truncated);
        assert!(!by_declared.is_binary);

        let at_limit = vec![b'a'; MAX_TEXT_PREVIEW_BYTES];
        let by_len = decode_text_preview_bytes(&at_limit, None, None);
        assert!(by_len.truncated);
        assert_eq!(by_len.text.len(), MAX_TEXT_PREVIEW_BYTES);
    }

    #[test]
    fn decode_text_preview_bytes_flags_nul_byte_as_binary() {
        let content = decode_text_preview_bytes(
            b"\x89PNG\r\n\x1a\n\x00IHDR",
            Some(MAX_TEXT_PREVIEW_BYTES as u64 + 500),
            Some("png".to_owned()),
        );
        assert_eq!(
            content,
            TextPreviewContent {
                text: String::new(),
                truncated: false,
                is_binary: true,
                lang_hint: Some("png".to_owned()),
            }
        );
    }

    #[test]
    fn parse_workspace_file_id_from_url_accepts_valid_variants() {
        assert_eq!(
            parse_workspace_file_id_from_url(
                "https://acme.kchat.infomaniak.com/api/v4/files/abc-123_XYZ",
                Some("acme"),
            ),
            Some("abc-123_XYZ".to_owned())
        );
        assert_eq!(
            parse_workspace_file_id_from_url(
                "https://ACME.kchat.infomaniak.com/api/v4/files/file01/preview?download=1#top",
                Some(" acme "),
            ),
            Some("file01".to_owned())
        );
        assert_eq!(
            parse_workspace_file_id_from_url(
                "https://acme.kchat.infomaniak.com/api/v4/files/file02/thumbnail/",
                Some("acme"),
            ),
            Some("file02".to_owned())
        );
    }

    #[test]
    fn parse_workspace_file_id_from_url_rejects_invalid_or_foreign_urls() {
        let invalid_cases = [
            (
                "http://acme.kchat.infomaniak.com/api/v4/files/abc123",
                Some("acme"),
            ),
            (
                "https://other.kchat.infomaniak.com/api/v4/files/abc123",
                Some("acme"),
            ),
            ("https://example.com/api/v4/files/abc123", Some("acme")),
            (
                "https://acme.kchat.infomaniak.com/api/v4/files/abc123",
                None,
            ),
            (
                "https://acme.kchat.infomaniak.com/api/v4/files/abc123",
                Some("   "),
            ),
            (
                "https://acme.kchat.infomaniak.com/api/v4/files/../secret",
                Some("acme"),
            ),
            (
                "https://acme.kchat.infomaniak.com/api/v4/files/abc123/extra",
                Some("acme"),
            ),
            (
                "https://acme.kchat.infomaniak.com/api/v4/files/abc123/preview/more",
                Some("acme"),
            ),
            (
                "https://acme.kchat.infomaniak.com/api/v4/files/bad.id",
                Some("acme"),
            ),
            (
                "https://acme.kchat.infomaniak.com/api/v4/files/",
                Some("acme"),
            ),
            (
                "https://acme.kchat.infomaniak.com/api/v4/posts/abc123",
                Some("acme"),
            ),
        ];

        for (url, sub) in invalid_cases {
            assert_eq!(
                parse_workspace_file_id_from_url(url, sub),
                None,
                "expected None for url={url:?}, sub={sub:?}"
            );
        }
    }

    #[test]
    fn extract_workspace_file_ids_in_markdown_extracts_unique_images_only() {
        let md = "\
Here is an image: ![one](https://acme.kchat.infomaniak.com/api/v4/files/id-1/preview)
And a link (ignored): [link](https://acme.kchat.infomaniak.com/api/v4/files/id-link)
Inline code (ignored): `![code](https://acme.kchat.infomaniak.com/api/v4/files/id-inline)`
Duplicate image: ![dup](https://acme.kchat.infomaniak.com/api/v4/files/id-1/thumbnail)
Foreign workspace (ignored): ![ext](https://other.kchat.infomaniak.com/api/v4/files/id-other)
Second image: ![two](https://acme.kchat.infomaniak.com/api/v4/files/id_2)

```markdown
![fenced](https://acme.kchat.infomaniak.com/api/v4/files/id-fenced)
```

    ![indented](https://acme.kchat.infomaniak.com/api/v4/files/id-indented)
";
        assert_eq!(
            extract_workspace_file_ids_in_markdown(md, "acme"),
            vec!["id-1".to_owned(), "id_2".to_owned()]
        );
        assert_eq!(
            extract_workspace_file_ids_in_markdown(md, "  "),
            Vec::<String>::new()
        );
    }
}
