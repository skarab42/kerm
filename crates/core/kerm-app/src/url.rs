//! Single-source-of-truth URL detection backed by [`linkify`].

use std::ops::Range;

use linkify::{LinkFinder, LinkKind};

/// Returns `true` if `url` is a single `http://` or `https://` URL with a non-empty body
/// and no whitespace or control characters.
#[must_use]
pub fn is_http_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    !rest.is_empty() && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Finds all `http://` and `https://` URLs in `text`, returning each match's byte range and slice.
#[must_use]
pub fn find_http_urls(text: &str) -> Vec<(Range<usize>, &str)> {
    let mut finder = LinkFinder::new();
    finder.kinds(&[LinkKind::Url]);
    finder.url_must_have_scheme(true);
    finder
        .links(text)
        .filter(|link| is_http_url(link.as_str()))
        .map(|link| (link.start()..link.end(), link.as_str()))
        .collect()
}

/// Returns the first `http://` or `https://` URL found in `text`, if any.
#[must_use]
pub fn first_http_url(text: &str) -> Option<&str> {
    let mut finder = LinkFinder::new();
    finder.kinds(&[LinkKind::Url]);
    finder.url_must_have_scheme(true);
    finder
        .links(text)
        .map(|link| link.as_str())
        .find(|url| is_http_url(url))
}

/// Finds byte ranges of all scheme-prefixed URLs and email addresses in `text`.
///
/// Used to exclude URLs (`http(s)://`, `ftp://`, etc.) and emails from inline text mutations such
/// as shortcode replacement or Markdown escaping.
#[must_use]
pub fn find_any_url_ranges(text: &str) -> Vec<Range<usize>> {
    let mut finder = LinkFinder::new();
    finder.kinds(&[LinkKind::Url, LinkKind::Email]);
    finder.url_must_have_scheme(true);
    finder
        .links(text)
        .map(|link| link.start()..link.end())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{find_any_url_ranges, find_http_urls, first_http_url, is_http_url};

    #[test]
    fn detects_bare_markdown_autolink_and_balanced_paren_urls() {
        assert_eq!(
            first_http_url("See [label](https://example.com/a) now"),
            Some("https://example.com/a")
        );
        assert_eq!(
            first_http_url(
                "Wiki: [Rust](https://en.wikipedia.org/wiki/Rust_(programming_language))"
            ),
            Some("https://en.wikipedia.org/wiki/Rust_(programming_language)")
        );
        assert_eq!(
            first_http_url("Auto <https://example.com/x?a=1&b=2>."),
            Some("https://example.com/x?a=1&b=2")
        );
        assert_eq!(
            first_http_url("Reject javascript:alert(1) and ftp://files.example.com"),
            None
        );
    }

    #[test]
    fn find_http_urls_returns_exact_byte_ranges() {
        let text = "One https://a.example/1 and two http://b.example/2!";
        let found = find_http_urls(text);
        assert_eq!(found.len(), 2);
        assert_eq!(&text[found[0].0.clone()], "https://a.example/1");
        assert_eq!(found[0].1, "https://a.example/1");
        assert_eq!(&text[found[1].0.clone()], "http://b.example/2");
        assert_eq!(found[1].1, "http://b.example/2");
    }

    #[test]
    fn any_url_ranges_includes_non_http_schemes_and_rejects_control_chars() {
        let text =
            "Mail ops@example.com, ftp://files.example.com/:fr:/x or https://example.com/:id:/y";
        let ranges = find_any_url_ranges(text);
        let slices: Vec<&str> = ranges.into_iter().map(|r| &text[r]).collect();
        assert!(slices.contains(&"ops@example.com"));
        assert!(slices.contains(&"ftp://files.example.com/:fr:/x"));
        assert!(slices.contains(&"https://example.com/:id:/y"));
        assert!(!is_http_url("https://example.com/\x07bad"));
        assert!(!is_http_url("https://"));
        assert!(!is_http_url("http://"));
        assert!(!is_http_url("https://example.com/a b"));
        assert!(is_http_url("https://example.com"));
    }
}
