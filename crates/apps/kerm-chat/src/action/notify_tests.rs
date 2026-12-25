//! Unit tests for focus-aware read receipts, notification filtering/cooldowns, and tab title badges.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use kerm_chat_api::models::{
    channel::{Channel, ChannelMember, ChannelUnreadSummary},
    post::PostList,
    server::Server,
    user::{CurrentUser, PresenceState, User},
};
use kerm_chat_core::{
    config::{NotificationConfig, NotifyMode},
    loader::{ChannelsRefreshSnapshot, UnreadThreadsTotals},
    notify::{CHANNEL_NOTIFY_COOLDOWN, post_mentions_user},
};
use kerm_tui::ThemePreset;
use uuid::Uuid;

use super::{
    Action, Effect, PostAction, PostEffect, SessionEffect,
    notify::{maybe_notify_incoming_post, sync_window_title, total_unread_badge_count},
    reduce,
};
use crate::state::{AppState, ChannelEntry};

fn test_server() -> Server {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(1),
        "name": "acme",
        "display_name": "Acme",
        "team_id": Uuid::from_u128(2)
    }))
    .unwrap_or_else(|err| unreachable!("valid server fixture: {err}"))
}

fn test_me(id: Uuid, username: &str) -> CurrentUser {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "user_id": 42,
        "username": username,
        "nickname": username
    }))
    .unwrap_or_else(|err| unreachable!("valid user fixture: {err}"))
}

fn test_user(id: Uuid, username: &str) -> User {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "username": username,
        "nickname": username
    }))
    .unwrap_or_else(|err| unreachable!("valid peer fixture: {err}"))
}

fn test_channel(id: Uuid, kind: &str, name: &str) -> Channel {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "team_id": Uuid::from_u128(2),
        "type": kind,
        "display_name": name,
        "name": name
    }))
    .unwrap_or_else(|err| unreachable!("valid channel fixture: {err}"))
}

use crate::test_helpers::test_post;

fn setup_notify_state(mode: NotifyMode) -> (AppState, Uuid, Uuid, Uuid, Uuid) {
    let mut state = AppState::new(ThemePreset::Charm);
    state.servers = vec![test_server()];
    let me_id = Uuid::from_u128(100);
    let bob_id = Uuid::from_u128(200);
    let pub_ch_id = Uuid::from_u128(300);
    let dm_ch_id = Uuid::from_u128(301);

    state.me = Some(test_me(me_id, "alice"));
    state.users.insert(bob_id, test_user(bob_id, "Bob"));
    let pub_ch = test_channel(pub_ch_id, "O", "general");
    let dm_ch = test_channel(dm_ch_id, "D", "Bob");
    state.channels = vec![pub_ch.clone(), dm_ch.clone()];
    state.channel_entries = vec![
        ChannelEntry {
            channel: pub_ch,
            unread: ChannelUnreadSummary::default(),
            label: "general".to_owned(),
            peer_status: None,
            muted: false,
        },
        ChannelEntry {
            channel: dm_ch,
            unread: ChannelUnreadSummary::default(),
            label: "Bob".to_owned(),
            peer_status: None,
            muted: false,
        },
    ];
    state.terminal_focused = false;
    state.notifications = NotificationConfig {
        mode,
        desktop: true,
        bell: false,
        title_badge: true,
        preview: true,
    };
    (state, me_id, bob_id, pub_ch_id, dm_ch_id)
}

fn setup_unfocused_single_post(post_id: Uuid, message: &str) -> (AppState, Uuid) {
    let (mut state, _me_id, bob_id, pub_ch_id, _dm_ch_id) = setup_notify_state(NotifyMode::Off);
    state.active_channel_id = Some(pub_ch_id);
    let mut posts_map = BTreeMap::new();
    posts_map.insert(post_id, test_post(post_id, pub_ch_id, bob_id, message));
    let list = PostList {
        order: vec![post_id],
        posts: posts_map,
        next_post_id: None,
        prev_post_id: None,
        has_next: false,
        has_limitation: false,
    };

    let effects = reduce(&mut state, Action::FocusChanged(false));
    assert_eq!(effects, Vec::new());
    assert!(!state.terminal_focused);

    let request_id = state.posts_request_id;
    let effects = reduce(
        &mut state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id: pub_ch_id,
            request_id,
            posts: list,
            users: Vec::new(),
            reset_scroll: true,
            is_around: false,
        }),
    );
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::MarkChannelViewed { .. }))),
        "unfocused terminal must not mark channel viewed"
    );
    (state, pub_ch_id)
}

fn assert_marks_channel_viewed(effects: &[Effect], channel_id: Uuid, post_id: Uuid) {
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::MarkChannelViewed {
            channel_id: cid,
            post_id: pid,
            ..
        }) if *cid == channel_id && *pid == post_id
    )));
}

#[test]
fn unfocused_channel_load_defers_read_receipt_until_focus_gained() {
    let post_id = Uuid::from_u128(900);
    let (mut state, pub_ch_id) = setup_unfocused_single_post(post_id, "hello");

    // Regaining focus flushes MarkChannelViewed for the latest post.
    let effects = reduce(&mut state, Action::FocusChanged(true));
    assert!(state.terminal_focused);
    assert_marks_channel_viewed(&effects, pub_ch_id, post_id);
}

#[test]
fn key_input_while_unfocused_recovers_focus_and_flushes_read_receipt() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let post_id = Uuid::from_u128(901);
    let (mut state, pub_ch_id) = setup_unfocused_single_post(post_id, "ping");

    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)),
    );
    assert!(state.terminal_focused);
    assert_marks_channel_viewed(&effects, pub_ch_id, post_id);
}

#[test]
fn mention_matching_respects_word_boundaries_and_case() {
    assert!(post_mentions_user("hey @alice check this", "alice"));
    assert!(post_mentions_user("PING @ALICE!", "alice"));
    assert!(post_mentions_user("thanks @alice.", "alice"));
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
fn notification_mentions_mode_triggers_on_mentions_and_dms_only() {
    let now = Instant::now();
    let (mut state, _me_id, bob_id, pub_ch_id, dm_ch_id) = setup_notify_state(NotifyMode::Mentions);

    let plain = test_post(Uuid::from_u128(10), pub_ch_id, bob_id, "plain chat");
    assert!(maybe_notify_incoming_post(&mut state, &plain, now).is_none());

    let mention = test_post(Uuid::from_u128(11), pub_ch_id, bob_id, "hi @alice!");
    assert_eq!(
        maybe_notify_incoming_post(&mut state, &mention, now),
        Some(Effect::Session(SessionEffect::Notify {
            title: "#general".to_owned(),
            body: "Bob: hi @alice!".to_owned(),
            desktop: true,
            bell: false,
        }))
    );

    let dm_post = test_post(Uuid::from_u128(12), dm_ch_id, bob_id, "secret ping");
    assert_eq!(
        maybe_notify_incoming_post(&mut state, &dm_post, now),
        Some(Effect::Session(SessionEffect::Notify {
            title: "Bob".to_owned(),
            body: "Bob: secret ping".to_owned(),
            desktop: true,
            bell: false,
        }))
    );
}

#[test]
fn notification_suppressed_for_focus_self_dnd_muted_and_preview_off() {
    let now = Instant::now();
    let (mut state, me_id, bob_id, pub_ch_id, dm_ch_id) = setup_notify_state(NotifyMode::All);
    let plain = test_post(Uuid::from_u128(10), pub_ch_id, bob_id, "plain chat");
    let other_dm = test_post(Uuid::from_u128(14), dm_ch_id, bob_id, "dm while focused");

    state.active_channel_id = Some(pub_ch_id);
    state.terminal_focused = true;
    assert!(maybe_notify_incoming_post(&mut state, &plain, now).is_none());
    assert!(
        maybe_notify_incoming_post(&mut state, &other_dm, now).is_some(),
        "focused terminal must still notify for other channels"
    );
    state.terminal_focused = false;

    let self_post = test_post(Uuid::from_u128(13), pub_ch_id, me_id, "my own msg");
    assert!(maybe_notify_incoming_post(&mut state, &self_post, now).is_none());

    state.statuses.insert(me_id, PresenceState::Dnd);
    assert!(maybe_notify_incoming_post(&mut state, &plain, now).is_none());
    state.statuses.insert(me_id, PresenceState::Online);

    state.members.insert(
        pub_ch_id,
        ChannelMember {
            channel_id: pub_ch_id,
            user_id: me_id,
            last_viewed_at: 0,
            msg_count: 0,
            mention_count: 0,
            msg_count_root: 0,
            mention_count_root: 0,
            urgent_mention_count: 0,
            notify_props: BTreeMap::from([(
                "mark_unread".to_owned(),
                serde_json::Value::String("mention".to_owned()),
            )]),
            roles: String::new(),
            scheme_user: false,
            scheme_admin: false,
            scheme_guest: false,
        },
    );
    assert!(maybe_notify_incoming_post(&mut state, &plain, now).is_none());
    state.members.clear();

    state.notifications.preview = false;
    let res = maybe_notify_incoming_post(&mut state, &plain, now);
    assert!(matches!(
        res,
        Some(Effect::Session(SessionEffect::Notify { body, .. })) if !body.contains("plain chat")
    ));
}

#[test]
fn notification_cooldown_throttles_per_channel_only() {
    let t0 = Instant::now();
    let (mut state, _me_id, bob_id, pub_ch_id, dm_ch_id) = setup_notify_state(NotifyMode::All);

    let p1 = test_post(Uuid::from_u128(1), pub_ch_id, bob_id, "one");
    let p2 = test_post(Uuid::from_u128(2), pub_ch_id, bob_id, "two");
    let dm = test_post(Uuid::from_u128(3), dm_ch_id, bob_id, "dm");

    assert!(maybe_notify_incoming_post(&mut state, &p1, t0).is_some());
    assert!(
        maybe_notify_incoming_post(&mut state, &p2, t0 + Duration::from_secs(1)).is_none(),
        "same channel within cooldown must be throttled"
    );
    assert!(
        maybe_notify_incoming_post(&mut state, &dm, t0 + Duration::from_secs(1)).is_some(),
        "different channel must not be throttled"
    );
    assert!(
        maybe_notify_incoming_post(&mut state, &p2, t0 + CHANNEL_NOTIFY_COOLDOWN).is_some(),
        "same channel after cooldown must fire again"
    );
}

#[test]
fn window_title_deduplicates_and_respects_muted_and_toggle() {
    let (mut state, _me_id, _bob_id, _pub_ch_id, _dm_ch_id) = setup_notify_state(NotifyMode::Off);
    // Initial sync with title_badge=true and 0 unreads emits base title once, then deduplicates.
    assert_eq!(
        sync_window_title(&mut state),
        Some(Effect::Session(SessionEffect::SetWindowTitle(
            "kerm-chat".to_owned()
        )))
    );
    assert!(sync_window_title(&mut state).is_none());

    // 3 unreads in non-muted channel + 5 plain unreads (0 mentions) in muted channel -> (3).
    state.channel_entries[0].unread = ChannelUnreadSummary {
        unread_count: 3,
        unread_root_count: 3,
        has_unread: true,
        ..ChannelUnreadSummary::default()
    };
    state.channel_entries[1].muted = true;
    state.channel_entries[1].unread = ChannelUnreadSummary {
        unread_count: 5,
        unread_root_count: 5,
        has_unread: true,
        ..ChannelUnreadSummary::default()
    };

    assert_eq!(
        sync_window_title(&mut state),
        Some(Effect::Session(SessionEffect::SetWindowTitle(
            "(3) kerm-chat".to_owned()
        )))
    );
    assert!(sync_window_title(&mut state).is_none());

    // Toggling title_badge true -> false clears the title once, then stays silent.
    state.notifications.title_badge = false;
    assert_eq!(
        sync_window_title(&mut state),
        Some(Effect::Session(
            SessionEffect::SetWindowTitle(String::new())
        ))
    );
    assert!(sync_window_title(&mut state).is_none());
}

#[test]
fn window_title_never_emits_when_title_badge_starts_disabled() {
    let (mut state, ..) = setup_notify_state(NotifyMode::Off);
    state.notifications.title_badge = false;
    assert!(sync_window_title(&mut state).is_none());
}

#[test]
fn window_title_ignores_thread_reply_only_channel_unreads() {
    let (mut state, ..) = setup_notify_state(NotifyMode::Off);
    state.channel_entries[0].unread = ChannelUnreadSummary {
        unread_count: 5,
        unread_root_count: 0,
        mention_count: 2,
        mention_root_count: 0,
        urgent_mention_count: 0,
        has_unread: false,
    };
    assert_eq!(total_unread_badge_count(&state), 0);
}

fn thread_only_refresh_snapshot(
    state: &AppState,
    channel_id: Uuid,
    user_id: Uuid,
) -> ChannelsRefreshSnapshot {
    let (mut refreshed_ch, dm_ch) = (state.channels[0].clone(), state.channels[1].clone());
    refreshed_ch.total_msg_count = 15;
    refreshed_ch.total_msg_count_root = 10;
    let member = ChannelMember {
        channel_id,
        user_id,
        last_viewed_at: 1_700_000_000_000,
        msg_count: 10,
        mention_count: 2,
        msg_count_root: 10,
        mention_count_root: 0,
        urgent_mention_count: 0,
        notify_props: BTreeMap::new(),
        roles: String::new(),
        scheme_user: false,
        scheme_admin: false,
        scheme_guest: false,
    };
    ChannelsRefreshSnapshot {
        channels: vec![refreshed_ch, dm_ch],
        members: vec![member],
        categories: Vec::new(),
        category_order: Vec::new(),
        unread_threads_totals: UnreadThreadsTotals::default(),
        users: Vec::new(),
        statuses: std::collections::HashMap::new(),
    }
}

#[test]
fn realtime_thread_reply_in_inactive_channel_does_not_mark_channel_unread() {
    let (mut state, me_id, bob_id, pub_ch_id, dm_ch_id) = setup_notify_state(NotifyMode::Off);
    state.active_channel_id = Some(dm_ch_id);
    let generation = state.workspace_generation;

    let payload = serde_json::json!({
        "channel_id": pub_ch_id,
        "post": {
            "id": Uuid::from_u128(901),
            "channel_id": pub_ch_id,
            "user_id": bob_id,
            "root_id": Uuid::from_u128(900),
            "message": "thread reply",
            "create_at": 1_700_000_050_000_u64
        }
    });
    let _ = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: kerm_chat_rt::RealtimeEvent::Domain {
                scope: kerm_chat_rt::EventScope::Posts,
                channel: Some("private-team.test".to_owned()),
                event_name: "posted".to_owned(),
                data: Some(payload),
            },
        },
    );

    let snapshot = thread_only_refresh_snapshot(&state, pub_ch_id, me_id);
    let _ = reduce(
        &mut state,
        Action::Workspace(super::WorkspaceAction::ChannelsRefreshed {
            generation,
            snapshot: Box::new(snapshot),
        }),
    );

    let pub_entry = state
        .channel_entries
        .iter()
        .find(|e| e.channel.id == pub_ch_id);
    assert!(pub_entry.is_some_and(|e| !e.unread.has_unread && e.unread.unread_root_count == 0));
    assert_eq!(total_unread_badge_count(&state), 0);
    state.capture_unread_divider(pub_ch_id);
    assert_eq!(state.unread_divider_at, None);
}

#[test]
fn slash_notify_command_and_autocomplete_work() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use crate::command::{
        CompletionContext, DomainSlashCommand, ParsedInput, SlashCommand, complete_slash,
        parse_input,
    };

    let ctx = CompletionContext {
        channels: &[],
        dm_users: &[],
        categories: &[],
        workspaces: &[],
        themes: &[],
        keymaps: &[],
        server_commands: &[],
    };
    let completions = complete_slash("/notify ", &ctx);
    let labels: Vec<&str> = completions.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, vec!["channel", "off", "mentions", "all", "test"]);
    assert_eq!(
        parse_input("/notify mentions"),
        ParsedInput::Command(SlashCommand::Domain(DomainSlashCommand::Notify(Some(
            "mentions".to_owned()
        ))))
    );

    let (mut state, _, _, _, _) = setup_notify_state(NotifyMode::Off);
    state.composer.insert_str("/notify mentions");
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    assert_eq!(state.notifications.mode, NotifyMode::Mentions);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::SaveNotifications(cfg)) if cfg.mode == NotifyMode::Mentions
    )));

    state.composer.insert_str("/notify test");
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::Notify { desktop: true, .. })
    )));
}

#[test]
fn notify_settings_modal_handles_keyboard() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use crate::state::{NotifySettingsState, Overlay};

    let (mut state, _, _, _, _) = setup_notify_state(NotifyMode::Mentions);
    state.composer.insert_str("/notify");
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    assert_eq!(
        state.overlay,
        Overlay::NotifySettings(NotifySettingsState { selected: 1 })
    );

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
    );
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE)),
    );
    assert_eq!(state.notifications.mode, NotifyMode::All);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::SaveNotifications(cfg)) if cfg.mode == NotifyMode::All
    )));

    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE)),
    );
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::Notify { .. })))
    );
}

#[test]
fn notify_settings_modal_handles_mouse() {
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::{Terminal, backend::TestBackend};

    use crate::{
        state::{NotifySettingsState, Overlay},
        ui,
    };

    let (mut state, _, _, _, _) = setup_notify_state(NotifyMode::All);
    state.open_overlay(Overlay::NotifySettings(NotifySettingsState::open(
        ui::notify_mode_index(state.notifications.mode),
    )));
    let backend = TestBackend::new(100, 30);
    let mut terminal =
        Terminal::new(backend).unwrap_or_else(|err| unreachable!("test terminal: {err}"));
    terminal
        .draw(|frame| ui::draw(frame, &state))
        .unwrap_or_else(|err| unreachable!("draw frame: {err}"));
    let regions = state.layout.get();
    let effects = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: regions.overlay_list.x + 4,
            row: regions.overlay_list.y + 7,
            modifiers: KeyModifiers::NONE,
        }),
    );
    assert!(state.notifications.bell);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::SaveNotifications(cfg)) if cfg.bell
    )));

    let esc = regions.modal_cancel_btn;
    let _ = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: esc.x,
            row: esc.y,
            modifiers: KeyModifiers::NONE,
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn focused_terminal_respects_main_view_and_open_thread_scope() {
    use crate::state::MainView;

    let now = Instant::now();
    let (mut state, _me_id, bob_id, pub_ch_id, _dm_ch_id) = setup_notify_state(NotifyMode::All);
    let open_root = Uuid::from_u128(700);
    let other_root = Uuid::from_u128(701);

    state.terminal_focused = true;
    state.active_channel_id = Some(pub_ch_id);
    let _ = state.open_thread(pub_ch_id, test_post(open_root, pub_ch_id, bob_id, "root"));

    let mut open_reply = test_post(Uuid::from_u128(710), pub_ch_id, bob_id, "open reply");
    open_reply.root_id = Some(open_root);
    assert!(maybe_notify_incoming_post(&mut state, &open_reply, now).is_none());

    let mut other_reply = test_post(Uuid::from_u128(711), pub_ch_id, bob_id, "other reply");
    other_reply.root_id = Some(other_root);
    assert!(maybe_notify_incoming_post(&mut state, &other_reply, now).is_some());

    // In Drafts view, neither active channel nor RHS thread is viewed -> root post notifies.
    state.main_view = MainView::Drafts;
    let root_post = test_post(Uuid::from_u128(712), pub_ch_id, bob_id, "in hidden channel");
    assert!(
        maybe_notify_incoming_post(&mut state, &root_post, now + CHANNEL_NOTIFY_COOLDOWN).is_some()
    );

    // In Threads view, active channel root posts notify while the open detail thread is suppressed.
    state.main_view = MainView::Threads;
    assert!(
        maybe_notify_incoming_post(&mut state, &root_post, now + CHANNEL_NOTIFY_COOLDOWN * 2)
            .is_some()
    );
    assert!(
        maybe_notify_incoming_post(&mut state, &open_reply, now + CHANNEL_NOTIFY_COOLDOWN * 3)
            .is_none()
    );
}

#[test]
fn notification_suppresses_system_ephemeral_ooo_and_unfollowed_threads_and_strips_markdown() {
    use kerm_chat_api::models::post::EPHEMERAL_POST_TYPE;
    use kerm_chat_core::domain::ThreadsFilter;

    let now = Instant::now();
    let (mut state, me_id, bob_id, pub_ch_id, _dm_ch_id) = setup_notify_state(NotifyMode::All);

    let mut sys_post = test_post(Uuid::from_u128(801), pub_ch_id, bob_id, "joined");
    sys_post.kind = Some("system_join_channel".to_owned());
    assert!(maybe_notify_incoming_post(&mut state, &sys_post, now).is_none());

    let mut eph_post = test_post(Uuid::from_u128(802), pub_ch_id, bob_id, "ephemeral");
    eph_post.kind = Some(EPHEMERAL_POST_TYPE.to_owned());
    assert!(maybe_notify_incoming_post(&mut state, &eph_post, now).is_none());

    state
        .statuses
        .insert(me_id, PresenceState::Other("ooo".to_owned()));
    let md_post = test_post(
        Uuid::from_u128(803),
        pub_ch_id,
        bob_id,
        "Check **bold**, _italic_, `code`, and [docs](https://example.com)",
    );
    assert!(maybe_notify_incoming_post(&mut state, &md_post, now).is_none());
    state.statuses.insert(me_id, PresenceState::Online);

    assert_eq!(
        maybe_notify_incoming_post(&mut state, &md_post, now),
        Some(Effect::Session(SessionEffect::Notify {
            title: "#general".to_owned(),
            body: "Bob: Check bold, italic, code, and docs".to_owned(),
            desktop: true,
            bell: false,
        }))
    );

    // Complete All Threads inbox with zero followed threads marks other threads unfollowed.
    let req = state.threads_view.begin_load(ThreadsFilter::All, true);
    state
        .threads_view
        .apply_loaded(req, ThreadsFilter::All, false, Vec::new());
    let mut unfollowed_reply = test_post(Uuid::from_u128(804), pub_ch_id, bob_id, "plain reply");
    unfollowed_reply.root_id = Some(Uuid::from_u128(800));
    assert!(
        maybe_notify_incoming_post(&mut state, &unfollowed_reply, now + CHANNEL_NOTIFY_COOLDOWN)
            .is_none()
    );

    let mut mention_reply = test_post(Uuid::from_u128(805), pub_ch_id, bob_id, "hey @alice");
    mention_reply.root_id = Some(Uuid::from_u128(800));
    assert!(
        maybe_notify_incoming_post(&mut state, &mention_reply, now + CHANNEL_NOTIFY_COOLDOWN)
            .is_some()
    );
}

#[test]
fn unfollow_refollow_and_realtime_thread_event_update_notification_follow_state() {
    use kerm_chat_core::domain::ThreadsFilter;

    let now = Instant::now();
    let (mut state, _me_id, bob_id, pub_ch_id, _dm_ch_id) = setup_notify_state(NotifyMode::All);
    let (t1, t2) = (Uuid::from_u128(850), Uuid::from_u128(851));

    let req = state.threads_view.begin_load(ThreadsFilter::All, true);
    state
        .threads_view
        .apply_loaded(req, ThreadsFilter::All, false, Vec::new());
    assert!(state.threads_view.inbox.is_complete_all_snapshot());

    state.remove_unfollowed_thread_local(t1);
    let mut reply_t1 = test_post(Uuid::from_u128(860), pub_ch_id, bob_id, "follow up");
    reply_t1.root_id = Some(t1);
    assert!(maybe_notify_incoming_post(&mut state, &reply_t1, now).is_none());

    // Replying/re-following T1 restores notifications for non-mention replies in T1.
    state.threads_view.inbox.mark_followed(t1);
    assert!(maybe_notify_incoming_post(&mut state, &reply_t1, now).is_some());

    // A realtime thread_follow_changed outside Threads view invalidates the complete snapshot.
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: kerm_chat_rt::RealtimeEvent::Domain {
                scope: kerm_chat_rt::EventScope::Posts,
                channel: Some("private-team.test".to_owned()),
                event_name: kerm_chat_rt::EVENT_THREAD_FOLLOW_CHANGED.to_owned(),
                data: None,
            },
        },
    );
    assert!(!state.threads_view.inbox.is_complete_all_snapshot());

    let mut reply_t2 = test_post(Uuid::from_u128(861), pub_ch_id, bob_id, "new thread reply");
    reply_t2.root_id = Some(t2);
    assert!(
        maybe_notify_incoming_post(&mut state, &reply_t2, now + CHANNEL_NOTIFY_COOLDOWN).is_some()
    );
}

#[test]
fn reconnect_and_lagged_outside_threads_view_invalidate_complete_snapshot() {
    use kerm_chat_core::domain::ThreadsFilter;
    use kerm_chat_rt::{ConnectionState, RealtimeEvent};

    let (mut state, ..) = setup_notify_state(NotifyMode::All);
    let generation = state.workspace_generation;

    let req = state.threads_view.begin_load(ThreadsFilter::All, true);
    state
        .threads_view
        .apply_loaded(req, ThreadsFilter::All, false, Vec::new());
    assert!(state.threads_view.inbox.is_complete_all_snapshot());

    let _ = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Connection(ConnectionState::Reconnecting {
                attempt: 1,
                delay_secs: 1,
            }),
        },
    );
    let _ = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Connection(ConnectionState::Connected),
        },
    );
    assert!(!state.threads_view.inbox.is_complete_all_snapshot());

    // Reloading All clears snapshot_stale; a Lagged event outside Threads view marks it stale again.
    let req2 = state.threads_view.begin_load(ThreadsFilter::All, true);
    state
        .threads_view
        .apply_loaded(req2, ThreadsFilter::All, false, Vec::new());
    assert!(state.threads_view.inbox.is_complete_all_snapshot());

    let _ = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Lagged { dropped: 5 },
        },
    );
    assert!(!state.threads_view.inbox.is_complete_all_snapshot());
}
