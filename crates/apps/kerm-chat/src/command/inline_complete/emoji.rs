//! Inline `:emoji:` autocomplete provider across workspace custom and standard Unicode emojis.

use std::{cmp::Reverse, collections::HashSet};

use kerm_chat_api::models::emoji::CustomEmoji;
use kerm_tui::{
    FuzzyMatcher, FuzzyQuery, MIN_EMOJI_QUERY_LEN, SlashCompletion, sanitize_terminal_text,
};

use super::MAX_INLINE_COMPLETIONS;

struct RankedEmoji {
    exact: bool,
    prefix: bool,
    score: u32,
    code_lower: String,
    label: String,
    insert: String,
}

/// Returns up to 8 ranked `:emoji:` completions across workspace custom emojis and standard
/// Unicode emojis (exact > prefix > fuzzy). Requires at least [`MIN_EMOJI_QUERY_LEN`] chars.
#[must_use]
pub(crate) fn complete_emojis(query: &str, custom_emojis: &[CustomEmoji]) -> Vec<SlashCompletion> {
    if query.len() < MIN_EMOJI_QUERY_LEN {
        return Vec::new();
    }
    let needle_lower = query.to_ascii_lowercase();
    let fuzzy_query = FuzzyQuery::new(query);
    let mut matcher = FuzzyMatcher::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut ranked: Vec<RankedEmoji> = Vec::new();

    collect_custom_emojis(
        custom_emojis,
        (&needle_lower, &fuzzy_query),
        (&mut matcher, &mut seen, &mut ranked),
    );
    collect_unicode_emojis(
        (&needle_lower, &fuzzy_query),
        (&mut matcher, &mut seen, &mut ranked),
    );

    ranked.sort_by(|a, b| {
        (
            Reverse(a.exact),
            Reverse(a.prefix),
            Reverse(a.score),
            &a.code_lower,
        )
            .cmp(&(
                Reverse(b.exact),
                Reverse(b.prefix),
                Reverse(b.score),
                &b.code_lower,
            ))
    });

    ranked
        .into_iter()
        .take(MAX_INLINE_COMPLETIONS)
        .map(|item| SlashCompletion {
            label: item.label,
            insert: item.insert,
        })
        .collect()
}

fn collect_custom_emojis(
    custom_emojis: &[CustomEmoji],
    (needle_lower, fuzzy_query): (&str, &FuzzyQuery),
    (matcher, seen, ranked): (
        &mut FuzzyMatcher,
        &mut HashSet<String>,
        &mut Vec<RankedEmoji>,
    ),
) {
    for emoji in custom_emojis {
        let name = sanitize_terminal_text(&emoji.name);
        if name.is_empty() {
            continue;
        }
        let code_lower = name.to_ascii_lowercase();
        if !seen.insert(code_lower.clone()) {
            continue;
        }
        let Some(score) = matcher.score(&name, fuzzy_query) else {
            continue;
        };
        ranked.push(RankedEmoji {
            exact: code_lower == needle_lower,
            prefix: code_lower.starts_with(needle_lower),
            score,
            code_lower,
            label: format!(":{name}:"),
            insert: format!(":{name}: "),
        });
    }
}

fn collect_unicode_emojis(
    (needle_lower, fuzzy_query): (&str, &FuzzyQuery),
    (matcher, seen, ranked): (
        &mut FuzzyMatcher,
        &mut HashSet<String>,
        &mut Vec<RankedEmoji>,
    ),
) {
    for emoji in emojis::iter() {
        let Some(best_code) = best_matching_shortcode(emoji, needle_lower, fuzzy_query, matcher)
        else {
            continue;
        };
        let (exact, prefix, score, code) = best_code;
        let code_lower = code.to_ascii_lowercase();
        if !seen.insert(code_lower.clone()) {
            continue;
        }
        let glyph = sanitize_terminal_text(emoji.as_str());
        ranked.push(RankedEmoji {
            exact,
            prefix,
            score,
            code_lower,
            label: format!("{glyph} :{code}:"),
            insert: format!(":{code}: "),
        });
    }
}

fn best_matching_shortcode<'a>(
    emoji: &'a emojis::Emoji,
    needle_lower: &str,
    fuzzy_query: &FuzzyQuery,
    matcher: &mut FuzzyMatcher,
) -> Option<(bool, bool, u32, &'a str)> {
    let mut best: Option<(bool, bool, u32, &'a str)> = None;
    for code in emoji.shortcodes() {
        let Some(score) = matcher.score(code, fuzzy_query) else {
            continue;
        };
        let code_lower = code.to_ascii_lowercase();
        let candidate = (
            code_lower == needle_lower,
            code_lower.starts_with(needle_lower),
            score,
            code,
        );
        if best
            .is_none_or(|prev| (candidate.0, candidate.1, candidate.2) > (prev.0, prev.1, prev.2))
        {
            best = Some(candidate);
        }
    }
    best
}
