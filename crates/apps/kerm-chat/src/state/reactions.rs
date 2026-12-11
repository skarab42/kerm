//! Emoji reaction candidate lookup and ranking for the reaction picker modal.

use kerm_chat_api::models::emoji::CustomEmoji;
use kerm_tui::{FuzzyMatcher, FuzzyQuery};

use crate::format::{resolve_shortcode_glyph, sanitize_terminal_text};

/// Default quick-access reaction shortcodes shown when the filter input is empty.
const QUICK_REACTIONS: &[&str] = &[
    "+1",
    "heart",
    "joy",
    "tada",
    "eyes",
    "rocket",
    "fire",
    "100",
    "pray",
    "white_check_mark",
];

/// Maximum number of emoji search results returned for a filter query.
const MAX_REACTION_RESULTS: usize = 24;

/// Built-in Infomaniak kChat system emoji shortcodes.
const KCHAT_SYSTEM_EMOJIS: &[&str] = &[
    "kchat",
    "kmeet",
    "calendar",
    "chk",
    "contacts",
    "kdrive",
    "ksuite",
    "mail",
    "kpaste",
    "swisstransfer",
    "tasks",
];

/// A single candidate row in the reaction picker (`shortcode` + rendered `glyph`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReactionCandidate {
    pub(crate) shortcode: String,
    pub(crate) glyph: String,
}

struct RankedReaction {
    name_only: bool,
    exact: bool,
    score: u32,
    shortcode: String,
    glyph: String,
}

struct EmojiMatch<'a> {
    name_only: bool,
    exact: bool,
    score: u32,
    shortcode: &'a str,
}

/// Returns quick-reaction presets (when `query` is empty, with `active_codes` promoted first)
/// or ranked standard + custom workspace emoji matches.
#[must_use]
pub(crate) fn filtered_reactions_for_post(
    query: &str,
    active_codes: &[String],
    custom_emojis: &[CustomEmoji],
) -> Vec<ReactionCandidate> {
    let needle = query.trim().trim_matches(':').to_lowercase();
    let fuzzy_query = FuzzyQuery::new(&needle);
    if fuzzy_query.is_empty() {
        return quick_reaction_candidates(active_codes);
    }

    let mut matcher = FuzzyMatcher::new();
    let mut ranked: Vec<RankedReaction> = Vec::new();
    for emoji in emojis::iter() {
        if let Some(hit) = match_emoji(emoji, &mut matcher, &fuzzy_query, &needle) {
            ranked.push(RankedReaction {
                name_only: hit.name_only,
                exact: hit.exact,
                score: hit.score,
                shortcode: hit.shortcode.to_owned(),
                glyph: sanitize_terminal_text(emoji.as_str()),
            });
        }
    }
    append_custom_emoji_matches(
        &mut ranked,
        &mut matcher,
        &fuzzy_query,
        &needle,
        custom_emojis,
    );
    ranked.sort_by(|a, b| {
        a.name_only
            .cmp(&b.name_only)
            .then_with(|| b.exact.cmp(&a.exact))
            .then_with(|| b.score.cmp(&a.score))
            .then_with(|| a.shortcode.cmp(&b.shortcode))
    });
    ranked
        .into_iter()
        .take(MAX_REACTION_RESULTS)
        .map(|item| ReactionCandidate {
            shortcode: item.shortcode,
            glyph: item.glyph,
        })
        .collect()
}

fn append_custom_emoji_matches(
    ranked: &mut Vec<RankedReaction>,
    matcher: &mut FuzzyMatcher,
    query: &FuzzyQuery,
    needle: &str,
    custom_emojis: &[CustomEmoji],
) {
    let names = custom_emojis
        .iter()
        .map(|e| e.name.as_str())
        .chain(KCHAT_SYSTEM_EMOJIS.iter().copied());
    for name in names {
        if let Some(score) = matcher.score(name, query)
            && !ranked.iter().any(|existing| existing.shortcode == name)
        {
            ranked.push(RankedReaction {
                name_only: false,
                exact: name.to_lowercase() == needle,
                score,
                shortcode: name.to_owned(),
                glyph: "✦".to_owned(),
            });
        }
    }
}

fn quick_reaction_candidates(active_codes: &[String]) -> Vec<ReactionCandidate> {
    let mut out = Vec::new();
    for code in active_codes {
        out.push(ReactionCandidate {
            shortcode: code.clone(),
            glyph: resolve_shortcode_glyph(code),
        });
    }
    for &code in QUICK_REACTIONS {
        if out.iter().any(|c| c.shortcode == code) {
            continue;
        }
        if let Some(e) = emojis::get_by_shortcode(code) {
            out.push(ReactionCandidate {
                shortcode: code.to_owned(),
                glyph: sanitize_terminal_text(e.as_str()),
            });
        }
    }
    out
}

fn match_emoji<'a>(
    emoji: &'a emojis::Emoji,
    matcher: &mut FuzzyMatcher,
    query: &FuzzyQuery,
    needle: &str,
) -> Option<EmojiMatch<'a>> {
    let primary = emoji.shortcode()?;
    let mut best: Option<(bool, u32, &'a str)> = None;
    for code in emoji.shortcodes() {
        if let Some(score) = matcher.score(code, query) {
            let exact = code == needle;
            if best
                .is_none_or(|(prev_exact, prev_score, _)| (exact, score) > (prev_exact, prev_score))
            {
                best = Some((exact, score, code));
            }
        }
    }
    if let Some((exact, score, shortcode)) = best {
        return Some(EmojiMatch {
            name_only: false,
            exact,
            score,
            shortcode,
        });
    }
    matcher.score(emoji.name(), query).map(|score| EmojiMatch {
        name_only: true,
        exact: false,
        score,
        shortcode: primary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtered_reactions_ranks_exact_prefix_and_fuzzy_shortcodes() {
        let exact = filtered_reactions_for_post("rocket", &[], &[]);
        assert_eq!(exact.first().map(|c| c.shortcode.as_str()), Some("rocket"));

        let fuzzy_rocket = filtered_reactions_for_post("rckt", &[], &[]);
        assert!(
            fuzzy_rocket.iter().any(|c| c.shortcode == "rocket"),
            "expected 'rckt' to fuzzy-match 'rocket', got {fuzzy_rocket:?}"
        );

        let fuzzy_check = filtered_reactions_for_post("wcm", &[], &[]);
        assert!(
            fuzzy_check
                .iter()
                .any(|c| c.shortcode == "white_check_mark"),
            "expected 'wcm' to fuzzy-match 'white_check_mark', got {fuzzy_check:?}"
        );

        let cldr = filtered_reactions_for_post("grinning squinting", &[], &[]);
        assert!(
            !cldr.is_empty(),
            "expected CLDR full-name fallback to match multi-word query"
        );
    }

    #[test]
    fn filtered_reactions_promotes_active_and_ranks_custom_and_system_emojis() {
        let active = vec!["fire".to_owned()];
        let presets = filtered_reactions_for_post("", &active, &[]);
        assert_eq!(presets.first().map(|c| c.shortcode.as_str()), Some("fire"));

        let custom = vec![CustomEmoji {
            id: "1".to_owned(),
            name: "kchat_party".to_owned(),
        }];
        let matches = filtered_reactions_for_post("kchat", &[], &custom);
        assert_eq!(matches.first().map(|c| c.shortcode.as_str()), Some("kchat"));
        assert!(matches.iter().any(|c| c.shortcode == "kchat_party"));
    }
}
