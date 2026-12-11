//! Emoji reaction candidate lookup and ranking for the reaction picker modal.

use kerm_chat_api::models::emoji::CustomEmoji;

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

/// Returns quick-reaction presets (when `query` is empty, with `active_codes` promoted first)
/// or ranked standard + custom workspace emoji matches.
#[must_use]
pub(crate) fn filtered_reactions_for_post(
    query: &str,
    active_codes: &[String],
    custom_emojis: &[CustomEmoji],
) -> Vec<ReactionCandidate> {
    let needle = query.trim().trim_matches(':').to_lowercase();
    if needle.is_empty() {
        return quick_reaction_candidates(active_codes);
    }

    let mut ranked: Vec<(u8, String, String)> = Vec::new();
    for emoji in emojis::iter() {
        if let Some((rank, code)) = match_emoji(emoji, &needle) {
            ranked.push((
                rank,
                code.to_owned(),
                sanitize_terminal_text(emoji.as_str()),
            ));
        }
    }
    append_custom_emoji_matches(&mut ranked, &needle, custom_emojis);
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    ranked
        .into_iter()
        .take(MAX_REACTION_RESULTS)
        .map(|(_, shortcode, glyph)| ReactionCandidate { shortcode, glyph })
        .collect()
}

fn shortcode_rank(shortcode: &str, needle: &str) -> Option<u8> {
    if shortcode == needle {
        Some(0)
    } else if shortcode.starts_with(needle) {
        Some(1)
    } else if shortcode.contains(needle) {
        Some(2)
    } else {
        None
    }
}

fn append_custom_emoji_matches(
    ranked: &mut Vec<(u8, String, String)>,
    needle: &str,
    custom_emojis: &[CustomEmoji],
) {
    let names = custom_emojis
        .iter()
        .map(|e| e.name.as_str())
        .chain(KCHAT_SYSTEM_EMOJIS.iter().copied());
    for name in names {
        let lower = name.to_lowercase();
        if let Some(r) = shortcode_rank(&lower, needle)
            && !ranked.iter().any(|(_, existing, _)| existing == name)
        {
            ranked.push((r, name.to_owned(), "✦".to_owned()));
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

fn match_emoji<'a>(emoji: &'a emojis::Emoji, needle: &str) -> Option<(u8, &'a str)> {
    let primary = emoji.shortcode()?;
    let mut best: Option<(u8, &'a str)> = None;
    for code in emoji.shortcodes() {
        if let Some(r) = shortcode_rank(code, needle)
            && best.is_none_or(|(prev, _)| r < prev)
        {
            best = Some((r, code));
        }
    }
    if best.is_some() {
        return best;
    }
    emoji
        .name()
        .to_lowercase()
        .contains(needle)
        .then_some((3, primary))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcode_rank_orders_exact_prefix_substring() {
        assert_eq!(shortcode_rank("rocket", "rocket"), Some(0));
        assert_eq!(shortcode_rank("rocket_ship", "rocket"), Some(1));
        assert_eq!(shortcode_rank("my_rocket", "rocket"), Some(2));
        assert_eq!(shortcode_rank("heart", "rocket"), None);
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
