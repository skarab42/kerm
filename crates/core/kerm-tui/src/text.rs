//! Terminal Unicode-width truncation and re-exported UI-agnostic text/time utilities.

pub use kerm_app::text::{
    format_date, format_hhmm, init_local_offset, sanitize_multiline_text, sanitize_pasted_text,
    sanitize_terminal_text, with_timezone_override,
};
use ratatui::text::Span;
use unicode_segmentation::UnicodeSegmentation;

/// Truncates `text` to fit within `max_width` display cells, appending `…` when clipped.
#[must_use]
pub fn truncate_to_width(text: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    if Span::raw(text).width() <= max_width {
        return text.to_owned();
    }
    if max_width == 1 {
        return "…".to_owned();
    }
    let budget = max_width.saturating_sub(1);
    let mut out = String::new();
    let mut used = 0;
    for grapheme in text.graphemes(true) {
        let w = Span::raw(grapheme).width();
        if used + w > budget {
            break;
        }
        out.push_str(grapheme);
        used += w;
    }
    out.push('…');
    out
}

/// Formats a filesystem path compactly for TUI display: replaces the user's home directory
/// with `~`, strips terminal control sequences, and middle-truncates with `…` to fit `max_width`.
#[must_use]
pub fn shorten_path_display(raw: &str, max_width: usize) -> String {
    let home_replaced = kerm_core::config::home_dir()
        .and_then(|home| home.to_str().map(str::to_owned))
        .filter(|home| !home.is_empty())
        .and_then(|home| raw.strip_prefix(&home).map(|rest| format!("~{rest}")))
        .unwrap_or_else(|| raw.to_owned());

    let sanitized = sanitize_terminal_text(&home_replaced);
    truncate_middle(&sanitized, max_width)
}

/// Formats a URL compactly for TUI display within `max_width` display cells.
///
/// Strips terminal control sequences, drops a leading `http://` or `https://` scheme
/// (case-insensitive), and middle-truncates with `…` so both host prefix and tail stay visible.
#[must_use]
pub fn shorten_url_display(raw: &str, max_width: usize) -> String {
    let sanitized = sanitize_terminal_text(raw);
    let stripped = strip_http_scheme(&sanitized);
    truncate_middle(stripped, max_width)
}

fn strip_http_scheme(url: &str) -> &str {
    for prefix in ["https://", "http://"] {
        if let Some((head, rest)) = url.split_at_checked(prefix.len())
            && head.eq_ignore_ascii_case(prefix)
        {
            return rest;
        }
    }
    url
}

/// Truncates `text` from the middle with `…` to fit within `max_width` display cells,
/// preserving both the prefix and a longer suffix (approximately 1/3 head, 2/3 tail).
///
/// Falls back to [`truncate_to_width`] when `max_width < 5`.
#[must_use]
pub fn truncate_middle(text: &str, max_width: usize) -> String {
    if max_width < 5 {
        return truncate_to_width(text, max_width);
    }
    if Span::raw(text).width() <= max_width {
        return text.to_owned();
    }

    let graphemes: Vec<(&str, usize)> = text
        .graphemes(true)
        .map(|g| (g, Span::raw(g).width()))
        .collect();
    let budget = max_width - 1;
    let tail_budget = budget * 2 / 3;
    let head_budget = budget - tail_budget;

    let head = take_width_prefix(&graphemes, head_budget);
    let tail = take_width_suffix(&graphemes, tail_budget);
    format!("{head}…{tail}")
}

fn take_width_prefix(graphemes: &[(&str, usize)], budget: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for &(g, w) in graphemes {
        if used + w > budget {
            break;
        }
        out.push_str(g);
        used += w;
    }
    out
}

fn take_width_suffix(graphemes: &[(&str, usize)], budget: usize) -> String {
    let mut start = graphemes.len();
    let mut used = 0;
    for (idx, &(_, w)) in graphemes.iter().enumerate().rev() {
        if used + w > budget {
            break;
        }
        start = idx;
        used += w;
    }
    graphemes[start..].iter().map(|&(g, _)| g).collect()
}

#[cfg(test)]
mod tests {
    use ratatui::text::Span;

    use super::{shorten_path_display, shorten_url_display, truncate_middle, truncate_to_width};

    #[test]
    fn truncates_to_display_width_with_ellipsis() {
        assert_eq!(truncate_to_width("standup-architecture", 10), "standup-a…");
        assert_eq!(truncate_to_width("short", 10), "short");
    }

    #[test]
    fn truncates_without_splitting_grapheme_clusters() {
        let skin = truncate_to_width("ab👍🏽cd", 5);
        assert_eq!(skin, "ab👍🏽…");
        assert!(Span::raw(&skin).width() <= 5);

        let skin_tight = truncate_to_width("ab👍🏽cd", 4);
        assert_eq!(skin_tight, "ab…");
        assert!(Span::raw(&skin_tight).width() <= 4);

        let flag = truncate_to_width("🇫🇷abc", 4);
        assert_eq!(flag, "🇫🇷a…");
        assert!(Span::raw(&flag).width() <= 4);

        let flag_tight = truncate_to_width("🇫🇷abc", 2);
        assert_eq!(flag_tight, "…");
        assert!(Span::raw(&flag_tight).width() <= 2);

        let combining = truncate_to_width("α\u{0301}β\u{0301}γ", 2);
        assert_eq!(combining, "α\u{0301}…");
        assert!(Span::raw(&combining).width() <= 2);
    }

    #[test]
    fn middle_truncates_long_paths_keeping_start_and_end() {
        let long = r"~\AppData\Roaming\kerm\config\very-long-subdir\.env";
        let short = truncate_middle(long, 30);
        assert_eq!(Span::raw(&short).width(), 30);
        assert!(short.starts_with(r"~\App"));
        assert!(short.ends_with(r"\.env"));
        assert!(short.contains('…'));
    }

    #[test]
    fn shorten_path_display_handles_cjk_wide_chars() {
        let path = "/home/用户/文档/非常长的子目录名称/配置/.env";
        for max_width in [5, 6, 10, 15, 20] {
            let out = shorten_path_display(path, max_width);
            assert!(
                Span::raw(&out).width() <= max_width,
                "width {} exceeded max_width {max_width} for {out:?}",
                Span::raw(&out).width()
            );
            assert!(out.contains('…'));
        }
    }

    #[test]
    fn shorten_path_display_handles_nfd_combining_marks() {
        let path = "/re\u{0301}pertoire/cafe\u{0301}/tre\u{0300}s-long-dossier/.env";
        let out = shorten_path_display(path, 16);
        assert!(Span::raw(&out).width() <= 16);
        assert!(out.contains('…'));
        assert!(out.ends_with("/.env"));

        let uncomposed = "α\u{0301}β\u{0301}γ\u{0301}δ\u{0301}ε\u{0301}ζ\u{0301}η\u{0301}";
        let mid = truncate_middle(uncomposed, 5);
        assert!(Span::raw(&mid).width() <= 5);
        assert!(mid.contains('…'));
    }

    #[test]
    fn shorten_path_display_strips_terminal_control_chars() {
        let dirty = "\x1b[31m/tmp/evil\x1b]0;title\x07\x00\n/config/.env\x1b[0m";
        let out = shorten_path_display(dirty, 24);
        assert!(Span::raw(&out).width() <= 24);
        assert!(!out.contains('\x1b'));
        assert!(!out.contains('\x07'));
        assert!(!out.contains('\x00'));
        assert!(!out.contains('\n'));
        assert!(out.ends_with("/.env"));
    }

    #[test]
    fn shorten_path_display_enforces_small_max_widths() {
        let paths = [
            r"~\AppData\Roaming\kerm\.env",
            "/用户/文档/配置/.env",
            "/re\u{0301}pertoire/.env",
        ];
        for path in paths {
            for max_width in 0..5 {
                let out = shorten_path_display(path, max_width);
                assert!(
                    Span::raw(&out).width() <= max_width,
                    "path {path:?} max_width {max_width} produced {out:?} (width {})",
                    Span::raw(&out).width()
                );
            }
        }
        assert_eq!(shorten_path_display("/some/long/path", 0), "");
        assert_eq!(shorten_path_display("/some/long/path", 1), "…");
    }

    #[test]
    fn shorten_url_display_strips_scheme_and_keeps_same_domain_tails_distinct() {
        let urls = [
            "https://sebastien-mischler.kchat.infomaniak.com/sebastien-mischler/pl/11111111-aaaa-4bbb-8ccc-000000000001",
            "https://sebastien-mischler.kchat.infomaniak.com/sebastien-mischler/pl/22222222-aaaa-4bbb-8ccc-000000000002",
            "HTTP://sebastien-mischler.kchat.infomaniak.com/sebastien-mischler/pl/33333333-aaaa-4bbb-8ccc-000000000003",
        ];
        let rendered: Vec<String> = urls.iter().map(|u| shorten_url_display(u, 52)).collect();
        for (out, suffix) in rendered
            .iter()
            .zip(["000000000001", "000000000002", "000000000003"])
        {
            assert_eq!(Span::raw(out).width(), 52);
            assert!(!out.starts_with("https://") && !out.starts_with("HTTP://"));
            assert!(out.starts_with("sebastien-mischl"), "got {out:?}");
            assert!(out.contains('…'), "got {out:?}");
            assert!(out.ends_with(suffix), "expected tail {suffix} in {out:?}");
        }
        assert_ne!(rendered[0], rendered[1]);
        assert_ne!(rendered[1], rendered[2]);
        assert_ne!(rendered[0], rendered[2]);

        assert_eq!(
            shorten_url_display("HTTPS://Example.COM/Path/Case", 40),
            "Example.COM/Path/Case"
        );
        assert_eq!(
            shorten_url_display("ftp://files.example.com/archive.tar.gz", 40),
            "ftp://files.example.com/archive.tar.gz"
        );
    }

    #[test]
    fn shorten_url_display_handles_small_widths_wide_chars_and_ansi() {
        let dirty = "\x1b[31mhttps://example.com/用户\n/🚀/pull/166\x1b]0;evil\x07\x1b[0m";
        let out = shorten_url_display(dirty, 24);
        assert!(Span::raw(&out).width() <= 24);
        assert!(!out.contains('\x1b'));
        assert!(!out.contains('\x07'));
        assert!(!out.contains('\n'));
        assert!(!out.starts_with("https://"));
        assert!(out.ends_with("/pull/166"), "got {out:?}");

        let wide = "https://example.com/用户/文档/🚀🎉/Rust_(programming_language)";
        for max_width in 0..=12 {
            let shortened = shorten_url_display(wide, max_width);
            assert!(
                Span::raw(&shortened).width() <= max_width,
                "width {} exceeded max_width {max_width} for {shortened:?}",
                Span::raw(&shortened).width()
            );
        }
        assert_eq!(shorten_url_display(wide, 0), "");
        assert_eq!(shorten_url_display(wide, 1), "…");
    }
}
