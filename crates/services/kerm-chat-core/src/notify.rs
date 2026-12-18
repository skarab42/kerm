//! UI-agnostic notification policy, mention matching, per-channel cooldowns, and unread badge math.

use std::{
    collections::HashMap,
    hash::BuildHasher,
    time::{Duration, Instant},
};

use kerm_chat_api::models::{channel::ChannelType, post::Post, user::PresenceState};
use uuid::Uuid;

use crate::{
    config::{NotificationConfig, NotifyMode},
    domain::{ChannelEntry, effective_mention_count},
};

/// Minimum interval between notifications for the same channel to prevent alert storms.
pub const CHANNEL_NOTIFY_COOLDOWN: Duration = Duration::from_secs(3);

/// Context needed to decide whether an incoming realtime post should trigger a notification.
#[derive(Debug, Clone, Copy)]
pub struct IncomingPostNotifyContext<'a> {
    /// Active notification configuration (`mode`, `desktop`, `bell`, `preview`, `title_badge`).
    pub config: NotificationConfig,
    /// Whether the client UI/window currently has focus.
    pub client_focused: bool,
    /// Authenticated user ID.
    pub me_id: Uuid,
    /// Authenticated username used for `@username` mention matching.
    pub me_username: &'a str,
    /// Authenticated user's current presence status (DND suppresses notifications).
    pub me_status: Option<&'a PresenceState>,
    /// Kind of the channel receiving the post (`Direct` / `Group` always match `Mentions` mode).
    pub channel_kind: Option<ChannelType>,
    /// Whether the target channel or its parent category is muted.
    pub channel_muted: bool,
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

/// Evaluates whether an incoming realtime post should trigger a notification, applying the
/// per-channel [`CHANNEL_NOTIFY_COOLDOWN`] and recording `now` when allowed.
#[must_use]
pub fn should_notify_incoming_post<S: BuildHasher>(
    ctx: &IncomingPostNotifyContext<'_>,
    post: &Post,
    last_notify_at: &mut HashMap<Uuid, Instant, S>,
    now: Instant,
) -> bool {
    if ctx.config.mode == NotifyMode::Off
        || (!ctx.config.desktop && !ctx.config.bell)
        || ctx.client_focused
        || post.user_id == ctx.me_id
        || ctx.me_status == Some(&PresenceState::Dnd)
        || ctx.channel_muted
    {
        return false;
    }
    if ctx.config.mode == NotifyMode::Mentions && !matches_mentions_mode(ctx, post) {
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

fn matches_mentions_mode(ctx: &IncomingPostNotifyContext<'_>, post: &Post) -> bool {
    let is_dm = matches!(
        ctx.channel_kind,
        Some(ChannelType::Direct | ChannelType::Group)
    );
    is_dm || post_mentions_user(&post.message, ctx.me_username)
}

/// Returns `true` when `message` mentions `@username`, `@all`, `@here`, or `@channel` on Unicode
/// word boundaries (case-insensitive).
#[must_use]
pub fn post_mentions_user(message: &str, username: &str) -> bool {
    let triggers = [username, "all", "here", "channel"];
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

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        time::{Duration, Instant},
    };

    use kerm_chat_api::models::{
        channel::{Channel, ChannelType, ChannelUnreadSummary},
        post::Post,
        user::PresenceState,
    };
    use uuid::Uuid;

    use super::{
        CHANNEL_NOTIFY_COOLDOWN, IncomingPostNotifyContext, post_mentions_user,
        should_notify_incoming_post, total_unread_badge_count,
    };
    use crate::{
        config::{NotificationConfig, NotifyMode},
        domain::ChannelEntry,
    };

    fn sample_post(channel_id: Uuid, user_id: Uuid, message: &str) -> Post {
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(1),
            "channel_id": channel_id,
            "user_id": user_id,
            "message": message,
            "create_at": 1_700_000_000_000_u64
        }))
        .unwrap_or_else(|err| unreachable!("valid post fixture: {err}"))
    }

    fn sample_channel_entry(muted: bool, unread_root_count: u64, mentions: u64) -> ChannelEntry {
        let channel: Channel = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(10),
            "team_id": Uuid::from_u128(20),
            "type": "O",
            "display_name": "general",
            "name": "general"
        }))
        .unwrap_or_else(|err| unreachable!("valid channel fixture: {err}"));
        ChannelEntry {
            channel,
            unread: ChannelUnreadSummary {
                unread_root_count,
                mention_root_count: mentions,
                ..ChannelUnreadSummary::default()
            },
            label: "general".to_owned(),
            peer_status: None,
            muted,
        }
    }

    #[test]
    fn post_mentions_user_respects_unicode_word_boundaries() {
        assert!(post_mentions_user("hey @alice check this", "alice"));
        assert!(post_mentions_user("PING @ALICE!", "alice"));
        assert!(post_mentions_user("thanks @alice.", "alice"));
        assert!(post_mentions_user("bonjour @éloïse!", "Éloïse"));
        assert!(post_mentions_user("@here please review", "alice"));
        assert!(post_mentions_user("cc @all", "alice"));
        assert!(post_mentions_user("@channel standup", "alice"));

        assert!(!post_mentions_user("hello @alicia", "alice"));
        assert!(!post_mentions_user("hello @alice_smith", "alice"));
        assert!(!post_mentions_user("hello @alice.smith", "alice"));
        assert!(!post_mentions_user("send to bob@all.com", "alice"));
        assert!(!post_mentions_user("just a plain message", "alice"));
    }

    #[test]
    fn total_unread_badge_count_respects_muted_channels_and_threads() {
        let entries = vec![
            sample_channel_entry(false, 4, 1),
            sample_channel_entry(true, 9, 2),
        ];
        assert_eq!(total_unread_badge_count(&entries, 3, 5), 11);
    }

    fn base_notify_ctx(me_id: Uuid) -> IncomingPostNotifyContext<'static> {
        IncomingPostNotifyContext {
            config: NotificationConfig {
                mode: NotifyMode::Mentions,
                desktop: true,
                bell: false,
                title_badge: true,
                preview: true,
            },
            client_focused: false,
            me_id,
            me_username: "alice",
            me_status: Some(&PresenceState::Online),
            channel_kind: Some(ChannelType::Public),
            channel_muted: false,
        }
    }

    #[test]
    fn should_notify_incoming_post_enforces_policy_and_cooldown() {
        let (me_id, bob_id, ch_id) = (
            Uuid::from_u128(100),
            Uuid::from_u128(200),
            Uuid::from_u128(300),
        );
        let mut last = HashMap::new();
        let t0 = Instant::now();
        let base = base_notify_ctx(me_id);

        let plain = sample_post(ch_id, bob_id, "hello world");
        let mention = sample_post(ch_id, bob_id, "hi @alice");
        assert!(!should_notify_incoming_post(&base, &plain, &mut last, t0));
        assert!(should_notify_incoming_post(&base, &mention, &mut last, t0));
        assert!(!should_notify_incoming_post(
            &base,
            &mention,
            &mut last,
            t0 + Duration::from_secs(1)
        ));
        assert!(should_notify_incoming_post(
            &base,
            &mention,
            &mut last,
            t0 + CHANNEL_NOTIFY_COOLDOWN
        ));

        let dnd = IncomingPostNotifyContext {
            me_status: Some(&PresenceState::Dnd),
            ..base
        };
        assert!(!should_notify_incoming_post(
            &dnd,
            &mention,
            &mut last,
            t0 + Duration::from_secs(10)
        ));
        let own = sample_post(ch_id, me_id, "@alice");
        assert!(!should_notify_incoming_post(
            &base,
            &own,
            &mut last,
            t0 + Duration::from_secs(10)
        ));
    }
}
