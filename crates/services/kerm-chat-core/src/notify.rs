//! UI-agnostic notification policy, mention matching, per-channel cooldowns, and unread badge math.

pub mod command;
pub mod format;
#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, HashMap},
    hash::BuildHasher,
    time::{Duration, Instant},
};

use kerm_chat_api::models::{
    channel::{
        ChannelAutoFollowThreads, ChannelIgnoreMentions, ChannelMember, ChannelNotifyLevel,
        ChannelNotifyProps, ChannelThreadNotify, ChannelType, UpdateChannelNotifyPropsRequest,
    },
    post::Post,
    user::PresenceState,
};
use uuid::Uuid;

pub use self::{
    command::{
        NotifyChannelArg, NotifyCommandArg, parse_notify_channel_arg, parse_notify_command_arg,
    },
    format::{format_notification_body, format_notification_title, format_window_title},
};
use crate::{
    config::{NotificationConfig, NotifyMode},
    domain::{ChannelEntry, effective_mention_count},
    threads_view::ThreadsInbox,
};

/// Minimum interval between notifications for the same channel to prevent alert storms.
pub const CHANNEL_NOTIFY_COOLDOWN: Duration = Duration::from_secs(3);

/// Known CRT follow state for the parent thread of an incoming thread reply.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ThreadFollowState {
    /// Follow state is not known locally (e.g. Threads inbox not fully loaded).
    #[default]
    Unknown,
    /// Thread is known to be followed by the user.
    Followed,
    /// Thread is known to be unfollowed by the user.
    Unfollowed,
}

/// Context needed to decide whether an incoming realtime post should trigger a notification.
#[derive(Debug, Clone, Copy)]
pub struct IncomingPostNotifyContext<'a> {
    /// Active notification configuration (`mode`, `desktop`, `bell`, `preview`, `title_badge`).
    pub config: NotificationConfig,
    /// Whether the client UI/window currently has focus.
    pub client_focused: bool,
    /// Channel currently visible in the main message stream (`None` outside channel view).
    pub viewed_channel_id: Option<Uuid>,
    /// Root post ID of the thread currently visible in the thread detail pane, if any.
    pub viewed_thread_id: Option<Uuid>,
    /// Authenticated user ID.
    pub me_id: Uuid,
    /// Authenticated username used for `@username` mention matching.
    pub me_username: &'a str,
    /// Authenticated user's current presence status (DND and OOO suppress notifications).
    pub me_status: Option<&'a PresenceState>,
    /// Kind of the channel receiving the post (`Direct` / `Group` always match `Mentions` mode).
    pub channel_kind: Option<ChannelType>,
    /// Whether the target channel or its parent category is muted.
    pub channel_muted: bool,
    /// Per-channel notification preferences parsed from `ChannelMember.notify_props`.
    pub channel_notify: ChannelNotifyProps,
    /// Known CRT follow state for the post's parent thread (ignored for root posts).
    pub thread_follow: ThreadFollowState,
}

/// Returns `true` when `root_id` matches a post authored by `me_id` in either `channel_posts`
/// or the currently open `thread_root`.
#[must_use]
pub fn is_locally_authored_root(
    channel_posts: &[Post],
    thread_root: Option<&Post>,
    root_id: Uuid,
    me_id: Uuid,
) -> bool {
    channel_posts
        .iter()
        .any(|post| post.id == root_id && post.user_id == me_id)
        || thread_root.is_some_and(|root| root.id == root_id && root.user_id == me_id)
}

/// Resolves the known CRT follow state for an incoming post from local inbox state, per-channel
/// auto-follow configuration, and whether the local user authored the root post.
#[must_use]
pub fn resolve_thread_follow_state(
    inbox: &ThreadsInbox,
    root_id: Option<Uuid>,
    channel_auto_follow: ChannelAutoFollowThreads,
    locally_authored_root: bool,
) -> ThreadFollowState {
    let Some(root_id) = root_id else {
        return ThreadFollowState::Unknown;
    };
    if inbox.is_explicitly_unfollowed(root_id) {
        return ThreadFollowState::Unfollowed;
    }
    if inbox.contains_thread(root_id)
        || channel_auto_follow == ChannelAutoFollowThreads::On
        || locally_authored_root
    {
        return ThreadFollowState::Followed;
    }
    if inbox.is_complete_all_snapshot() {
        return ThreadFollowState::Unfollowed;
    }
    ThreadFollowState::Unknown
}

/// Computes total unread count across non-muted channels, mentions in muted channels,
/// and unread followed threads.
#[must_use]
pub fn total_unread_badge_count(
    channel_entries: &[ChannelEntry],
    unread_threads_count: u64,
    unread_threads_mentions: u64,
) -> u64 {
    let channel_unreads: u64 = channel_entries
        .iter()
        .map(|entry| {
            let mentions = effective_mention_count(&entry.unread);
            if entry.muted {
                mentions
            } else {
                entry.unread.unread_root_count.max(mentions)
            }
        })
        .sum();
    let thread_unreads = unread_threads_count.max(unread_threads_mentions);
    channel_unreads.saturating_add(thread_unreads)
}

fn passes_global_notify_guards(ctx: &IncomingPostNotifyContext<'_>, post: &Post) -> bool {
    ctx.config.mode != NotifyMode::Off
        && (ctx.config.desktop || ctx.config.bell)
        && post.user_id != ctx.me_id
        && !post.is_system()
        && !post.is_ephemeral()
        && !is_suppressed_presence(ctx.me_status)
}

/// Evaluates whether an incoming realtime post should trigger a notification, applying the
/// per-channel [`CHANNEL_NOTIFY_COOLDOWN`] and recording `now` when allowed.
#[must_use]
pub fn should_notify_incoming_post<S: BuildHasher>(
    ctx: &IncomingPostNotifyContext<'_>,
    post: &Post,
    last_notify_at: &mut HashMap<Uuid, Instant, S>,
    now: Instant,
) -> bool {
    if !passes_global_notify_guards(ctx, post)
        || is_post_in_viewed_target(ctx, post)
        || ctx.channel_muted
    {
        return false;
    }
    if !channel_desktop_allows_post(ctx, post) {
        return false;
    }
    if last_notify_at
        .get(&post.channel_id)
        .is_some_and(|prev| now.saturating_duration_since(*prev) < CHANNEL_NOTIFY_COOLDOWN)
    {
        return false;
    }
    last_notify_at.insert(post.channel_id, now);
    true
}

/// Evaluates whether a `persistent_notification_triggered` event should notify the user.
///
/// Intentionally bypasses `NotifyMode::Mentions`, `channel_muted`, `channel_notify`, and
/// [`CHANNEL_NOTIFY_COOLDOWN`].
#[must_use]
pub fn should_notify_persistent_notification(
    ctx: &IncomingPostNotifyContext<'_>,
    post: &Post,
) -> bool {
    passes_global_notify_guards(ctx, post) && !is_post_in_viewed_target(ctx, post)
}

fn is_post_in_viewed_target(ctx: &IncomingPostNotifyContext<'_>, post: &Post) -> bool {
    ctx.client_focused
        && post.root_id.map_or_else(
            || ctx.viewed_channel_id == Some(post.channel_id),
            |root_id| ctx.viewed_thread_id == Some(root_id),
        )
}

fn is_suppressed_presence(status: Option<&PresenceState>) -> bool {
    match status {
        Some(PresenceState::Dnd) => true,
        Some(PresenceState::Other(raw)) => raw.trim().eq_ignore_ascii_case("ooo"),
        _ => false,
    }
}

fn channel_desktop_allows_post(ctx: &IncomingPostNotifyContext<'_>, post: &Post) -> bool {
    if post.is_thread_reply() && ctx.channel_notify.desktop_threads == ChannelThreadNotify::None {
        return false;
    }
    if post.is_thread_reply() && ctx.thread_follow == ThreadFollowState::Unfollowed {
        return ctx.channel_notify.desktop != ChannelNotifyLevel::None
            && post_mentions_user_with(
                &post.message,
                ctx.me_username,
                ctx.channel_notify.ignore_channel_mentions != ChannelIgnoreMentions::On,
            );
    }
    match ctx.channel_notify.desktop {
        ChannelNotifyLevel::None => false,
        ChannelNotifyLevel::All => true,
        ChannelNotifyLevel::Mention => matches_mentions_mode(ctx, post),
        ChannelNotifyLevel::Default => {
            ctx.config.mode != NotifyMode::Mentions || matches_mentions_mode(ctx, post)
        }
    }
}

fn matches_mentions_mode(ctx: &IncomingPostNotifyContext<'_>, post: &Post) -> bool {
    let is_dm = matches!(
        ctx.channel_kind,
        Some(ChannelType::Direct | ChannelType::Group)
    );
    let include_channel_mentions =
        ctx.channel_notify.ignore_channel_mentions != ChannelIgnoreMentions::On;
    is_dm || post_mentions_user_with(&post.message, ctx.me_username, include_channel_mentions)
}

/// Returns `true` when `message` mentions `@username`, `@all`, `@here`, or `@channel` on Unicode
/// word boundaries (case-insensitive).
#[must_use]
pub fn post_mentions_user(message: &str, username: &str) -> bool {
    post_mentions_user_with(message, username, true)
}

fn post_mentions_user_with(message: &str, username: &str, include_channel_mentions: bool) -> bool {
    let all_triggers = [username, "all", "here", "channel"];
    let triggers: &[&str] = if include_channel_mentions {
        &all_triggers
    } else {
        &all_triggers[..1]
    };
    for (at_idx, _) in message.match_indices('@') {
        let preceded_by_word = message[..at_idx]
            .chars()
            .next_back()
            .is_some_and(|ch| ch.is_alphanumeric() || ch == '_');
        if preceded_by_word {
            continue;
        }
        let after = &message[at_idx + 1..];
        if triggers
            .iter()
            .any(|trigger| !trigger.is_empty() && starts_with_mention_token(after, trigger))
        {
            return true;
        }
    }
    false
}

fn starts_with_mention_token(after_at: &str, trigger: &str) -> bool {
    let mut after_chars = after_at.chars();
    for expected in trigger.chars() {
        let Some(actual) = after_chars.next() else {
            return false;
        };
        if !actual.eq_ignore_ascii_case(&expected)
            && actual.to_lowercase().ne(expected.to_lowercase())
        {
            return false;
        }
    }
    match after_chars.next() {
        None => true,
        Some('.') => !after_chars.next().is_some_and(char::is_alphanumeric),
        Some(next) => !(next.is_alphanumeric() || matches!(next, '_' | '-')),
    }
}

/// Applies `request` to the cached [`ChannelMember::notify_props`] for `request.channel_id`,
/// inserting a default member entry when absent and `user_id` is `Some`.
///
/// Returns `true` if `members` was mutated, or `false` when no entry existed and `user_id` is `None`.
pub fn upsert_member_notify_props<S: BuildHasher>(
    members: &mut HashMap<Uuid, ChannelMember, S>,
    user_id: Option<Uuid>,
    request: &UpdateChannelNotifyPropsRequest,
) -> bool {
    if let Some(member) = members.get_mut(&request.channel_id) {
        request.apply_to_map(&mut member.notify_props);
        return true;
    }
    let Some(user_id) = user_id else {
        return false;
    };
    let mut notify_props = BTreeMap::new();
    request.apply_to_map(&mut notify_props);
    members.insert(
        request.channel_id,
        ChannelMember {
            channel_id: request.channel_id,
            user_id,
            last_viewed_at: 0,
            msg_count: 0,
            mention_count: 0,
            msg_count_root: 0,
            mention_count_root: 0,
            urgent_mention_count: 0,
            notify_props,
            roles: String::new(),
            scheme_user: false,
            scheme_admin: false,
            scheme_guest: false,
        },
    );
    true
}
