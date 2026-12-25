//! Inline `~channel` autocomplete provider across joined public and private channels.

use std::{cmp::Reverse, collections::HashSet};

use kerm_app::{FuzzyMatcher, FuzzyQuery, SlashCompletion, sanitize_display_text};
use kerm_chat_api::models::channel::{Channel, ChannelType};

use super::MAX_INLINE_COMPLETIONS;
use crate::domain::ChannelEntry;

struct RankedChannel {
    exact: bool,
    prefix: bool,
    score: u32,
    slug_lower: String,
    label: String,
    insert: String,
    description: Option<String>,
}

impl RankedChannel {
    fn sort_key(&self) -> (Reverse<bool>, Reverse<bool>, Reverse<u32>, &str) {
        (
            Reverse(self.exact),
            Reverse(self.prefix),
            Reverse(self.score),
            &self.slug_lower,
        )
    }
}

/// Returns up to 8 ranked `~channel` completions from joined public and private channels.
///
/// Direct messages and group DMs are excluded. Fuzzy matching checks both channel slug (`name`)
/// and `display_name`, ranking exact > prefix > fuzzy score > alphabetical.
#[must_use]
pub fn complete_channels(query: &str, channels: &[ChannelEntry]) -> Vec<SlashCompletion> {
    let channel_refs: Vec<&Channel> = channels.iter().map(|entry| &entry.channel).collect();
    complete_channels_from_slice(query, &channel_refs)
}

/// Returns up to 8 ranked `~channel` completions from raw [`Channel`] references.
pub(crate) fn complete_channels_from_slice(
    query: &str,
    channels: &[&Channel],
) -> Vec<SlashCompletion> {
    let needle_lower = query.to_lowercase();
    let fuzzy_query = FuzzyQuery::new(query);
    let mut matcher = FuzzyMatcher::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut ranked: Vec<RankedChannel> = channels
        .iter()
        .filter_map(|channel| {
            rank_channel(
                channel,
                &needle_lower,
                &fuzzy_query,
                &mut matcher,
                &mut seen,
            )
        })
        .collect();

    ranked.sort_by(|a, b| a.sort_key().cmp(&b.sort_key()));

    ranked
        .into_iter()
        .take(MAX_INLINE_COMPLETIONS)
        .map(|item| SlashCompletion::new(item.label, item.insert).with_meta(None, item.description))
        .collect()
}

fn rank_channel(
    channel: &Channel,
    needle_lower: &str,
    fuzzy_query: &FuzzyQuery,
    matcher: &mut FuzzyMatcher,
    seen: &mut HashSet<String>,
) -> Option<RankedChannel> {
    if !matches!(channel.kind, ChannelType::Public | ChannelType::Private) {
        return None;
    }
    let slug = sanitize_display_text(&channel.name);
    if slug.is_empty() {
        return None;
    }
    let slug_lower = slug.to_lowercase();
    if !seen.insert(slug_lower.clone()) {
        return None;
    }
    let display_name = sanitize_display_text(&channel.display_name);
    let display_lower = display_name.to_lowercase();
    let score = if fuzzy_query.is_empty() {
        0
    } else {
        matcher.score_any(&[&slug, &display_name], fuzzy_query)?
    };

    let label = if channel.kind == ChannelType::Private {
        format!("🔒 ~{slug}")
    } else {
        format!("~{slug}")
    };
    let description = (!display_name.is_empty() && !display_name.eq_ignore_ascii_case(&slug))
        .then_some(display_name);

    Some(RankedChannel {
        exact: !needle_lower.is_empty()
            && (slug_lower == needle_lower || display_lower == needle_lower),
        prefix: !needle_lower.is_empty()
            && (slug_lower.starts_with(needle_lower) || display_lower.starts_with(needle_lower)),
        score,
        slug_lower,
        label,
        insert: format!("~{slug} "),
        description,
    })
}
