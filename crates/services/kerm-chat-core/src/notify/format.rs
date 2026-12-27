//! UI-agnostic formatting for window-title unread badges and desktop notification payloads.

use std::{collections::HashMap, hash::BuildHasher};

use kerm_app::{sanitize_display_multiline_text, sanitize_display_text};
use kerm_chat_api::models::{channel::ChannelType, post::Post, user::User};
use uuid::Uuid;

use crate::{domain::ChannelEntry, markdown::strip_markdown_to_plain_text};

/// Formats a client window/tab title with an optional unread count prefix.
#[must_use]
pub fn format_window_title(base_title: &str, unread: u64) -> String {
    if unread > 0 {
        format!("({unread}) {base_title}")
    } else {
        base_title.to_owned()
    }
}

/// Formats the desktop notification title for a post in `channel_id`.
///
/// Sanitizes the resolved channel label, prefixes `#` for public and private channels unless
/// already prefixed, and falls back to `fallback_title` when `channel_id` is not present in
/// `channel_entries`.
#[must_use]
pub fn format_notification_title(
    channel_entries: &[ChannelEntry],
    channel_id: Uuid,
    fallback_title: &str,
) -> String {
    let Some(entry) = channel_entries
        .iter()
        .find(|entry| entry.channel.id == channel_id)
    else {
        return fallback_title.to_owned();
    };
    let clean = sanitize_display_text(&entry.label);
    match entry.channel.kind {
        ChannelType::Public | ChannelType::Private => {
            if clean.starts_with('#') {
                clean
            } else {
                format!("#{clean}")
            }
        }
        ChannelType::Direct | ChannelType::Group => clean,
    }
}

/// Formats the desktop notification body for `post`.
///
/// Returns `fallback_body` immediately when `show_preview` is `false`. Otherwise strips
/// Markdown and sanitizes display text, falling back to `post.attachment_summary()` and then
/// `fallback_body`, and prefixes `"{author}: "` when the post author resolves to a non-empty
/// sanitized display label.
#[must_use]
pub fn format_notification_body<S: BuildHasher>(
    post: &Post,
    users: &HashMap<Uuid, User, S>,
    show_preview: bool,
    fallback_body: &str,
) -> String {
    if !show_preview {
        return fallback_body.to_owned();
    }
    let snippet = Some(plain_notification_snippet(&post.message))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            post.attachment_summary()
                .map(|summary| plain_notification_snippet(&summary))
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| fallback_body.to_owned());
    users
        .get(&post.user_id)
        .map(|user| sanitize_display_text(user.display_label()))
        .filter(|author| !author.is_empty())
        .map_or_else(|| snippet.clone(), |author| format!("{author}: {snippet}"))
}

fn plain_notification_snippet(raw: &str) -> String {
    let pre = sanitize_display_multiline_text(raw);
    let plain = strip_markdown_to_plain_text(&pre);
    sanitize_display_text(&plain).trim().to_owned()
}
