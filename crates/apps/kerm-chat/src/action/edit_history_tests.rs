//! Reducer and interaction tests for `Overlay::EditHistory` (`E`).

use kerm_chat_api::models::{channel::Channel, post::Post, server::Server};
use kerm_chat_core::{
    edit_history::PostRevision,
    loader::{LoadError, LoadErrorKind, LoadErrorReason},
};
use kerm_tui::{
    KeymapFile, KeymapPreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::layout::Rect;
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, PostAction, PostEffect, QueryEffect,
    params::{LoadPostEditHistoryParams, RestorePostVersionParams},
    reduce,
};
use crate::{
    i18n::TestLocaleGuard,
    keymap::ChatKeymap,
    runtime::format_edit_history_restore_error,
    state::{
        AppState, BannerKind, EditHistoryModalState, EditHistoryPreviewMode, FocusPane, LoadStatus,
        Overlay,
    },
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const fn plain_key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

const fn shift_e() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('E'), Modifiers::SHIFT)
}

fn post_fixture(
    id: u128,
    ch: Uuid,
    msg: &str,
    (edit_at, delete_at): (Option<u64>, Option<u64>),
    post_type: &str,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": ch,
        "user_id": Uuid::from_u128(100),
        "message": msg,
        "create_at": 1_700_000_000_000_u64,
        "edit_at": edit_at,
        "delete_at": delete_at,
        "type": post_type,
    }))
}

fn revision(
    id: u128,
    ch: Uuid,
    (version_number, is_current, timestamp_ms): (usize, bool, u64),
    msg: &str,
) -> Result<PostRevision, serde_json::Error> {
    let post = post_fixture(id, ch, msg, (Some(timestamp_ms), None), "")?;
    Ok(PostRevision {
        id: post.id,
        version_number,
        is_current,
        timestamp_ms,
        message: msg.to_owned(),
        post,
    })
}

fn sample_revisions(ch_id: Uuid) -> Result<Vec<PostRevision>, serde_json::Error> {
    Ok(vec![
        revision(30, ch_id, (2, true, 1_700_000_060_000), "v2 body")?,
        revision(29, ch_id, (1, false, 1_700_000_000_000), "v1 body")?,
    ])
}

fn build_state(post: Post) -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(kerm_tui::ThemePreset::Kerm);
    let ch: Channel = serde_json::from_value(json!({
        "id": Uuid::from_u128(10), "team_id": Uuid::from_u128(1), "type": "O",
        "display_name": "general", "name": "general", "delete_at": 0
    }))?;
    let (ch_id, post_id) = (ch.id, post.id);
    state.servers = vec![serde_json::from_value::<Server>(json!({
        "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme", "team_id": Uuid::from_u128(1)
    }))?];
    state.me = Some(serde_json::from_value(json!({
        "id": Uuid::from_u128(100), "user_id": 1, "username": "me", "first_name": "Me", "last_name": "User"
    }))?);
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.focus = FocusPane::Messages;
    state.rebuild_sidebar();
    state.stream.selected_post_id = Some(post_id);
    state.stream.buffer.posts.push(post);
    Ok((state, ch_id, post_id))
}

fn open_and_load_modal(
    state: &mut AppState,
    ch_id: Uuid,
    post_id: Uuid,
) -> Result<u64, Box<dyn std::error::Error>> {
    let _ = reduce(state, Action::Key(shift_e()));
    let req_id = match &state.overlay {
        Overlay::EditHistory(m) => m.request_id,
        _ => return Err("missing modal".into()),
    };
    let generation = state.workspace_generation;
    let _ = reduce(
        state,
        Action::Post(PostAction::EditHistoryLoaded {
            generation,
            request_id: req_id,
            post_id,
            result: Ok(sample_revisions(ch_id)?),
        }),
    );
    Ok(req_id)
}

fn build_edited_state() -> Result<(AppState, Uuid, Uuid, Post), serde_json::Error> {
    let ch_id = Uuid::from_u128(10);
    let post = post_fixture(30, ch_id, "v2 body", (Some(1_700_000_060_000), None), "")?;
    let (state, ch_id, post_id) = build_state(post.clone())?;
    Ok((state, ch_id, post_id, post))
}

#[test]
fn opening_on_edited_post_opens_modal_and_emits_load_effect() -> TestResult {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, _, post_id, _) = build_edited_state()?;

    let effects = reduce(&mut state, Action::Key(shift_e()));
    let Overlay::EditHistory(modal) = &state.overlay else {
        return Err("expected Overlay::EditHistory".into());
    };
    assert!(modal.loading);
    assert_eq!(modal.post_id, post_id);
    let req_id = modal.request_id;
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadPostEditHistory(LoadPostEditHistoryParams {
            request_id,
            post_id: pid,
            ..
        })) if *request_id == req_id && *pid == post_id
    )));
    Ok(())
}

#[test]
fn opening_on_ineditable_posts_shows_localized_info_notice() -> TestResult {
    let _guard = TestLocaleGuard::set("en");
    let ch_id = Uuid::from_u128(10);
    let cases = [
        (
            post_fixture(31, ch_id, "never edited", (None, None), "")?,
            "This message has no edit history.",
        ),
        (
            post_fixture(32, ch_id, "sys", (Some(10), None), "system_join_channel")?,
            "System messages have no edit history.",
        ),
        (
            post_fixture(33, ch_id, "eph", (Some(10), None), "system_ephemeral")?,
            "Ephemeral messages have no edit history.",
        ),
        (
            post_fixture(34, ch_id, "del", (Some(10), Some(20)), "")?,
            "Deleted messages have no edit history.",
        ),
    ];

    for (post, expected) in cases {
        let (mut state, _, _) = build_state(post)?;
        let effects = reduce(&mut state, Action::Key(shift_e()));
        assert_eq!(effects, []);
        assert_eq!(state.overlay, Overlay::None);
        let banner = state.banner.as_ref().ok_or("expected info banner")?;
        assert_eq!(
            (banner.kind, banner.text.as_str()),
            (BannerKind::Info, expected)
        );
    }
    Ok(())
}

#[test]
fn navigation_diff_full_toggle_and_inline_confirm_cancel() -> TestResult {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, ch_id, post_id, _) = build_edited_state()?;
    let _ = open_and_load_modal(&mut state, ch_id, post_id)?;

    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('r'))));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if !m.confirming_restore));

    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('d'))));
    assert!(matches!(
        &state.overlay,
        Overlay::EditHistory(m) if m.preview_mode == EditHistoryPreviewMode::Full
    ));
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('d'))));
    assert!(matches!(
        &state.overlay,
        Overlay::EditHistory(m) if m.preview_mode == EditHistoryPreviewMode::Diff
    ));

    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Down)));
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('r'))));
    assert!(
        matches!(&state.overlay, Overlay::EditHistory(m) if m.confirming_restore && m.selected == 1)
    );

    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Escape)));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if !m.confirming_restore));

    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Escape)));
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn restore_confirm_emits_effect_updates_streams_and_shows_toast() -> TestResult {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, ch_id, post_id, post) = build_edited_state()?;
    let _ = state.open_thread(ch_id, post);
    state.focus = FocusPane::ThreadMessages;
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = Some(post_id);
    }

    let req_id = open_and_load_modal(&mut state, ch_id, post_id)?;
    let generation = state.workspace_generation;
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Down)));
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Enter)));
    let effects = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('y'))));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::RestorePostVersion(RestorePostVersionParams {
            request_id, post_id: pid, version_id, version_number: 1, ..
        })) if *request_id == req_id && *pid == post_id && *version_id == Uuid::from_u128(29)
    )));

    let outdated = PostAction::EditHistoryLoaded {
        generation,
        request_id: req_id + 99,
        post_id,
        result: Err("stale".to_owned()),
    };
    let _ = reduce(&mut state, Action::Post(outdated));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if m.restoring && m.error.is_none()));

    let restored = post_fixture(30, ch_id, "v1 body", (Some(1_700_000_120_000), None), "")?;
    let done = PostAction::VersionRestored {
        generation,
        request_id: req_id,
        post_id,
        version_number: 1,
        result: Ok(Box::new(restored)),
    };
    let _ = reduce(&mut state, Action::Post(done));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.stream.buffer.posts[0].message, "v1 body");
    let thread_msg = state
        .thread
        .as_deref()
        .and_then(|t| t.stream.buffer.posts.first())
        .map(|p| p.message.as_str());
    assert_eq!(thread_msg, Some("v1 body"));
    assert_eq!(
        state.banner.as_ref().map(|b| b.text.as_str()),
        Some("Message restored to version v1.")
    );
    Ok(())
}

#[test]
fn restore_403_keeps_modal_open_with_inline_error() -> TestResult {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, ch_id, post_id, _) = build_edited_state()?;

    let mut modal = EditHistoryModalState::loading(7, post_id, ch_id);
    modal.loading = false;
    modal.restoring = true;
    modal.revisions = sample_revisions(ch_id)?;
    modal.selected = 1;
    state.open_overlay(Overlay::EditHistory(Box::new(modal)));

    let forbidden = format_edit_history_restore_error(&LoadError::new(
        LoadErrorKind::Forbidden,
        LoadErrorReason::Forbidden(None),
    ));
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Post(PostAction::VersionRestored {
            generation,
            request_id: 7,
            post_id,
            version_number: 1,
            result: Err(forbidden.clone()),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::EditHistory(m) if !m.restoring && m.error.as_deref() == Some(forbidden.as_str())
    ));

    // Dismissing the modal early still surfaces restore errors as an error banner.
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Escape)));
    let _ = reduce(
        &mut state,
        Action::Post(PostAction::VersionRestored {
            generation,
            request_id: 7,
            post_id,
            version_number: 1,
            result: Err(forbidden.clone()),
        }),
    );
    assert_eq!(
        state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
        Some((BannerKind::Error, forbidden.as_str()))
    );
    Ok(())
}

#[test]
fn mouse_click_selects_revision_and_wheel_routes_to_list_or_preview() -> TestResult {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, ch_id, post_id, _) = build_edited_state()?;
    let _ = open_and_load_modal(&mut state, ch_id, post_id)?;

    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(5, 2, 80, 20);
    regions.overlay_list = Rect::new(6, 4, 24, 14);
    regions.overlay_preview = Rect::new(32, 4, 50, 14);
    regions.overlay_max_scroll = 10;
    state.layout.set(regions);

    let mouse = |kind, column, row| {
        Action::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: Modifiers::NONE,
        })
    };
    let _ = reduce(
        &mut state,
        mouse(MouseEventKind::Down(MouseButton::Left), 8, 5),
    );
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if m.selected == 1));

    let _ = reduce(&mut state, mouse(MouseEventKind::ScrollDown, 40, 8));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if m.preview_scroll == 3));

    let _ = reduce(&mut state, mouse(MouseEventKind::ScrollUp, 8, 5));
    assert!(matches!(
        &state.overlay,
        Overlay::EditHistory(m) if m.selected == 0 && m.preview_scroll == 0
    ));
    Ok(())
}

#[test]
fn edit_history_respects_custom_dismiss_and_nav_cancel_in_browse_confirm_and_restoring()
-> TestResult {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, ch_id, post_id, _) = build_edited_state()?;
    let custom = KeymapFile::parse_toml(
        "[common.global]\ndismiss = [\"Ctrl+Q\"]\n[common.nav]\ncancel = []\n",
    );
    state.keymap = ChatKeymap::load(KeymapPreset::Default, &custom);
    let _ = open_and_load_modal(&mut state, ch_id, post_id)?;
    let dismiss = KeyEvent::new(KeyCode::Char('q'), Modifiers::CONTROL);

    // Move to restorable revision and enter inline restore confirmation.
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Down)));
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('r'))));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if m.confirming_restore));

    // Unbound Escape must not cancel confirmation or dismiss the modal.
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Escape)));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if m.confirming_restore));

    // Custom `[common.global] dismiss` backs out of confirmation to browsing first.
    let _ = reduce(&mut state, Action::Key(dismiss));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if !m.confirming_restore));

    // Unbound Escape still does not dismiss while browsing.
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Escape)));
    assert!(matches!(state.overlay, Overlay::EditHistory(_)));

    // Second custom `[common.global] dismiss` closes the modal.
    let _ = reduce(&mut state, Action::Key(dismiss));
    assert_eq!(state.overlay, Overlay::None);

    // When `[common.global] dismiss` is unbound, `[common.nav] cancel` works in confirm,
    // browse, and restoring states (while unbound Escape is ignored).
    let nav_cancel =
        KeymapFile::parse_toml("[common.global]\ndismiss = []\n[common.nav]\ncancel = [\"q\"]\n");
    state.keymap = ChatKeymap::load(KeymapPreset::Default, &nav_cancel);
    let _ = open_and_load_modal(&mut state, ch_id, post_id)?;
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Down)));
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('r'))));
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Escape)));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if m.confirming_restore));

    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('q'))));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if !m.confirming_restore));

    if let Overlay::EditHistory(m) = &mut state.overlay {
        m.restoring = true;
    }
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Escape)));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if m.restoring));
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('q'))));
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn edit_history_aborted_vim_chord_does_not_trigger_restore_or_confirm() -> TestResult {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, ch_id, post_id, _) = build_edited_state()?;
    state.apply_keymap(KeymapPreset::Vim);
    let _ = open_and_load_modal(&mut state, ch_id, post_id)?;
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('j'))));

    // `g` then `r` while browsing aborts `g g` without entering inline restore confirmation.
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('r'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if !m.confirming_restore));

    // Enter inline restore confirm, then `g` + `y` aborts `g g` without confirming restore.
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('r'))));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if m.confirming_restore));
    let _ = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    let fx = reduce(&mut state, Action::Key(plain_key(KeyCode::Char('y'))));
    assert_eq!(fx, Vec::new());
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(
        matches!(&state.overlay, Overlay::EditHistory(m) if m.confirming_restore && !m.restoring)
    );
    Ok(())
}
