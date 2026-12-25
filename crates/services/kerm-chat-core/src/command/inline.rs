//! Inline `@mention`, `:emoji:`, and `~channel` autocomplete candidate providers for `kerm-chat`.

mod channel;
mod emoji;
#[cfg(test)]
mod tests;

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    hash::BuildHasher,
};

use kerm_app::{
    FuzzyMatcher, FuzzyQuery, InlineToken, InlineTriggerKind, SlashCompletion,
    sanitize_display_text,
};
use kerm_chat_api::models::{emoji::CustomEmoji, user::User};
use uuid::Uuid;

pub(crate) use self::channel::complete_channels_from_slice;
pub use self::{channel::complete_channels, emoji::complete_emojis};
use crate::domain::ChannelEntry;

/// Maximum number of inline autocomplete suggestions returned per query.
pub(super) const MAX_INLINE_COMPLETIONS: usize = 8;

/// Built-in kChat broadcast mention handles.
const BUILTIN_MENTIONS: &[&str] = &["all", "here", "channel"];

/// Dispatches inline `@mention`, `:emoji:`, or `~channel` candidate lookup for `token`.
#[must_use]
pub fn complete_inline_token<S1: BuildHasher, S2: BuildHasher>(
    token: InlineToken<'_>,
    users: &HashMap<Uuid, User, S1>,
    channel_author_ids: &HashSet<Uuid, S2>,
    custom_emojis: &[CustomEmoji],
    channels: &[ChannelEntry],
) -> Vec<SlashCompletion> {
    match token.kind {
        InlineTriggerKind::Mention => complete_mentions(token.query, users, channel_author_ids),
        InlineTriggerKind::Emoji => complete_emojis(token.query, custom_emojis),
        InlineTriggerKind::Channel => complete_channels(token.query, channels),
        InlineTriggerKind::SearchOperator => Vec::new(),
    }
}

struct RankedMention {
    exact: bool,
    prefix: bool,
    tier: u8,
    score: u32,
    username_lower: String,
    username: String,
}

/// Returns up to 8 ranked `@mention` completions from workspace users and built-in handles.
///
/// Active-channel authors (and active DM peers) rank ahead of built-in `@all`/`@here`/`@channel`
/// and other workspace users. Fuzzy matching checks `username`, `nickname`, and `first_name` +
/// `last_name`.
#[must_use]
pub fn complete_mentions<S1: BuildHasher, S2: BuildHasher>(
    query: &str,
    users: &HashMap<Uuid, User, S1>,
    channel_author_ids: &HashSet<Uuid, S2>,
) -> Vec<SlashCompletion> {
    let users_slice: Vec<&User> = users.values().collect();
    complete_mentions_inner(
        query,
        &users_slice,
        |id| channel_author_ids.contains(&id),
        true,
    )
}

/// Returns up to 8 ranked user-only `@mention` completions (excluding `@all`/`@here`/`@channel`)
/// from `users`, formatted with `@<username>` labels and `@<username> ` insertions.
pub(crate) fn complete_user_mentions_from_slice(
    query: &str,
    users: &[&User],
) -> Vec<SlashCompletion> {
    complete_mentions_inner(query, users, |_| false, false)
}

fn complete_mentions_inner<F: Fn(Uuid) -> bool>(
    query: &str,
    users: &[&User],
    is_channel_author: F,
    include_builtins: bool,
) -> Vec<SlashCompletion> {
    let needle_lower = query.to_lowercase();
    let fuzzy_query = FuzzyQuery::new_normalized(query);
    let mut matcher = FuzzyMatcher::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut ranked: Vec<RankedMention> = Vec::new();

    collect_user_mentions(
        users,
        is_channel_author,
        (&needle_lower, &fuzzy_query),
        (&mut matcher, &mut seen, &mut ranked),
    );
    if include_builtins {
        collect_builtin_mentions(
            (&needle_lower, &fuzzy_query),
            (&mut matcher, &mut seen, &mut ranked),
        );
    }

    sort_and_format_mentions(ranked)
}

fn sort_and_format_mentions(mut ranked: Vec<RankedMention>) -> Vec<SlashCompletion> {
    ranked.sort_by(|a, b| {
        (
            Reverse(a.exact),
            Reverse(a.prefix),
            a.tier,
            Reverse(a.score),
            &a.username_lower,
        )
            .cmp(&(
                Reverse(b.exact),
                Reverse(b.prefix),
                b.tier,
                Reverse(b.score),
                &b.username_lower,
            ))
    });

    ranked
        .into_iter()
        .take(MAX_INLINE_COMPLETIONS)
        .map(|item| {
            SlashCompletion::new(
                format!("@{}", item.username),
                format!("@{} ", item.username),
            )
        })
        .collect()
}

fn collect_user_mentions<F: Fn(Uuid) -> bool>(
    users: &[&User],
    is_channel_author: F,
    (needle_lower, fuzzy_query): (&str, &FuzzyQuery),
    (matcher, seen, ranked): (
        &mut FuzzyMatcher,
        &mut HashSet<String>,
        &mut Vec<RankedMention>,
    ),
) {
    let mut sorted_users: Vec<&User> = users.to_vec();
    sorted_users.sort_by(|a, b| {
        let a_in = is_channel_author(a.id);
        let b_in = is_channel_author(b.id);
        b_in.cmp(&a_in)
            .then_with(|| {
                a.username
                    .bytes()
                    .map(|byte| byte.to_ascii_lowercase())
                    .cmp(b.username.bytes().map(|byte| byte.to_ascii_lowercase()))
            })
            .then_with(|| a.nickname.is_none().cmp(&b.nickname.is_none()))
            .then_with(|| a.first_name.is_none().cmp(&b.first_name.is_none()))
            .then_with(|| a.username.cmp(&b.username))
    });

    for user in sorted_users {
        let username = sanitize_display_text(&user.username);
        if username.is_empty() {
            continue;
        }
        let username_lower = username.to_lowercase();
        if !seen.insert(username_lower.clone()) {
            continue;
        }
        let tier = if is_channel_author(user.id) { 0 } else { 2 };
        let Some(score) = score_user_mention(user, &username, matcher, fuzzy_query) else {
            continue;
        };
        ranked.push(RankedMention {
            exact: !needle_lower.is_empty() && username_lower == needle_lower,
            prefix: !needle_lower.is_empty() && username_lower.starts_with(needle_lower),
            tier,
            score,
            username_lower,
            username,
        });
    }
}

fn score_user_mention(
    user: &User,
    sanitized_username: &str,
    matcher: &mut FuzzyMatcher,
    fuzzy_query: &FuzzyQuery,
) -> Option<u32> {
    if fuzzy_query.is_empty() {
        return Some(0);
    }
    let nick = user
        .nickname
        .as_deref()
        .map_or_default(sanitize_display_text);
    let first = user
        .first_name
        .as_deref()
        .map_or_default(sanitize_display_text);
    let last = user
        .last_name
        .as_deref()
        .map_or_default(sanitize_display_text);
    let full_name = format!("{first} {last}").trim().to_owned();
    matcher.score_any(
        &[sanitized_username, &nick, &first, &last, &full_name],
        fuzzy_query,
    )
}

fn collect_builtin_mentions(
    (needle_lower, fuzzy_query): (&str, &FuzzyQuery),
    (matcher, seen, ranked): (
        &mut FuzzyMatcher,
        &mut HashSet<String>,
        &mut Vec<RankedMention>,
    ),
) {
    for &handle in BUILTIN_MENTIONS {
        let handle_lower = handle.to_owned();
        if !seen.insert(handle_lower.clone()) {
            continue;
        }
        let score = if fuzzy_query.is_empty() {
            0
        } else {
            let Some(score) = matcher.score(handle, fuzzy_query) else {
                continue;
            };
            score
        };
        ranked.push(RankedMention {
            exact: !needle_lower.is_empty() && handle_lower == needle_lower,
            prefix: !needle_lower.is_empty() && handle_lower.starts_with(needle_lower),
            tier: 1,
            score,
            username_lower: handle_lower,
            username: handle.to_owned(),
        });
    }
}
