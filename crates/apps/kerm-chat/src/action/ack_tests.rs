//! Reducer, modal, and real-time tests for post acknowledgements and persistent notifications.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::models::{
    channel::Channel,
    post::{Post, PostAcknowledgement, PostMetadata, PostPriority, PostPriorityLevel},
    server::Server,
    user::{CurrentUser, User},
};
use kerm_chat_core::{
    config::{NotificationConfig, NotifyMode},
    messages::ACK_UNACK_WINDOW_MS,
};
use kerm_chat_rt::{
    EVENT_PERSISTENT_NOTIFICATION_TRIGGERED, EVENT_POST_ACKNOWLEDGEMENT_ADDED,
    EVENT_POST_ACKNOWLEDGEMENT_REMOVED, EventScope, RealtimeEvent,
};
use kerm_tui::ThemePreset;
use ratatui::layout::Rect;
use serde_json::json;
use uuid::Uuid;

use crate::{
    action::{Action, Effect, PostAction, PostEffect, QueryEffect, SessionEffect, reduce},
    state::{AppState, BannerKind, FocusPane, LoadStatus, Overlay},
};

fn mouse(kind: MouseEventKind, column: u16, row: u16) -> Action {
    Action::Mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    })
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn shift(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::SHIFT)
}

fn seeded_state() -> (AppState, Uuid, Uuid, Uuid) {
    let mut state = AppState::new(ThemePreset::Charm);
    let (team_id, ch_id, me_id, bob_id) = (
        Uuid::from_u128(10),
        Uuid::from_u128(20),
        Uuid::from_u128(30),
        Uuid::from_u128(40),
    );
    let srv: Server = serde_json::from_value(json!({
        "id": team_id, "name": "acme", "display_name": "Acme", "team_id": team_id
    }))
    .unwrap_or_else(|err| unreachable!("valid server: {err}"));
    state.servers = vec![srv];
    state.me = Some(
        serde_json::from_value::<CurrentUser>(json!({
            "id": me_id, "user_id": 1001, "username": "alice", "first_name": "Alice"
        }))
        .unwrap_or_else(|err| unreachable!("valid current user: {err}")),
    );
    state.users.insert(
        bob_id,
        serde_json::from_value::<User>(json!({
            "id": bob_id, "username": "bob", "first_name": "Bob"
        }))
        .unwrap_or_else(|err| unreachable!("valid user: {err}")),
    );
    let ch: Channel = serde_json::from_value(json!({
        "id": ch_id, "team_id": team_id, "type": "O", "display_name": "general", "name": "general"
    }))
    .unwrap_or_else(|err| unreachable!("valid channel: {err}"));
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.focus = FocusPane::Messages;
    state.rebuild_sidebar();
    (state, ch_id, me_id, bob_id)
}

fn make_ack_post(
    id: Uuid,
    ch_id: Uuid,
    author: Uuid,
    requested_ack: bool,
    acks: Vec<PostAcknowledgement>,
) -> Post {
    let mut post = crate::test_helpers::test_post(id, ch_id, author, "Please confirm");
    post.metadata = Some(PostMetadata {
        priority: Some(PostPriority {
            priority: PostPriorityLevel::Important,
            requested_ack,
            persistent_notifications: false,
        }),
        acknowledgements: acks,
        ..PostMetadata::default()
    });
    post
}

fn extract_ack_request_id(effects: &[Effect], expected_ack: bool) -> Option<u64> {
    match effects {
        [Effect::Post(PostEffect::SetPostAcknowledgement(p))] if p.acknowledged == expected_ack => {
            Some(p.request_id)
        }
        _ => None,
    }
}

fn dispatch_posts_event(
    state: &mut AppState,
    event_name: &str,
    data: serde_json::Value,
) -> Vec<Effect> {
    let generation = state.workspace_generation;
    reduce(
        state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Posts,
                channel: Some("private-user.1001".to_owned()),
                event_name: event_name.to_owned(),
                data: Some(data),
            },
        },
    )
}

fn assert_ack_key_info_only(state: &mut AppState) {
    let effects = reduce(state, Action::Key(key(KeyCode::Char('a'))));
    assert_eq!(effects.len(), 0);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );
}

#[test]
fn ack_on_non_requested_post_shows_info_without_effect() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _me_id, bob_id) = seeded_state();
    let post_id = Uuid::from_u128(101);
    state.stream.buffer.posts = vec![make_ack_post(post_id, ch_id, bob_id, false, Vec::new())];
    state.stream.selected_post_id = Some(post_id);

    assert_ack_key_info_only(&mut state);
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn ack_on_own_post_opens_modal_and_fetches_missing_acknowledgers() {
    let (mut state, ch_id, me_id, _bob_id) = seeded_state();
    let post_id = Uuid::from_u128(102);
    let unknown_user = Uuid::from_u128(999);
    let ack = PostAcknowledgement {
        user_id: unknown_user,
        post_id,
        acknowledged_at: 1_700_000_000_000,
    };
    state.stream.buffer.posts = vec![make_ack_post(post_id, ch_id, me_id, true, vec![ack])];
    state.stream.selected_post_id = Some(post_id);

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    assert!(matches!(state.overlay, Overlay::AckDetails(m) if m.post_id == post_id));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::RefreshUsers { user_ids, .. })
            if user_ids == &vec![unknown_user]
    )));
}

fn complete_ack(
    state: &mut AppState,
    request_id: u64,
    post_id: Uuid,
    user_id: Uuid,
    result: Result<Option<PostAcknowledgement>, String>,
) {
    let generation = state.workspace_generation;
    let _ = reduce(
        state,
        Action::Post(PostAction::AcknowledgementCompleted {
            generation,
            request_id,
            post_id,
            user_id,
            result,
        }),
    );
}

#[test]
fn ack_applies_optimistically_to_channel_and_thread_and_syncs_server_timestamp() {
    let (mut state, ch_id, me_id, bob_id) = seeded_state();
    let post_id = Uuid::from_u128(103);
    let post = make_ack_post(post_id, ch_id, bob_id, true, Vec::new());
    state.stream.buffer.posts = vec![post.clone()];
    state.stream.selected_post_id = Some(post_id);
    state.open_thread(ch_id, post);
    state.focus = FocusPane::Messages;

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    let req_id = extract_ack_request_id(&effects, true);
    assert!(req_id.is_some());
    assert_eq!(state.stream.buffer.posts[0].acknowledgements().len(), 1);
    let thread_acks = state
        .thread
        .as_deref()
        .map(|t| t.stream.buffer.posts[0].acknowledgements().len());
    assert_eq!(thread_acks, Some(1));

    let server_ts = crate::format::current_unix_ms().saturating_sub(1_000);
    let server_ack = PostAcknowledgement {
        user_id: me_id,
        post_id,
        acknowledged_at: server_ts,
    };
    complete_ack(
        &mut state,
        req_id.unwrap_or(0),
        post_id,
        me_id,
        Ok(Some(server_ack)),
    );
    assert_eq!(
        state.stream.buffer.posts[0].acknowledgements()[0].acknowledged_at,
        server_ts
    );
}

#[test]
fn unack_within_window_removes_optimistically_and_rolls_back_on_error() {
    let (mut state, ch_id, me_id, bob_id) = seeded_state();
    let post_id = Uuid::from_u128(109);
    let server_ts = crate::format::current_unix_ms().saturating_sub(1_000);
    let ack = PostAcknowledgement {
        user_id: me_id,
        post_id,
        acknowledged_at: server_ts,
    };
    state.stream.buffer.posts = vec![make_ack_post(post_id, ch_id, bob_id, true, vec![ack])];
    state.stream.selected_post_id = Some(post_id);

    let unack_effects = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    let unack_req_id = extract_ack_request_id(&unack_effects, false);
    assert!(unack_req_id.is_some());
    assert_eq!(state.stream.buffer.posts[0].acknowledgements(), []);

    complete_ack(
        &mut state,
        unack_req_id.unwrap_or(0),
        post_id,
        me_id,
        Err("err".to_owned()),
    );
    assert_eq!(
        state.stream.buffer.posts[0].acknowledgements()[0].acknowledged_at,
        server_ts
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
}

#[test]
fn ack_error_rolls_back_optimistic_add() {
    let (mut state, ch_id, me_id, bob_id) = seeded_state();
    let post_id = Uuid::from_u128(104);
    state.stream.buffer.posts = vec![make_ack_post(post_id, ch_id, bob_id, true, Vec::new())];
    state.stream.selected_post_id = Some(post_id);

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    let req_id = extract_ack_request_id(&effects, true);
    assert!(req_id.is_some());
    assert_eq!(state.stream.buffer.posts[0].acknowledgements().len(), 1);

    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Post(PostAction::AcknowledgementCompleted {
            generation,
            request_id: req_id.unwrap_or(0),
            post_id,
            user_id: me_id,
            result: Err("forbidden".to_owned()),
        }),
    );
    assert_eq!(state.stream.buffer.posts[0].acknowledgements(), []);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
}

#[test]
fn ack_after_five_minute_window_is_locked_locally() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, me_id, bob_id) = seeded_state();
    let post_id = Uuid::from_u128(105);
    let old_ts = crate::format::current_unix_ms().saturating_sub(ACK_UNACK_WINDOW_MS + 60_000);
    let old_ack = PostAcknowledgement {
        user_id: me_id,
        post_id,
        acknowledged_at: old_ts,
    };
    state.stream.buffer.posts = vec![make_ack_post(post_id, ch_id, bob_id, true, vec![old_ack])];
    state.stream.selected_post_id = Some(post_id);

    assert_ack_key_info_only(&mut state);
    assert_eq!(state.stream.buffer.posts[0].acknowledgements().len(), 1);
}

#[test]
fn ack_details_modal_navigation_toggle_mouse_scroll_and_outside_click() {
    let (mut state, ch_id, _me_id, bob_id) = seeded_state();
    let post_id = Uuid::from_u128(106);
    let acks = vec![
        PostAcknowledgement {
            user_id: bob_id,
            post_id,
            acknowledged_at: 1_700_000_001_000,
        },
        PostAcknowledgement {
            user_id: Uuid::from_u128(41),
            post_id,
            acknowledged_at: 1_700_000_002_000,
        },
    ];
    state.stream.buffer.posts = vec![make_ack_post(post_id, ch_id, bob_id, true, acks)];
    state.stream.selected_post_id = Some(post_id);

    let _ = reduce(&mut state, Action::Key(shift('A')));
    assert!(matches!(state.overlay, Overlay::AckDetails(m) if m.selected == 0));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    assert!(matches!(state.overlay, Overlay::AckDetails(m) if m.selected == 1));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Home)));
    assert!(matches!(state.overlay, Overlay::AckDetails(m) if m.selected == 0));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::End)));
    assert!(matches!(state.overlay, Overlay::AckDetails(m) if m.selected == 1));

    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(10, 4, 56, 16);
    state.layout.set(regions);
    let _ = reduce(&mut state, mouse(MouseEventKind::ScrollUp, 20, 8));
    assert!(matches!(state.overlay, Overlay::AckDetails(m) if m.selected == 0));

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    assert!(extract_ack_request_id(&effects, true).is_some());

    let _ = reduce(
        &mut state,
        mouse(MouseEventKind::Down(MouseButton::Left), 0, 0),
    );
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn realtime_acknowledgement_events_update_in_place_without_channel_reload() {
    let (mut state, ch_id, _me_id, bob_id) = seeded_state();
    let post_id = Uuid::from_u128(107);
    let unknown_acker = Uuid::from_u128(555);
    let post = make_ack_post(post_id, ch_id, bob_id, true, Vec::new());
    state.stream.buffer.posts = vec![post.clone()];
    state.open_thread(ch_id, post);

    let payload = json!({
        "acknowledgement": {
            "user_id": unknown_acker,
            "post_id": post_id,
            "acknowledged_at": 1_700_000_010_000_u64
        }
    });
    let add_effects = dispatch_posts_event(
        &mut state,
        EVENT_POST_ACKNOWLEDGEMENT_ADDED,
        payload.clone(),
    );
    assert_eq!(state.stream.buffer.posts[0].acknowledgements().len(), 1);
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.stream.buffer.posts[0].acknowledgements().len()),
        Some(1)
    );
    assert_eq!(add_effects.len(), 1);
    assert!(matches!(
        &add_effects[0],
        Effect::Query(QueryEffect::RefreshUsers { user_ids, .. }) if user_ids == &vec![unknown_acker]
    ));

    let rm_effects = dispatch_posts_event(&mut state, EVENT_POST_ACKNOWLEDGEMENT_REMOVED, payload);
    assert_eq!(rm_effects.len(), 0);
    assert_eq!(state.stream.buffer.posts[0].acknowledgements(), []);
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.stream.buffer.posts[0].acknowledgements().len()),
        Some(0)
    );
}

#[test]
fn realtime_acknowledgement_for_unloaded_post_does_not_fetch_users() {
    let (mut state, _ch_id, _me_id, _bob_id) = seeded_state();
    let payload = json!({
        "acknowledgement": {
            "user_id": Uuid::from_u128(777),
            "post_id": Uuid::from_u128(888),
            "acknowledged_at": 1_700_000_015_000_u64
        }
    });

    let effects = dispatch_posts_event(&mut state, EVENT_POST_ACKNOWLEDGEMENT_ADDED, payload);
    assert_eq!(effects.len(), 0);
}

#[test]
fn realtime_persistent_notification_emits_urgent_notify_without_channel_reload() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _me_id, bob_id) = seeded_state();
    state.terminal_focused = false;
    state.notifications = NotificationConfig {
        mode: NotifyMode::Mentions,
        desktop: true,
        bell: true,
        ..NotificationConfig::default()
    };
    if let Some(entry) = state.channel_entries.first_mut() {
        entry.muted = true;
    }
    let payload = json!({
        "post": {
            "id": Uuid::from_u128(108),
            "channel_id": ch_id,
            "user_id": bob_id,
            "message": "Production outage — please respond",
            "create_at": 1_700_000_020_000_u64,
            "metadata": {
                "priority": { "priority": "urgent", "persistent_notifications": true }
            }
        }
    });

    let effects =
        dispatch_posts_event(&mut state, EVENT_PERSISTENT_NOTIFICATION_TRIGGERED, payload);
    assert_eq!(effects.len(), 1);
    assert!(matches!(
        &effects[0],
        Effect::Session(SessionEffect::Notify {
            title,
            body,
            desktop: true,
            bell: true,
        }) if title.starts_with("[URGENT]") && body.contains("Production outage")
    ));
}
