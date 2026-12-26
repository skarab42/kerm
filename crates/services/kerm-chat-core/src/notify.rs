//! UI-agnostic notification policy, mention matching, per-channel cooldowns, and unread badge math.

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

/// Parsed target argument for `/notify channel [target]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyChannelArg<'a> {
    /// Target the currently active channel.
    Active,
    /// Target a specific channel by query (slug, display name, or DM user).
    Target(&'a str),
}

/// Parses a trimmed `/notify` argument when it addresses per-channel settings
/// (`channel` or `channel <target>`, case-insensitive).
#[must_use]
pub fn parse_notify_channel_arg(trimmed: &str) -> Option<NotifyChannelArg<'_>> {
    if trimmed.eq_ignore_ascii_case("channel") {
        return Some(NotifyChannelArg::Active);
    }
    let (head, rest) = trimmed.split_once(char::is_whitespace)?;
    head.eq_ignore_ascii_case("channel").then(|| {
        let target = rest.trim();
        if target.is_empty() {
            NotifyChannelArg::Active
        } else {
            NotifyChannelArg::Target(target)
        }
    })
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
        CHANNEL_NOTIFY_COOLDOWN, IncomingPostNotifyContext, NotifyChannelArg, ThreadFollowState,
        parse_notify_channel_arg, post_mentions_user, resolve_thread_follow_state,
        should_notify_incoming_post, total_unread_badge_count, upsert_member_notify_props,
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
            viewed_channel_id: None,
            viewed_thread_id: None,
            me_id,
            me_username: "alice",
            me_status: Some(&PresenceState::Online),
            channel_kind: Some(ChannelType::Public),
            channel_muted: false,
            channel_notify: kerm_chat_api::ChannelNotifyProps::default(),
            thread_follow: ThreadFollowState::Unknown,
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

    #[test]
    fn should_notify_incoming_post_respects_per_channel_desktop_levels() {
        use kerm_chat_api::{ChannelNotifyLevel, ChannelNotifyProps};

        let (me_id, bob_id, ch_id) = (
            Uuid::from_u128(101),
            Uuid::from_u128(201),
            Uuid::from_u128(301),
        );
        let (t0, base) = (Instant::now(), base_notify_ctx(me_id));
        let plain = sample_post(ch_id, bob_id, "plain update");
        let mention = sample_post(ch_id, bob_id, "hi @alice");
        let check = |mode: NotifyMode, desktop: ChannelNotifyLevel, post: &Post| {
            let ctx = IncomingPostNotifyContext {
                config: NotificationConfig {
                    mode,
                    ..base.config
                },
                channel_notify: ChannelNotifyProps {
                    desktop,
                    ..ChannelNotifyProps::default()
                },
                ..base
            };
            should_notify_incoming_post(&ctx, post, &mut HashMap::new(), t0)
        };

        assert!(check(NotifyMode::Mentions, ChannelNotifyLevel::All, &plain));
        assert!(!check(NotifyMode::Off, ChannelNotifyLevel::All, &plain));
        assert!(!check(NotifyMode::All, ChannelNotifyLevel::None, &mention));
        assert!(!check(NotifyMode::All, ChannelNotifyLevel::Mention, &plain));
        assert!(check(
            NotifyMode::All,
            ChannelNotifyLevel::Mention,
            &mention
        ));
    }

    #[test]
    fn should_notify_incoming_post_respects_ignore_mentions_and_desktop_threads() {
        use kerm_chat_api::{
            ChannelIgnoreMentions, ChannelNotifyLevel, ChannelNotifyProps, ChannelThreadNotify,
        };

        let (me_id, bob_id, ch_id) = (
            Uuid::from_u128(102),
            Uuid::from_u128(202),
            Uuid::from_u128(302),
        );
        let (t0, base) = (Instant::now(), base_notify_ctx(me_id));
        let check = |channel_notify: ChannelNotifyProps, post: &Post| {
            let ctx = IncomingPostNotifyContext {
                channel_notify,
                ..base
            };
            should_notify_incoming_post(&ctx, post, &mut HashMap::new(), t0)
        };
        let direct = sample_post(ch_id, bob_id, "hi @alice");
        let ignore_props = ChannelNotifyProps {
            ignore_channel_mentions: ChannelIgnoreMentions::On,
            ..ChannelNotifyProps::default()
        };
        assert!(check(ignore_props, &direct));
        for msg in ["ping @channel", "ping @all", "ping @here"] {
            assert!(!check(ignore_props, &sample_post(ch_id, bob_id, msg)));
        }

        let mut reply = sample_post(ch_id, bob_id, "hi @alice");
        reply.root_id = Some(Uuid::from_u128(999));
        let no_threads = ChannelNotifyProps {
            desktop: ChannelNotifyLevel::All,
            desktop_threads: ChannelThreadNotify::None,
            ..ChannelNotifyProps::default()
        };
        assert!(!check(no_threads, &reply));
        assert!(check(no_threads, &direct));
    }

    #[test]
    fn focused_client_suppresses_only_currently_viewed_channel_or_thread() {
        let (me_id, bob_id) = (Uuid::from_u128(103), Uuid::from_u128(203));
        let (active_ch, other_ch, open_root, other_root) = (
            Uuid::from_u128(303),
            Uuid::from_u128(304),
            Uuid::from_u128(403),
            Uuid::from_u128(404),
        );
        let t0 = Instant::now();
        let focused = IncomingPostNotifyContext {
            config: NotificationConfig {
                mode: NotifyMode::All,
                ..base_notify_ctx(me_id).config
            },
            client_focused: true,
            viewed_channel_id: Some(active_ch),
            viewed_thread_id: Some(open_root),
            ..base_notify_ctx(me_id)
        };

        let active_root = sample_post(active_ch, bob_id, "hi");
        let other_ch_post = sample_post(other_ch, bob_id, "ping");
        assert!(!should_notify_incoming_post(
            &focused,
            &active_root,
            &mut HashMap::new(),
            t0
        ));
        assert!(should_notify_incoming_post(
            &focused,
            &other_ch_post,
            &mut HashMap::new(),
            t0
        ));

        let mut open_thread_reply = sample_post(active_ch, bob_id, "in open thread");
        open_thread_reply.root_id = Some(open_root);
        let mut other_thread_reply = sample_post(active_ch, bob_id, "in other thread");
        other_thread_reply.root_id = Some(other_root);
        assert!(!should_notify_incoming_post(
            &focused,
            &open_thread_reply,
            &mut HashMap::new(),
            t0
        ));
        assert!(should_notify_incoming_post(
            &focused,
            &other_thread_reply,
            &mut HashMap::new(),
            t0
        ));
    }

    #[test]
    fn system_ephemeral_and_ooo_presence_are_suppressed_while_integrations_notify() {
        let (me_id, bob_id, ch_id) = (
            Uuid::from_u128(104),
            Uuid::from_u128(204),
            Uuid::from_u128(305),
        );
        let t0 = Instant::now();
        let all = IncomingPostNotifyContext {
            config: NotificationConfig {
                mode: NotifyMode::All,
                ..base_notify_ctx(me_id).config
            },
            ..base_notify_ctx(me_id)
        };
        let fires = |ctx: &IncomingPostNotifyContext<'_>, post: &Post| {
            should_notify_incoming_post(ctx, post, &mut HashMap::new(), t0)
        };

        let mut system_post = sample_post(ch_id, bob_id, "bob joined");
        system_post.kind = Some("system_join_channel".to_owned());
        assert!(!fires(&all, &system_post));

        let mut ephemeral_post = sample_post(ch_id, bob_id, "only visible to you");
        ephemeral_post.kind = Some(kerm_chat_api::models::post::EPHEMERAL_POST_TYPE.to_owned());
        assert!(!fires(&all, &ephemeral_post));

        let mut bot_post = sample_post(ch_id, bob_id, "deploy succeeded");
        bot_post
            .props
            .insert("from_bot".to_owned(), serde_json::json!("true"));
        assert!(fires(&all, &bot_post));

        let mut webhook_post = sample_post(ch_id, bob_id, "alert triggered");
        webhook_post
            .props
            .insert("from_webhook".to_owned(), serde_json::json!("true"));
        assert!(fires(&all, &webhook_post));

        let ooo_status = PresenceState::Other("OOO".to_owned());
        let ooo_ctx = IncomingPostNotifyContext {
            me_status: Some(&ooo_status),
            ..all
        };
        assert!(!fires(&ooo_ctx, &sample_post(ch_id, bob_id, "hi @alice")));
    }

    #[test]
    fn unfollowed_thread_suppresses_non_mentions_but_allows_direct_mentions() {
        use kerm_chat_api::{ChannelIgnoreMentions, ChannelNotifyLevel, ChannelNotifyProps};

        let (me_id, bob_id, ch_id, root_id) = (
            Uuid::from_u128(105),
            Uuid::from_u128(205),
            Uuid::from_u128(306),
            Uuid::from_u128(406),
        );
        let t0 = Instant::now();
        let unfollowed = IncomingPostNotifyContext {
            config: NotificationConfig {
                mode: NotifyMode::All,
                ..base_notify_ctx(me_id).config
            },
            thread_follow: ThreadFollowState::Unfollowed,
            ..base_notify_ctx(me_id)
        };
        let reply = |msg: &str| {
            let mut post = sample_post(ch_id, bob_id, msg);
            post.root_id = Some(root_id);
            post
        };
        let fires = |ctx: &IncomingPostNotifyContext<'_>, post: &Post| {
            should_notify_incoming_post(ctx, post, &mut HashMap::new(), t0)
        };

        assert!(!fires(&unfollowed, &reply("plain reply")));
        assert!(fires(&unfollowed, &reply("hey @alice look")));

        let ignore_ch = IncomingPostNotifyContext {
            channel_notify: ChannelNotifyProps {
                ignore_channel_mentions: ChannelIgnoreMentions::On,
                ..ChannelNotifyProps::default()
            },
            ..unfollowed
        };
        assert!(!fires(&ignore_ch, &reply("ping @channel")));

        let desktop_none = IncomingPostNotifyContext {
            channel_notify: ChannelNotifyProps {
                desktop: ChannelNotifyLevel::None,
                ..ChannelNotifyProps::default()
            },
            ..unfollowed
        };
        assert!(!fires(&desktop_none, &reply("hey @alice look")));
    }

    #[test]
    fn resolve_thread_follow_state_handles_precedence_refollow_and_stale_snapshot() {
        use kerm_chat_api::ChannelAutoFollowThreads;

        use crate::{domain::ThreadsFilter, threads_view::ThreadsInbox};

        let (t1, t2) = (Uuid::from_u128(501), Uuid::from_u128(502));
        let mut inbox = ThreadsInbox::default();
        let req = inbox.begin_load(ThreadsFilter::All, true);
        assert!(inbox.apply_loaded(req, ThreadsFilter::All, false, Vec::new()));
        assert!(inbox.is_complete_all_snapshot());

        // Absent from complete All snapshot -> Unfollowed unless auto-follow or locally authored.
        assert_eq!(
            resolve_thread_follow_state(&inbox, Some(t1), ChannelAutoFollowThreads::Off, false),
            ThreadFollowState::Unfollowed
        );
        assert_eq!(
            resolve_thread_follow_state(&inbox, Some(t1), ChannelAutoFollowThreads::On, false),
            ThreadFollowState::Followed
        );
        assert_eq!(
            resolve_thread_follow_state(&inbox, Some(t1), ChannelAutoFollowThreads::Off, true),
            ThreadFollowState::Followed
        );

        // Explicit unfollow overrides locally authored & auto-follow; mark_followed re-follows.
        inbox.remove_unfollowed(t1);
        assert_eq!(
            resolve_thread_follow_state(&inbox, Some(t1), ChannelAutoFollowThreads::On, true),
            ThreadFollowState::Unfollowed
        );
        inbox.mark_followed(t1);
        assert_eq!(
            resolve_thread_follow_state(&inbox, Some(t1), ChannelAutoFollowThreads::Off, false),
            ThreadFollowState::Followed
        );

        // Stale snapshot invalidates complete-snapshot assumption for unknown threads.
        inbox.mark_snapshot_stale();
        assert!(!inbox.is_complete_all_snapshot());
        assert_eq!(
            resolve_thread_follow_state(&inbox, Some(t2), ChannelAutoFollowThreads::Off, false),
            ThreadFollowState::Unknown
        );
    }

    #[test]
    fn parse_notify_channel_arg_handles_case_whitespace_targets_and_non_matches() {
        assert_eq!(
            parse_notify_channel_arg("channel"),
            Some(NotifyChannelArg::Active)
        );
        assert_eq!(
            parse_notify_channel_arg("CHANNEL"),
            Some(NotifyChannelArg::Active)
        );
        assert_eq!(
            parse_notify_channel_arg("channel   "),
            Some(NotifyChannelArg::Active)
        );
        assert_eq!(
            parse_notify_channel_arg("channel #general"),
            Some(NotifyChannelArg::Target("#general"))
        );
        assert_eq!(
            parse_notify_channel_arg("Channel  alice"),
            Some(NotifyChannelArg::Target("alice"))
        );
        assert_eq!(parse_notify_channel_arg("mentions"), None);
        assert_eq!(parse_notify_channel_arg("channels"), None);
        assert_eq!(parse_notify_channel_arg(""), None);
    }

    #[test]
    fn upsert_member_notify_props_updates_existing_preserving_counters() {
        use std::collections::BTreeMap;

        use kerm_chat_api::models::channel::{
            ChannelMarkUnread, ChannelMember, ChannelNotifyLevel, ChannelNotifyProps,
            UpdateChannelNotifyPropsRequest,
        };

        let ch_existing = Uuid::from_u128(601);
        let user_id = Uuid::from_u128(700);
        let mut members = HashMap::from([(
            ch_existing,
            ChannelMember {
                channel_id: ch_existing,
                user_id,
                last_viewed_at: 1_234,
                msg_count: 42,
                mention_count: 3,
                msg_count_root: 20,
                mention_count_root: 1,
                urgent_mention_count: 0,
                notify_props: BTreeMap::new(),
                roles: String::new(),
                scheme_user: false,
                scheme_admin: false,
                scheme_guest: false,
            },
        )]);

        let req = UpdateChannelNotifyPropsRequest::from_props(
            ch_existing,
            user_id,
            ChannelNotifyProps {
                mark_unread: ChannelMarkUnread::Mention,
                desktop: ChannelNotifyLevel::None,
                ..ChannelNotifyProps::default()
            },
        );
        assert!(upsert_member_notify_props(&mut members, None, &req));
        let updated = &members[&ch_existing];
        assert_eq!(updated.msg_count, 42);
        assert_eq!(updated.last_viewed_at, 1_234);
        assert_eq!(updated.mention_count, 3);
        assert!(updated.is_muted());
        assert_eq!(
            updated.parsed_notify_props().desktop,
            ChannelNotifyLevel::None
        );
    }

    #[test]
    fn upsert_member_notify_props_inserts_new_or_ignores_missing_user() {
        use kerm_chat_api::models::channel::{
            ChannelNotifyLevel, ChannelNotifyProps, UpdateChannelNotifyPropsRequest,
        };

        let (ch_new, ch_missing, user_id) = (
            Uuid::from_u128(602),
            Uuid::from_u128(603),
            Uuid::from_u128(700),
        );
        let mut members = HashMap::new();

        let insert_new = UpdateChannelNotifyPropsRequest::from_props(
            ch_new,
            user_id,
            ChannelNotifyProps {
                desktop: ChannelNotifyLevel::All,
                ..ChannelNotifyProps::default()
            },
        );
        assert!(upsert_member_notify_props(
            &mut members,
            Some(user_id),
            &insert_new
        ));
        let inserted = &members[&ch_new];
        assert_eq!(
            (inserted.channel_id, inserted.user_id, inserted.msg_count),
            (ch_new, user_id, 0)
        );
        assert_eq!(
            inserted.parsed_notify_props().desktop,
            ChannelNotifyLevel::All
        );

        let missing_req = UpdateChannelNotifyPropsRequest::from_props(
            ch_missing,
            user_id,
            ChannelNotifyProps::default(),
        );
        assert!(!upsert_member_notify_props(
            &mut members,
            None,
            &missing_req
        ));
        assert!(!members.contains_key(&ch_missing));
    }

    #[test]
    fn persistent_notification_bypasses_mute_mentions_and_channel_props() {
        use kerm_chat_api::{ChannelNotifyLevel, ChannelNotifyProps};

        let (me_id, bob_id, ch_id) = (
            Uuid::from_u128(801),
            Uuid::from_u128(802),
            Uuid::from_u128(803),
        );
        let plain = sample_post(ch_id, bob_id, "urgent outage without mention");
        let muted_mentions = IncomingPostNotifyContext {
            channel_muted: true,
            channel_notify: ChannelNotifyProps {
                desktop: ChannelNotifyLevel::None,
                ..ChannelNotifyProps::default()
            },
            ..base_notify_ctx(me_id)
        };
        assert!(super::should_notify_persistent_notification(
            &muted_mentions,
            &plain
        ));
    }

    #[test]
    fn persistent_notification_respects_global_guards() {
        let (me_id, bob_id, ch_id) = (
            Uuid::from_u128(801),
            Uuid::from_u128(802),
            Uuid::from_u128(803),
        );
        let base = base_notify_ctx(me_id);
        let plain = sample_post(ch_id, bob_id, "urgent outage");

        let mode_off = IncomingPostNotifyContext {
            config: NotificationConfig {
                mode: NotifyMode::Off,
                ..base.config
            },
            ..base
        };
        let no_sink = IncomingPostNotifyContext {
            config: NotificationConfig {
                desktop: false,
                bell: false,
                ..base.config
            },
            ..base
        };
        let viewed = IncomingPostNotifyContext {
            client_focused: true,
            viewed_channel_id: Some(ch_id),
            ..base
        };
        let dnd = IncomingPostNotifyContext {
            me_status: Some(&PresenceState::Dnd),
            ..base
        };
        for ctx in [mode_off, no_sink, viewed, dnd] {
            assert!(!super::should_notify_persistent_notification(&ctx, &plain));
        }

        assert!(!super::should_notify_persistent_notification(
            &base,
            &sample_post(ch_id, me_id, "own urgent")
        ));
        let mut sys = sample_post(ch_id, bob_id, "sys");
        sys.kind = Some("system_join_channel".to_owned());
        assert!(!super::should_notify_persistent_notification(&base, &sys));
        let mut eph = sample_post(ch_id, bob_id, "eph");
        eph.kind = Some(kerm_chat_api::models::post::EPHEMERAL_POST_TYPE.to_owned());
        assert!(!super::should_notify_persistent_notification(&base, &eph));
    }
}
