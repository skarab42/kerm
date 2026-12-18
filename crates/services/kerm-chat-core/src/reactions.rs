//! Emoji reaction candidate lookup, ranking, and per-post reaction aggregation.

use kerm_app::{FuzzyMatcher, FuzzyQuery, resolve_shortcode_glyph, sanitize_display_text};
use kerm_chat_api::models::{emoji::CustomEmoji, post::Reaction};
use uuid::Uuid;

/// Default quick-access reaction shortcodes shown when the filter input is empty.
pub const QUICK_REACTIONS: &[&str] = &[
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
pub const MAX_REACTION_RESULTS: usize = 24;

/// Built-in Infomaniak kChat system emoji shortcodes.
pub const KCHAT_SYSTEM_EMOJIS: &[&str] = &[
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

/// A single candidate row in a reaction picker (`shortcode` + display `glyph`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionCandidate {
    /// Emoji shortcode without surrounding colons.
    pub shortcode: String,
    /// Display-sanitized Unicode glyph (or fallback marker for custom/system emojis).
    pub glyph: String,
}

/// Aggregated reaction pill for a single emoji shortcode on a post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionSummary<'a> {
    /// Raw emoji shortcode name.
    pub emoji_name: &'a str,
    /// Total number of users who reacted with this emoji.
    pub count: usize,
    /// `true` if `me_id` is among the users who reacted with this emoji.
    pub reacted_by_me: bool,
}

/// Aggregates raw [`Reaction`] records in first-seen order with per-emoji counts and whether
/// `me_id` reacted.
#[must_use]
pub fn aggregate_reactions<'a>(
    reactions: &'a [Reaction],
    me_id: Option<Uuid>,
) -> Vec<ReactionSummary<'a>> {
    let mut grouped: Vec<ReactionSummary<'a>> = Vec::new();
    for react in reactions {
        let is_me = me_id == Some(react.user_id);
        if let Some(slot) = grouped
            .iter_mut()
            .find(|item| item.emoji_name == react.emoji_name)
        {
            slot.count += 1;
            slot.reacted_by_me |= is_me;
        } else {
            grouped.push(ReactionSummary {
                emoji_name: react.emoji_name.as_str(),
                count: 1,
                reacted_by_me: is_me,
            });
        }
    }
    grouped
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
pub fn filtered_reactions_for_post(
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
                glyph: sanitize_display_text(emoji.as_str()),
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
        if emojis::get_by_shortcode(code).is_some() {
            out.push(ReactionCandidate {
                shortcode: code.to_owned(),
                glyph: resolve_shortcode_glyph(code),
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
    use kerm_chat_api::models::{emoji::CustomEmoji, post::Reaction};
    use uuid::Uuid;

    use super::{ReactionSummary, aggregate_reactions, filtered_reactions_for_post};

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

    #[test]
    fn aggregate_reactions_preserves_order_counts_and_me_flag() {
        let post_id = Uuid::from_u128(1);
        let me = Uuid::from_u128(10);
        let bob = Uuid::from_u128(20);
        let reactions = vec![
            Reaction {
                user_id: bob,
                post_id,
                emoji_name: "rocket".to_owned(),
                create_at: Some(0),
            },
            Reaction {
                user_id: me,
                post_id,
                emoji_name: "heart".to_owned(),
                create_at: Some(0),
            },
            Reaction {
                user_id: me,
                post_id,
                emoji_name: "rocket".to_owned(),
                create_at: Some(0),
            },
        ];

        assert_eq!(
            aggregate_reactions(&reactions, Some(me)),
            vec![
                ReactionSummary {
                    emoji_name: "rocket",
                    count: 2,
                    reacted_by_me: true,
                },
                ReactionSummary {
                    emoji_name: "heart",
                    count: 1,
                    reacted_by_me: true,
                },
            ]
        );
        assert!(!aggregate_reactions(&reactions, None)[0].reacted_by_me);
    }
}
