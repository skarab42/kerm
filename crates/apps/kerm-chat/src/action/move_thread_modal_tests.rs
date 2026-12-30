//! Reducer and interaction tests for `Overlay::MoveThread` (`W`).

use kerm_chat_api::models::{channel::Channel, post::Post, server::Server, user::User};
use kerm_chat_core::loader::{LoadError, LoadErrorKind, LoadErrorReason};
use kerm_tui::{
    KeymapFile, KeymapPreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::layout::Rect;
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, PostAction, PostEffect, QueryEffect, params::MoveThreadParams, reduce,
};
use crate::{
    i18n::TestLocaleGuard,
    keymap::ChatKeymap,
    runtime::format_move_thread_error,
    state::{AppState, BannerKind, FocusPane, LoadStatus, MainView, Overlay},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const fn plain_key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

const fn shift_w() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('W'), Modifiers::SHIFT)
}

fn channel_fixture(
    id: u128,
    kind: &str,
    name: &str,
    delete_at: u64,
) -> Result<Channel, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id), "team_id": Uuid::from_u128(1), "type": kind,
        "display_name": name, "name": name, "delete_at": delete_at
    }))
}

fn post_fixture(
    id: u128,
    ch: Uuid,
    user: Uuid,
    root: Option<Uuid>,
    body: &str,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id), "channel_id": ch, "user_id": user,
        "root_id": root, "message": body, "create_at": 1_700_000_000_000_u64
    }))
}

fn build_state() -> Result<(AppState, Uuid, Uuid, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(kerm_tui::ThemePreset::Kerm);
    let (me_id, peer_id) = (Uuid::from_u128(100), Uuid::from_u128(101));
    let pub_ch = channel_fixture(10, "O", "general", 0)?;
    let target_ch = channel_fixture(11, "O", "engineering", 0)?;
    let priv_ch = channel_fixture(12, "P", "secret-ops", 0)?;
    let dm_ch = channel_fixture(13, "D", "dm-peer", 0)?;
    state.servers = vec![serde_json::from_value::<Server>(json!({
        "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme", "team_id": Uuid::from_u128(1)
    }))?];
    state.me = Some(serde_json::from_value(json!({
        "id": me_id, "user_id": 1, "username": "me", "first_name": "Me", "last_name": "User"
    }))?);
    state.users.insert(
        peer_id,
        serde_json::from_value::<User>(json!({
            "id": peer_id, "user_id": 2, "username": "bob", "first_name": "Bob", "last_name": "Builder"
        }))?,
    );
    let (pub_id, target_id, priv_id) = (pub_ch.id, target_ch.id, priv_ch.id);
    state.channels = vec![pub_ch, target_ch, priv_ch, dm_ch];
    state.active_channel_id = Some(pub_id);
    state.load_status = LoadStatus::Ready;
    state.focus = FocusPane::Messages;
    state.rebuild_sidebar();
    let root = post_fixture(30, pub_id, peer_id, None, "Root thread message")?;
    state.stream.selected_post_id = Some(root.id);
    state.stream.buffer.posts = vec![root];
    Ok((state, pub_id, target_id, priv_id, peer_id))
}

fn expect_move_effect(effects: &[Effect]) -> Result<&MoveThreadParams, Box<dyn std::error::Error>> {
    match effects.first() {
        Some(Effect::Post(PostEffect::MoveThread(params))) => Ok(params),
        other => Err(format!("expected MoveThread effect, got {other:?}").into()),
    }
}

fn assert_blocked(state: &mut AppState, post: &Post, expected_substr: &str) -> TestResult {
    state.stream.buffer.posts = vec![post.clone()];
    state.stream.selected_post_id = Some(post.id);
    state.clear_banner();
    reduce(state, Action::Key(shift_w()));
    assert_eq!(state.overlay, Overlay::None);
    let banner = state.banner.as_ref().ok_or("expected info banner")?;
    assert_eq!(banner.kind, BannerKind::Info);
    assert!(
        banner.text.contains(expected_substr),
        "expected '{expected_substr}' in '{}'",
        banner.text
    );
    Ok(())
}

#[test]
fn opening_move_thread_on_root_and_reply_resolves_root_post_id() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, pub_id, _, _, peer_id) = build_state()?;
    let root = state.stream.buffer.posts[0].clone();

    assert_eq!(reduce(&mut state, Action::Key(shift_w())), Vec::new());
    let Overlay::MoveThread(modal) = &state.overlay else {
        return Err("expected MoveThread overlay on root post".into());
    };
    assert_eq!(modal.root_post_id, root.id);
    assert_eq!(modal.source_channel_id, pub_id);
    assert_eq!(modal.source_channel_label, "#general");
    assert_eq!(modal.preview_body, "Root thread message");

    reduce(&mut state, Action::Key(plain_key(KeyCode::Escape)));
    assert_eq!(state.overlay, Overlay::None);

    let reply = post_fixture(31, pub_id, peer_id, Some(root.id), "Reply inside thread")?;
    state.open_thread(pub_id, root.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts.push(reply.clone());
        thread.stream.selected_post_id = Some(reply.id);
    }
    state.focus = FocusPane::ThreadMessages;

    reduce(&mut state, Action::Key(shift_w()));
    let Overlay::MoveThread(modal) = &state.overlay else {
        return Err("expected MoveThread overlay on thread reply".into());
    };
    assert_eq!(modal.root_post_id, root.id);
    assert_eq!(modal.preview_body, "Root thread message");
    Ok(())
}

#[test]
fn ineligible_post_types_are_blocked_with_info_banner() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, pub_id, _, _, peer_id) = build_state()?;
    for (id, kind, delete_at, expected) in [
        (40, Some("system_ephemeral"), 0_u64, "ephemeral"),
        (41, Some("system_join_channel"), 0_u64, "System messages"),
        (42, None, 1_700_000_001_000_u64, "Deleted messages"),
    ] {
        let post: Post = serde_json::from_value(json!({
            "id": Uuid::from_u128(id), "channel_id": pub_id, "user_id": peer_id,
            "type": kind, "message": "Notice", "create_at": 1_700_000_000_000_u64,
            "delete_at": delete_at
        }))?;
        assert_blocked(&mut state, &post, expected)?;
    }
    Ok(())
}

#[test]
fn dm_archived_and_preview_channels_block_move_thread() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, _, _, peer_id) = build_state()?;

    let dm_id = Uuid::from_u128(13);
    state.active_channel_id = Some(dm_id);
    let dm_post = post_fixture(43, dm_id, peer_id, None, "Hi")?;
    assert_blocked(&mut state, &dm_post, "Direct and group")?;

    let archived = channel_fixture(14, "O", "old-channel", 1_700_000_000_000)?;
    let arch_id = archived.id;
    state.channels.push(archived);
    state.active_channel_id = Some(arch_id);
    let arch_post = post_fixture(44, arch_id, peer_id, None, "Old")?;
    assert_blocked(&mut state, &arch_post, "archived")?;

    let preview_ch = channel_fixture(15, "O", "announcements", 0)?;
    let preview_id = preview_ch.id;
    state.preview_channel = Some(preview_ch);
    state.active_channel_id = Some(preview_id);
    let preview_post = post_fixture(45, preview_id, peer_id, None, "Preview")?;
    assert_blocked(&mut state, &preview_post, "Preview mode")?;
    Ok(())
}

#[test]
fn filter_submit_and_thread_moved_updates_stream_thread_and_refreshes() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, pub_id, _, priv_id, _) = build_state()?;
    let root = state.stream.buffer.posts[0].clone();
    state.open_thread(pub_id, root.clone());
    state.focus = FocusPane::Messages;

    reduce(&mut state, Action::Key(shift_w()));
    reduce(&mut state, Action::Paste("secret".to_owned()));
    let effects = reduce(&mut state, Action::Key(plain_key(KeyCode::Enter)));
    let params = expect_move_effect(&effects)?;
    assert_eq!(params.target_channel_id, priv_id);
    assert_eq!(params.target_label, "🔒 secret-ops");
    let (generation, request_id) = (params.generation, params.request_id);

    let follow_up = reduce(
        &mut state,
        Action::Post(PostAction::ThreadMoved {
            generation,
            request_id,
            root_post_id: root.id,
            source_channel_id: pub_id,
            target_channel_id: priv_id,
            target_label: "🔒 secret-ops".to_owned(),
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(state.thread.is_none() && state.stream.buffer.posts.is_empty());
    let has_reload = follow_up.iter().any(
        |e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == pub_id),
    );
    let has_refresh = follow_up
        .iter()
        .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })));
    assert!(has_reload && has_refresh, "effects={follow_up:?}");
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.kind == BannerKind::Info && b.text.contains("🔒 secret-ops"))
    );
    Ok(())
}

#[test]
fn thread_moved_refreshes_threads_view_when_active() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, pub_id, target_id, _, _) = build_state()?;
    let root_id = state.stream.buffer.posts[0].id;
    state.main_view = MainView::Threads;
    let generation = state.workspace_generation;
    let effects = reduce(
        &mut state,
        Action::Post(PostAction::ThreadMoved {
            generation,
            request_id: 1,
            root_post_id: root_id,
            source_channel_id: pub_id,
            target_channel_id: target_id,
            target_label: "#engineering".to_owned(),
        }),
    );
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadThreadsList(_))))
    );
    Ok(())
}

#[test]
fn move_thread_failed_keeps_modal_open_maps_errors_and_fences_stale() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, _, _, _) = build_state()?;
    reduce(&mut state, Action::Key(shift_w()));
    let effects = reduce(&mut state, Action::Key(plain_key(KeyCode::Enter)));
    let params = expect_move_effect(&effects)?;
    let (generation, request_id) = (params.generation, params.request_id);

    let send_fail = |s: &mut AppState, gen_id: u64, msg: &str| {
        reduce(
            s,
            Action::Post(PostAction::MoveThreadFailed {
                generation: gen_id,
                request_id,
                message: msg.to_owned(),
            }),
        );
    };

    send_fail(&mut state, generation + 99, "Stale");
    assert!(matches!(&state.overlay, Overlay::MoveThread(m) if m.submitting && m.error.is_none()));

    let forbidden = format_move_thread_error(&LoadError::new(
        LoadErrorKind::Forbidden,
        LoadErrorReason::Forbidden(None),
    ));
    let disabled =
        format_move_thread_error(&LoadError::other(LoadErrorReason::NotImplemented(None)));
    let generic = format_move_thread_error(&LoadError::other(LoadErrorReason::Network));
    assert!(forbidden.contains("403") && disabled.contains("501") && generic.contains("Unable"));

    send_fail(&mut state, generation, &forbidden);
    assert!(matches!(
        &state.overlay,
        Overlay::MoveThread(m) if !m.submitting && m.error.as_deref() == Some(forbidden.as_str())
    ));

    reduce(&mut state, Action::Key(plain_key(KeyCode::Escape)));
    send_fail(&mut state, generation, &disabled);
    assert_eq!(
        state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
        Some((BannerKind::Error, disabled.as_str()))
    );
    Ok(())
}

#[test]
fn mouse_wheel_and_click_operate_move_thread_list() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, target_id, priv_id, _) = build_state()?;
    reduce(&mut state, Action::Key(shift_w()));
    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(10, 4, 64, 18);
    regions.overlay_list = Rect::new(12, 9, 60, 8);
    regions.overlay_list_offset = 0;
    state.layout.set(regions);

    reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 20,
            row: 10,
            modifiers: Modifiers::NONE,
        }),
    );
    assert!(matches!(&state.overlay, Overlay::MoveThread(m) if m.selected == 1));

    let effects = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 20,
            row: 9,
            modifiers: Modifiers::NONE,
        }),
    );
    let params = expect_move_effect(&effects)?;
    assert!(params.target_channel_id == target_id || params.target_channel_id == priv_id);
    Ok(())
}

#[test]
fn move_thread_respects_custom_dismiss_and_ignores_unbound_escape() -> TestResult {
    let (mut state, _, _, _, _) = build_state()?;
    let custom = KeymapFile::parse_toml(
        "[common.global]\ndismiss = [\"Ctrl+Q\"]\n[common.nav]\ncancel = []\n",
    );
    state.keymap = ChatKeymap::load(KeymapPreset::Default, &custom);

    reduce(&mut state, Action::Key(shift_w()));
    assert!(matches!(state.overlay, Overlay::MoveThread(_)));

    // Unbound Escape must not dismiss the modal.
    reduce(&mut state, Action::Key(plain_key(KeyCode::Escape)));
    assert!(matches!(state.overlay, Overlay::MoveThread(_)));

    // Custom `[common.global] dismiss` dismisses the modal, including while submitting.
    if let Overlay::MoveThread(m) = &mut state.overlay {
        m.submitting = true;
    }
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('q'), Modifiers::CONTROL)),
    );
    assert_eq!(state.overlay, Overlay::None);

    // When `[common.global] dismiss` is unbound, `[common.nav] cancel` still dismisses.
    let nav_cancel = KeymapFile::parse_toml(
        "[common.global]\ndismiss = []\n[common.nav]\ncancel = [\"Ctrl+G\"]\n",
    );
    state.keymap = ChatKeymap::load(KeymapPreset::Default, &nav_cancel);
    reduce(&mut state, Action::Key(shift_w()));
    reduce(&mut state, Action::Key(plain_key(KeyCode::Escape)));
    assert!(matches!(state.overlay, Overlay::MoveThread(_)));
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('g'), Modifiers::CONTROL)),
    );
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn move_thread_routes_paging_and_jump_through_common_nav() -> TestResult {
    let (mut state, _, _, _, _) = build_state()?;
    state.apply_keymap(KeymapPreset::Vim);
    reduce(&mut state, Action::Key(shift_w()));
    assert!(matches!(&state.overlay, Overlay::MoveThread(m) if m.selected == 0));

    // In Vim preset, Ctrl+D (`HalfPageDown`) advances selection and Ctrl+U (`HalfPageUp`) pages
    // back up when `query` is empty.
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('d'), Modifiers::CONTROL)),
    );
    assert!(matches!(&state.overlay, Overlay::MoveThread(m) if m.selected == 1));
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('u'), Modifiers::CONTROL)),
    );
    assert!(matches!(&state.overlay, Overlay::MoveThread(m) if m.selected == 0));
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('d'), Modifiers::CONTROL)),
    );
    assert!(matches!(&state.overlay, Overlay::MoveThread(m) if m.selected == 1));

    // Custom `[common.nav]` jump_top (`F6`) and jump_bottom (`F7`) override hardcoded Home/End.
    let custom =
        KeymapFile::parse_toml("[common.nav]\njump_top = [\"F6\"]\njump_bottom = [\"F7\"]\n");
    state.keymap = ChatKeymap::load(KeymapPreset::Default, &custom);
    reduce(&mut state, Action::Key(plain_key(KeyCode::Home)));
    assert!(matches!(&state.overlay, Overlay::MoveThread(m) if m.selected == 1));
    reduce(&mut state, Action::Key(plain_key(KeyCode::Function(6))));
    assert!(matches!(&state.overlay, Overlay::MoveThread(m) if m.selected == 0));
    reduce(&mut state, Action::Key(plain_key(KeyCode::Function(7))));
    assert!(matches!(&state.overlay, Overlay::MoveThread(m) if m.selected == 1));
    Ok(())
}
