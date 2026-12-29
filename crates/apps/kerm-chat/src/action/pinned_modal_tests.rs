//! Reducer, keymap, mouse, and realtime tests for `/pins`, `/pinned`, `Alt+p`, and
//! `Overlay::PinnedPosts`.

use std::collections::BTreeMap;

use kerm_chat_api::models::{
    channel::Channel,
    post::{Post, PostList},
    server::Server,
    user::{CurrentUser, User},
};
use kerm_chat_rt::{ConnectionState, EventScope, RealtimeEvent};
use kerm_tui::{
    KeymapPreset, ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::layout::Rect;
use rust_i18n::t;
use serde_json::json;
use uuid::Uuid;

use super::{Action, Effect, PostAction, PostEffect, QueryEffect, reduce};
use crate::{
    keymap::{ChatGlobalAction, ChatKeymap},
    state::{AppState, BannerKind, FocusPane, LoadStatus, Overlay, PinnedModalState},
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const TEAM_ID: Uuid = Uuid::from_u128(300);
const ME_ID: Uuid = Uuid::from_u128(30);
const CH_ID: Uuid = Uuid::from_u128(3);

fn setup_pinned_workspace() -> Result<AppState, serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.servers = vec![serde_json::from_value::<Server>(json!({
        "id": TEAM_ID, "name": "acme", "display_name": "Acme", "team_id": TEAM_ID,
    }))?];
    state.me = Some(serde_json::from_value::<CurrentUser>(json!({
        "id": ME_ID, "user_id": 30, "username": "me"
    }))?);
    state.channels = vec![serde_json::from_value::<Channel>(json!({
        "id": CH_ID, "team_id": TEAM_ID, "type": "O", "display_name": "General", "name": "general",
    }))?];
    state.active_channel_id = Some(CH_ID);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    Ok(state)
}

fn pinned_post(id: Uuid, msg: &str, create_at: u64, root_id: Option<Uuid>) -> Post {
    let mut post = crate::test_helpers::test_post(id, CH_ID, ME_ID, msg);
    post.create_at = create_at;
    post.is_pinned = true;
    post.root_id = root_id;
    post
}

fn post_list_from(posts: Vec<Post>) -> PostList {
    let order = posts.iter().map(|p| p.id).collect();
    let map: BTreeMap<Uuid, Post> = posts.into_iter().map(|p| (p.id, p)).collect();
    PostList {
        order,
        posts: map,
        next_post_id: None,
        prev_post_id: None,
        has_next: false,
        has_limitation: false,
    }
}

fn key(state: &mut AppState, code: KeyCode, mods: Modifiers) -> Vec<Effect> {
    reduce(state, Action::Key(KeyEvent::new(code, mods)))
}

fn submit_slash(state: &mut AppState, cmd: &str) -> Vec<Effect> {
    state.composer.insert_str(cmd);
    state.focus = FocusPane::Composer;
    key(state, KeyCode::Enter, Modifiers::NONE)
}

fn open_populated_modal(state: &mut AppState, posts: Vec<Post>) {
    state.open_overlay(Overlay::PinnedPosts(Box::new(PinnedModalState {
        channel_id: CH_ID,
        channel_label: "#General".to_owned(),
        loading: false,
        posts,
        selected: 0,
        error: None,
        request_id: 1,
    })));
}

#[test]
fn open_pinned_keymap_is_bound_to_alt_p_in_all_presets() {
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        let km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.global.primary_key(ChatGlobalAction::OpenPinned),
            Some("Alt+p".to_owned()),
        );
    }
}

#[test]
fn slash_pins_alias_and_alt_p_open_modal_and_handle_no_channel() -> TestResult {
    let mut state = setup_pinned_workspace()?;
    for cmd in ["/pins", "/pinned"] {
        state.dismiss_overlay();
        let fx = submit_slash(&mut state, cmd);
        assert!(fx.iter().any(|e| matches!(
            e,
            Effect::Query(QueryEffect::LoadPinnedPosts(p)) if p.channel_id == CH_ID
        )));
        assert!(matches!(
            &state.overlay,
            Overlay::PinnedPosts(m) if m.loading && m.channel_label == "#General"
        ));
        assert!(state.needs_tick());
    }

    state.dismiss_overlay();
    let thread_ch = Uuid::from_u128(99);
    let root = crate::test_helpers::test_post(Uuid::from_u128(100), thread_ch, ME_ID, "root");
    state.open_thread(thread_ch, root);
    state.focus = FocusPane::ThreadMessages;
    let fx_thread = key(&mut state, KeyCode::Char('p'), Modifiers::ALT);
    assert!(matches!(
        fx_thread.as_slice(),
        [Effect::Query(QueryEffect::LoadPinnedPosts(p))] if p.channel_id == thread_ch
    ));

    state.dismiss_overlay();
    state.close_thread();
    state.active_channel_id = None;
    let fx_none = key(&mut state, KeyCode::Char('p'), Modifiers::ALT);
    assert_eq!(fx_none, []);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
        Some((BannerKind::Info, t!("pinned.no_channel").as_ref()))
    );
    Ok(())
}

#[test]
fn pinned_loaded_fences_request_id_orders_newest_first_and_merges_authors() -> TestResult {
    let mut state = setup_pinned_workspace()?;
    let author_id = Uuid::from_u128(401);
    let author: User = serde_json::from_value(json!({
        "id": author_id, "username": "alice", "first_name": "Alice", "last_name": "Doe"
    }))?;
    let fx = key(&mut state, KeyCode::Char('p'), Modifiers::ALT);
    let [Effect::Query(QueryEffect::LoadPinnedPosts(params))] = fx.as_slice() else {
        return Err(format!("expected LoadPinnedPosts, got {fx:?}").into());
    };
    let older = pinned_post(Uuid::from_u128(1), "older", 1_000, None);
    let newer = pinned_post(Uuid::from_u128(2), "newer", 2_000, None);

    let _ = reduce(
        &mut state,
        Action::Post(PostAction::PinnedLoaded {
            generation: params.generation,
            request_id: params.request_id + 99,
            channel_id: CH_ID,
            posts: post_list_from(vec![older.clone()]),
            users: Vec::new(),
        }),
    );
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.loading && m.posts.is_empty()));

    let _ = reduce(
        &mut state,
        Action::Post(PostAction::PinnedLoaded {
            generation: params.generation,
            request_id: params.request_id,
            channel_id: CH_ID,
            posts: post_list_from(vec![older.clone(), newer.clone()]),
            users: vec![author],
        }),
    );
    assert!(state.users.contains_key(&author_id));
    assert!(matches!(
        &state.overlay,
        Overlay::PinnedPosts(m)
            if !m.loading && m.posts.len() == 2 && m.posts[0].id == newer.id && m.posts[1].id == older.id
    ));
    Ok(())
}

#[test]
fn pinned_failed_sets_modal_error_only_when_request_id_matches() -> TestResult {
    let mut state = setup_pinned_workspace()?;
    let fx = key(&mut state, KeyCode::Char('p'), Modifiers::ALT);
    let [Effect::Query(QueryEffect::LoadPinnedPosts(p))] = fx.as_slice() else {
        return Err("expected LoadPinnedPosts".into());
    };
    let _ = reduce(
        &mut state,
        Action::Post(PostAction::PinnedFailed(
            p.generation,
            p.request_id + 1,
            CH_ID,
            "stale".to_owned(),
        )),
    );
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.loading && m.error.is_none()));

    let _ = reduce(
        &mut state,
        Action::Post(PostAction::PinnedFailed(
            p.generation,
            p.request_id,
            CH_ID,
            "HTTP 500".to_owned(),
        )),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::PinnedPosts(m) if !m.loading && m.error.as_deref() == Some("HTTP 500")
    ));
    assert_eq!(key(&mut state, KeyCode::Escape, Modifiers::NONE), []);
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn pinned_modal_navigation_and_jump_support_root_and_thread_reply() -> TestResult {
    let mut state = setup_pinned_workspace()?;
    let (root_id, reply_id) = (Uuid::from_u128(501), Uuid::from_u128(502));
    let root = pinned_post(root_id, "root post", 1_000, None);
    let reply = pinned_post(reply_id, "reply post", 2_000, Some(root_id));
    state.stream.buffer.posts.push(root.clone());

    open_populated_modal(&mut state, vec![reply.clone(), root.clone()]);
    // Default preset ignores Vim `j`/`q`, responds to arrows/End/Home.
    let _ = key(&mut state, KeyCode::Char('j'), Modifiers::NONE);
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.selected == 0));
    let _ = key(&mut state, KeyCode::Char('q'), Modifiers::NONE);
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(_)));

    // Vim preset supports `j`/`k`/`Ctrl+n`/`Ctrl+p`/`G`/`g g`/`Home` without `g` shadowing.
    state.apply_keymap(KeymapPreset::Vim);
    for (code, mods, expected) in [
        (KeyCode::Char('j'), Modifiers::NONE, 1),
        (KeyCode::Char('k'), Modifiers::NONE, 0),
        (KeyCode::Char('n'), Modifiers::CONTROL, 1),
        (KeyCode::Char('p'), Modifiers::CONTROL, 0),
        (KeyCode::Char('G'), Modifiers::SHIFT, 1),
        (KeyCode::Home, Modifiers::NONE, 0),
        (KeyCode::Char('G'), Modifiers::SHIFT, 1),
    ] {
        let _ = key(&mut state, code, mods);
        assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.selected == expected));
    }

    // First `g` in Vim enters pending chord state (does NOT jump/dismiss).
    let _ = key(&mut state, KeyCode::Char('g'), Modifiers::NONE);
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.selected == 1));
    assert!(state.keymap.pending_prefix().is_some());
    // Following `g` with `d` aborts the pending chord without unpinning.
    let fx_abort = key(&mut state, KeyCode::Char('d'), Modifiers::NONE);
    assert_eq!(fx_abort, Vec::new());
    assert!(state.keymap.pending_prefix().is_none());
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.posts.len() == 2));
    // Re-pressing `g g` completes `JumpTop`.
    let _ = key(&mut state, KeyCode::Char('g'), Modifiers::NONE);
    assert!(state.keymap.pending_prefix().is_some());
    let _ = key(&mut state, KeyCode::Char('g'), Modifiers::NONE);
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.selected == 0));
    assert!(state.keymap.pending_prefix().is_none());

    let fx_reply = key(&mut state, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.focus, FocusPane::ThreadMessages);
    assert!(fx_reply.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadPostThread(p)) if p.root_post_id == root_id
    )));

    // Default preset still allows bare `g` to jump to the selected pinned post.
    state.apply_keymap(KeymapPreset::Default);
    open_populated_modal(&mut state, vec![reply, root]);
    let _ = key(&mut state, KeyCode::Down, Modifiers::NONE);
    let _ = key(&mut state, KeyCode::Char('g'), Modifiers::NONE);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.focus, FocusPane::Messages);
    assert_eq!(state.stream.selected_post_id, Some(root_id));
    Ok(())
}

#[test]
fn pinned_modal_unpin_and_failure_rollback_restore_buffers_and_refresh_modal() -> TestResult {
    let mut state = setup_pinned_workspace()?;
    let p1 = pinned_post(Uuid::from_u128(601), "first", 2_000, None);
    let p2 = pinned_post(Uuid::from_u128(602), "second", 1_000, None);
    state.stream.buffer.posts.push(p1.clone());
    state.open_thread(CH_ID, p1.clone());
    open_populated_modal(&mut state, vec![p1.clone(), p2.clone()]);

    let fx = key(&mut state, KeyCode::Char('P'), Modifiers::SHIFT);
    let [Effect::Post(PostEffect::SetPostPinned(params))] = fx.as_slice() else {
        return Err(format!("expected SetPostPinned, got {fx:?}").into());
    };
    assert!(!params.pinned && !state.stream.buffer.posts[0].is_pinned);
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.posts.len() == 1));

    let rollback_fx = reduce(
        &mut state,
        Action::Post(PostAction::SetPinnedFailed(
            params.generation,
            params.request_id,
            p1.id,
            "unpin failed".to_owned(),
        )),
    );
    assert!(state.stream.buffer.posts[0].is_pinned);
    assert!(matches!(
        rollback_fx.as_slice(),
        [Effect::Query(QueryEffect::LoadPinnedPosts(p))] if p.channel_id == CH_ID
    ));
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.posts.len() == 2));

    let fx_d = key(&mut state, KeyCode::Char('d'), Modifiers::NONE);
    let fx_del = key(&mut state, KeyCode::Delete, Modifiers::NONE);
    assert!(
        matches!(fx_d.as_slice(), [Effect::Post(PostEffect::SetPostPinned(p))] if p.post_id == p1.id)
    );
    assert!(
        matches!(fx_del.as_slice(), [Effect::Post(PostEffect::SetPostPinned(p))] if p.post_id == p2.id)
    );
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.posts.is_empty()));
    Ok(())
}

fn realtime_post_event(generation: u64, event_name: &str, post: &serde_json::Value) -> Action {
    Action::Realtime {
        generation,
        event: RealtimeEvent::Domain {
            scope: EventScope::Posts,
            channel: None,
            event_name: event_name.to_owned(),
            data: Some(json!({ "post": post.to_string() })),
        },
    }
}

#[test]
fn pinned_modal_live_syncs_realtime_edits_deletes_and_reconnects() -> TestResult {
    let mut state = setup_pinned_workspace()?;
    let p1 = pinned_post(Uuid::from_u128(701), "one", 1_000, None);
    let p2_id = Uuid::from_u128(702);
    open_populated_modal(&mut state, vec![p1.clone()]);
    let generation = state.workspace_generation;

    let edit = json!({
        "id": p2_id, "channel_id": CH_ID, "user_id": ME_ID,
        "message": "two", "create_at": 2_000_u64, "is_pinned": true,
    });
    let _ = reduce(
        &mut state,
        realtime_post_event(generation, "post_edited", &edit),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::PinnedPosts(m) if m.posts.len() == 2 && m.posts[0].id == p2_id
    ));

    let del = json!({ "id": p2_id, "channel_id": CH_ID });
    let _ = reduce(
        &mut state,
        realtime_post_event(generation, "post_deleted", &del),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::PinnedPosts(m) if m.posts.len() == 1 && m.posts[0].id == p1.id
    ));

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
    let fx = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Connection(ConnectionState::Connected),
        },
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadPinnedPosts(p)) if p.channel_id == CH_ID
    )));
    Ok(())
}

#[test]
fn pinned_modal_handles_mouse_wheel_row_click_and_outside_dismiss() -> TestResult {
    let mut state = setup_pinned_workspace()?;
    let p1 = pinned_post(Uuid::from_u128(801), "first", 2_000, None);
    let p2 = pinned_post(Uuid::from_u128(802), "second", 1_000, None);
    state.stream.buffer.posts.push(p1.clone());
    open_populated_modal(&mut state, vec![p1.clone(), p2]);

    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(2, 2, 76, 20);
    regions.overlay_list = Rect::new(3, 3, 74, 4);
    state.layout.set(regions);

    let click = |st: &mut AppState, kind, col, row| {
        reduce(
            st,
            Action::Mouse(MouseEvent {
                kind,
                column: col,
                row,
                modifiers: Modifiers::NONE,
            }),
        )
    };

    let _ = click(&mut state, MouseEventKind::ScrollDown, 10, 5);
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.selected == 1));

    let _ = click(&mut state, MouseEventKind::Down(MouseButton::Left), 5, 3);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.stream.selected_post_id, Some(p1.id));

    open_populated_modal(&mut state, Vec::new());
    let _ = click(&mut state, MouseEventKind::Down(MouseButton::Left), 0, 0);
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}
