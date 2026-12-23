//! Single-source-of-truth emoji shortcode resolution and terminal-safe text formatting.
//!
//! Strictly locale-agnostic and zero artificial padding: emojis keep their standard Unicode
//! representation (including ZWJ sequences and VS15/VS16 selectors) while control/ANSI escapes
//! and spoofing width hazards are stripped.

use std::cmp::Ordering;

use crate::{
    fuzzy::{FuzzyMatcher, FuzzyQuery},
    markdown_scan::{CodeBlockTracker, LineCodeKind, excluded_inline_ranges},
    text::{sanitize_display_multiline_text, sanitize_display_text},
};

/// Ranking key for fuzzy emoji search results (shortcode matches beat CLDR name-only matches).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmojiSearchRank {
    /// `true` when matched only against the CLDR name rather than a shortcode/alias.
    pub name_only: bool,
    /// `true` on an exact case-insensitive shortcode match.
    pub exact: bool,
    /// Nucleo fuzzy match score (higher is better).
    pub score: u32,
}

/// Compares two emoji search hits by rank and then lexicographically by shortcode.
#[must_use]
pub fn compare_emoji_rank(
    left: (EmojiSearchRank, &str),
    right: (EmojiSearchRank, &str),
) -> Ordering {
    left.0
        .name_only
        .cmp(&right.0.name_only)
        .then_with(|| right.0.exact.cmp(&left.0.exact))
        .then_with(|| right.0.score.cmp(&left.0.score))
        .then_with(|| left.1.cmp(right.1))
}

/// Fuzzy-matches a standard Unicode [`emojis::Emoji`] against `query` across all `GitHub`
/// shortcodes/aliases first, falling back to its CLDR name.
#[must_use]
pub fn match_standard_emoji<'a>(
    emoji: &'a emojis::Emoji,
    matcher: &mut FuzzyMatcher,
    query: &FuzzyQuery,
    needle: &str,
) -> Option<(EmojiSearchRank, &'a str)> {
    let primary = emoji.shortcode()?;
    let mut best: Option<(bool, u32, &'a str)> = None;
    for code in emoji.shortcodes() {
        if let Some(score) = matcher.score(code, query) {
            let exact = code.eq_ignore_ascii_case(needle);
            if best
                .is_none_or(|(prev_exact, prev_score, _)| (exact, score) > (prev_exact, prev_score))
            {
                best = Some((exact, score, code));
            }
        }
    }
    if let Some((exact, score, shortcode)) = best {
        return Some((
            EmojiSearchRank {
                name_only: false,
                exact,
                score,
            },
            shortcode,
        ));
    }
    matcher.score(emoji.name(), query).map(|score| {
        (
            EmojiSearchRank {
                name_only: true,
                exact: false,
                score,
            },
            primary,
        )
    })
}

/// Resolves a single emoji shortcode (without surrounding colons) to its sanitized Unicode glyph,
/// falling back to a sanitized `:shortcode:` literal for custom or unknown shortcodes.
#[must_use]
pub fn resolve_shortcode_glyph(shortcode: &str) -> String {
    emojis::get_by_shortcode(shortcode).map_or_else(
        || format!(":{}:", sanitize_display_text(shortcode)),
        |e| sanitize_display_text(e.as_str()),
    )
}

/// Replaces standard `:shortcode:` tokens with Unicode emojis via [`emojis`], skipping inline
/// code spans, URLs, and tokens embedded inside word/path identifiers (e.g. `pkg:fr:v1`).
///
/// Unknown or workspace-custom shortcodes (such as `:kchat:`) are preserved verbatim.
#[must_use]
pub fn replace_shortcodes(input: &str) -> String {
    let excluded = excluded_inline_ranges(input);
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0_usize;

    for range in excluded {
        if cursor < range.start {
            replace_shortcodes_in_slice(input, cursor, range.start, &mut output);
        }
        output.push_str(&input[range.clone()]);
        cursor = range.end;
    }
    if cursor < input.len() {
        replace_shortcodes_in_slice(input, cursor, input.len(), &mut output);
    }
    output
}

/// Formats single-line display text by resolving `:shortcode:` emojis and sanitizing
/// control/ANSI/`BiDi` sequences without inserting artificial spacing.
#[must_use]
pub fn format_inline_text(raw: &str) -> String {
    sanitize_display_text(&replace_shortcodes(raw))
}

/// Replaces `:shortcode:` emojis across multiline text while skipping fenced and indented code
/// blocks, inline code spans, and URLs.
#[must_use]
pub fn replace_shortcodes_multiline(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut tracker = CodeBlockTracker::default();

    for (idx, line) in input.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if tracker.step_line(line) == LineCodeKind::Normal {
            out.push_str(&replace_shortcodes(line));
        } else {
            out.push_str(line);
        }
    }
    out
}

/// Formats multiline display text by sanitizing control/ANSI/`BiDi` sequences and resolving
/// `:shortcode:` emojis outside code blocks, inline code spans, and URLs.
///
/// Expands `\t` to 4-column tab stops and normalizes `\r\n` to `\n`.
#[must_use]
pub fn format_multiline_text(raw: &str) -> String {
    replace_shortcodes_multiline(&sanitize_display_multiline_text(raw))
}

fn replace_shortcodes_in_slice(full: &str, start: usize, end: usize, output: &mut String) {
    let mut pos = start;
    let mut prev_was_emoji = false;
    while pos < end {
        let Some(rel_colon) = full[pos..end].find(':') else {
            output.push_str(&full[pos..end]);
            return;
        };
        let open = pos + rel_colon;
        if pos < open {
            output.push_str(&full[pos..open]);
            prev_was_emoji = false;
        }
        if let Some((glyph, next_pos)) = try_match_shortcode(full, open, end, prev_was_emoji) {
            output.push_str(glyph);
            pos = next_pos;
            prev_was_emoji = true;
        } else {
            output.push(':');
            pos = open + 1;
            prev_was_emoji = false;
        }
    }
}

fn try_match_shortcode(
    full: &str,
    open: usize,
    end: usize,
    prev_was_emoji: bool,
) -> Option<(&'static str, usize)> {
    let before = full[..open].chars().next_back();
    if !is_allowed_boundary(before) || (before == Some(':') && !prev_was_emoji) {
        return None;
    }
    let after_open = open + 1;
    let rel_close = full[after_open..end].find(':')?;
    let close = after_open + rel_close;
    let candidate = &full[after_open..close];
    if !is_valid_shortcode(candidate) || !is_allowed_boundary(full[close + 1..].chars().next()) {
        return None;
    }
    let emoji = emojis::get_by_shortcode(candidate)?;
    Some((emoji.as_str(), close + 1))
}

fn is_allowed_boundary(ch: Option<char>) -> bool {
    ch.is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '/')))
}

fn is_valid_shortcode(candidate: &str) -> bool {
    !candidate.is_empty()
        && candidate.len() <= 64
        && candidate
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+'))
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::{
        EmojiSearchRank, compare_emoji_rank, format_inline_text, format_multiline_text,
        match_standard_emoji, replace_shortcodes, resolve_shortcode_glyph,
    };
    use crate::fuzzy::{FuzzyMatcher, FuzzyQuery};

    #[test]
    fn resolves_shortcode_glyph_and_sanitizes_unknown_shortcodes() {
        assert_eq!(resolve_shortcode_glyph("rocket"), "🚀");
        assert_eq!(resolve_shortcode_glyph("+1"), "👍");
        assert_eq!(resolve_shortcode_glyph("kchat"), ":kchat:");
        assert_eq!(
            resolve_shortcode_glyph("bad\x1b]52;c;ZGF0YQ==\x07code"),
            ":badcode:"
        );
    }

    #[test]
    fn replaces_standard_shortcodes_and_preserves_custom_ones() {
        assert_eq!(replace_shortcodes("Hello :rocket:!"), "Hello 🚀!");
        assert_eq!(
            replace_shortcodes("Keep :kchat: and :+1:"),
            "Keep :kchat: and 👍"
        );
        assert_eq!(replace_shortcodes("14:23:00"), "14:23:00");
    }

    #[test]
    fn replace_shortcodes_skips_code_spans_urls_and_enforces_word_boundaries() {
        // Inline code spans (single and multi-backtick).
        assert_eq!(
            replace_shortcodes("Use `:rocket:` here"),
            "Use `:rocket:` here"
        );
        assert_eq!(
            replace_shortcodes("Double `` :rocket: `` and :fire:"),
            "Double `` :rocket: `` and 🔥"
        );
        // URLs are never mutated.
        assert_eq!(
            replace_shortcodes("See https://example.com/:fr:/:id: now"),
            "See https://example.com/:fr:/:id: now"
        );
        // Word/path/namespace boundaries prevent slug/ARN/package/Rust-path corruption.
        assert_eq!(replace_shortcodes("pkg:fr:v1"), "pkg:fr:v1");
        assert_eq!(replace_shortcodes("arn:id:foo"), "arn:id:foo");
        assert_eq!(replace_shortcodes("path/:id:/x"), "path/:id:/x");
        assert_eq!(
            replace_shortcodes("crate::new::init foo::id::bar Result::ok::x café:id:1"),
            "crate::new::init foo::id::bar Result::ok::x café:id:1"
        );
        // Valid punctuation/adjacent boundaries still resolve.
        assert_eq!(replace_shortcodes("(:+1:)"), "(👍)");
        assert_eq!(replace_shortcodes(":rocket::fire:"), "🚀🔥");
    }

    #[test]
    fn format_multiline_skips_fenced_and_indented_code_blocks() {
        let fenced = "hi :rocket:\n```\n:rocket: :fr:\n```\nbye :fire:";
        assert_eq!(
            format_multiline_text(fenced),
            "hi 🚀\n```\n:rocket: :fr:\n```\nbye 🔥"
        );
        let tilde = "~~~\n:rocket:\n~~~\n:fire:";
        assert_eq!(format_multiline_text(tilde), "~~~\n:rocket:\n~~~\n🔥");
        let indented_spaces = "intro :rocket:\n\n    :rocket:\n\tout :fire:";
        assert_eq!(
            format_multiline_text(indented_spaces),
            "intro 🚀\n\n    :rocket:\n    out :fire:"
        );
    }

    #[test]
    fn format_inline_and_multiline_preserve_single_spacing_and_zwj_vs16() {
        assert_eq!(
            format_inline_text("Coucou ! 👋 Comment"),
            "Coucou ! 👋 Comment"
        );
        assert_eq!(
            format_inline_text("deploy :rocket: \x1b[31mprod\x1b[0m"),
            "deploy 🚀 prod"
        );
        assert_eq!(format_inline_text("👨‍👩‍👧‍👦 ❤️ ⚠️ 🖼️"), "👨‍👩‍👧‍👦 ❤️ ⚠️ 🖼️");
        assert_eq!(
            format_multiline_text("line1 :rocket:\n\x1b[31mline2\x1b[0m ❤️"),
            "line1 🚀\nline2 ❤️"
        );
    }

    #[test]
    fn match_standard_emoji_matches_exact_mixed_case_and_alias_shortcodes()
    -> Result<(), &'static str> {
        let mut matcher = FuzzyMatcher::new();
        let Some(rocket) = emojis::get_by_shortcode("rocket") else {
            return Err("standard :rocket: emoji must exist");
        };

        for needle in ["rocket", "RoCkEt"] {
            let query = FuzzyQuery::new_normalized(needle);
            let hit = match_standard_emoji(rocket, &mut matcher, &query, needle);
            assert!(matches!(
                hit,
                Some((
                    EmojiSearchRank {
                        name_only: false,
                        exact: true,
                        score,
                    },
                    "rocket",
                )) if score > 0
            ));
        }

        // Alias match prefers the matching alias over the primary shortcode (`+1` -> `thumbsup`).
        let Some(thumbs) = emojis::get_by_shortcode("thumbsup") else {
            return Err("standard :thumbsup: emoji must exist");
        };
        let alias_q = FuzzyQuery::new_normalized("ThumbsUp");
        assert!(matches!(
            match_standard_emoji(thumbs, &mut matcher, &alias_q, "ThumbsUp"),
            Some((
                EmojiSearchRank {
                    name_only: false,
                    exact: true,
                    ..
                },
                "thumbsup",
            ))
        ));
        Ok(())
    }

    #[test]
    fn match_standard_emoji_falls_back_to_cldr_name_and_returns_none_on_miss()
    -> Result<(), &'static str> {
        let mut matcher = FuzzyMatcher::new();
        let Some(tada) = emojis::get_by_shortcode("tada") else {
            return Err("standard :tada: emoji must exist");
        };
        let name_q = FuzzyQuery::new_normalized("popper");
        assert!(matches!(
            match_standard_emoji(tada, &mut matcher, &name_q, "popper"),
            Some((
                EmojiSearchRank {
                    name_only: true,
                    exact: false,
                    score,
                },
                "tada",
            )) if score > 0
        ));

        let miss_q = FuzzyQuery::new_normalized("zzzzzz");
        assert_eq!(
            match_standard_emoji(tada, &mut matcher, &miss_q, "zzzzzz"),
            None
        );
        Ok(())
    }

    #[test]
    fn compare_emoji_rank_orders_by_name_only_exact_score_then_shortcode() {
        let shortcode_fuzzy = EmojiSearchRank {
            name_only: false,
            exact: false,
            score: 10,
        };
        let name_only_high = EmojiSearchRank {
            name_only: true,
            exact: false,
            score: 999,
        };
        assert_eq!(
            compare_emoji_rank((shortcode_fuzzy, "z"), (name_only_high, "a")),
            Ordering::Less
        );

        let exact_low = EmojiSearchRank {
            name_only: false,
            exact: true,
            score: 10,
        };
        let fuzzy_high = EmojiSearchRank {
            name_only: false,
            exact: false,
            score: 999,
        };
        assert_eq!(
            compare_emoji_rank((exact_low, "z"), (fuzzy_high, "a")),
            Ordering::Less
        );

        let higher_score = EmojiSearchRank {
            name_only: false,
            exact: false,
            score: 200,
        };
        let lower_score = EmojiSearchRank {
            name_only: false,
            exact: false,
            score: 100,
        };
        assert_eq!(
            compare_emoji_rank((higher_score, "z"), (lower_score, "a")),
            Ordering::Less
        );

        assert_eq!(
            compare_emoji_rank((lower_score, "alpha"), (lower_score, "beta")),
            Ordering::Less
        );
        assert_eq!(
            compare_emoji_rank((lower_score, "alpha"), (lower_score, "alpha")),
            Ordering::Equal
        );
    }
}
