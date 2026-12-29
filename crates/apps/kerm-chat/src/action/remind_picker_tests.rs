//! Reducer tests for `Overlay::RemindPicker` (`m` on channel/thread posts).

use kerm_chat_api::{
    ReminderPreset, ReminderTarget,
    models::{post::Post, server::Server, user::User},
};
use kerm_chat_core::loader::{LoadError, LoadErrorKind, LoadErrorReason};
use kerm_tui::{
    ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::layout::Rect;
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, PostAction, PostEffect, WorkspaceAction, WorkspaceSnapshot,
    params::SetPostReminderParams, reduce,
};
use crate::{
    i18n::TestLocaleGuard,
    state::{AppState, BannerKind, FocusPane, LoadStatus, Overlay, RemindPickerFocus},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), Modifiers::CONTROL)
}

fn make_post(
    id: u128,
    ch_id: Uuid,
    user_id: Uuid,
    message: &str,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": ch_id,
        "user_id": user_id,
        "message": message,
        "create_at": 1_700_000_000_000_u64
    }))
}

fn make_ephemeral_post(id: u128, ch_id: Uuid) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(999),
        "message": "Only visible to you",
        "create_at": 1_700_000_000_000_u64,
        "type": "system_ephemeral"
    }))
}

fn seeded_state(reminder_custom_date: bool) -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch_id = Uuid::from_u128(10);
    let author_id = Uuid::from_u128(20);
    let post_id = Uuid::from_u128(30);
    let server: Server = serde_json::from_value(json!({
        "id": Uuid::from_u128(1),
        "name": "acme",
        "display_name": "Acme",
        "team_id": Uuid::from_u128(1)
    }))?;
    let author: User = serde_json::from_value(json!({
        "id": author_id,
        "username": "alice",
        "first_name": "Alice",
        "last_name": "Smith"
    }))?;
    state.servers = vec![server];
    state.active_server_idx = 0;
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.reminder_custom_date = reminder_custom_date;
    state.users.insert(author_id, author);

    let post = make_post(30, ch_id, author_id, "Review\x1b[31m PR #42\nnow")?;
    state.stream.buffer.posts.push(post);
    state.stream.selected_post_id = Some(post_id);
    state.focus = FocusPane::Messages;
    Ok((state, ch_id, post_id))
}

#[test]
fn workspace_snapshot_propagates_reminder_custom_date_flag() -> TestResult {
    let mut state = AppState::new(ThemePreset::Kerm);
    assert!(state.reminder_custom_date);
    assert_eq!(state.max_post_size, kerm_chat_core::DEFAULT_MAX_POST_SIZE);

    let generation = state.workspace_generation;
    let me = serde_json::from_value(json!({
        "id": Uuid::from_u128(1),
        "user_id": 1,
        "username": "me",
        "first_name": "Me",
        "last_name": "User"
    }))?;
    let snapshot = WorkspaceSnapshot {
        reminder_custom_date: false,
        max_post_size: 4_096,
        ..WorkspaceSnapshot::minimal(Vec::new(), me)
    };

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation,
            snapshot: Box::new(snapshot),
        }),
    );
    assert!(!state.reminder_custom_date);
    assert_eq!(state.max_post_size, 4_096);
    Ok(())
}

#[test]
fn remind_key_ignores_ephemeral_post() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = seeded_state(true)?;
    let eph = make_ephemeral_post(31, ch_id)?;
    let eph_id = eph.id;
    state.stream.buffer.posts.push(eph);
    state.stream.selected_post_id = Some(eph_id);

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('m'))));
    assert_eq!(effects, Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        &state.banner,
        Some(banner)
            if banner.kind == BannerKind::Info
                && banner.text == rust_i18n::t!("messages.ephemeral_action_unsupported")
    ));
    Ok(())
}

#[test]
fn open_from_channel_and_thread_stream_sanitizes_preview_and_handles_attachments() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, ch_id, post_id) = seeded_state(true)?;

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('m'))));
    assert_eq!(effects, Vec::new());
    assert!(matches!(
        &state.overlay,
        Overlay::RemindPicker(modal)
            if modal.post_id == post_id
                && modal.preview == "alice: Review PR #42 now"
                && modal.selected_preset == 0
                && modal.focus == RemindPickerFocus::Presets
                && modal.custom_enabled
    ));

    // Default preset ignores 'q' in Presets focus; closes via Esc.
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('q'))));
    assert!(matches!(state.overlay, Overlay::RemindPicker(_)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert_eq!(state.overlay, Overlay::None);

    // Open from ThreadMessages on an attachment-only post
    let root = make_post(40, ch_id, Uuid::from_u128(20), "Root")?;
    let mut reply: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(41),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(20),
        "root_id": root.id,
        "message": "",
        "file_ids": ["file-1"],
        "create_at": 1_700_000_000_001_u64
    }))?;
    reply.metadata = None;
    let reply_id = reply.id;
    let _ = state.open_thread(ch_id, root);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts.push(reply);
        thread.stream.selected_post_id = Some(reply_id);
    }
    state.focus = FocusPane::ThreadMessages;

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('m'))));
    assert!(matches!(
        &state.overlay,
        Overlay::RemindPicker(modal)
            if modal.post_id == reply_id && modal.preview == "alice: [Attachment]"
    ));
    Ok(())
}

#[test]
fn preset_navigation_submit_and_duplicate_guard() -> TestResult {
    let (mut state, _, post_id) = seeded_state(true)?;
    state.apply_keymap(kerm_tui::KeymapPreset::Vim);
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('m'))));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('j'))));
    let _ = reduce(&mut state, Action::Key(ctrl('n')));
    let _ = reduce(&mut state, Action::Key(ctrl('p')));
    assert!(matches!(
        &state.overlay,
        Overlay::RemindPicker(modal) if modal.selected_preset == 2
    ));

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(effects.len(), 1);
    assert!(matches!(
        &effects[0],
        Effect::Post(PostEffect::SetPostReminder(SetPostReminderParams {
            post_id: pid,
            target: ReminderTarget::Preset(ReminderPreset::Hours2),
            ..
        })) if *pid == post_id
    ));
    assert!(matches!(
        &state.overlay,
        Overlay::RemindPicker(modal) if modal.submitting
    ));

    // Duplicate Enter while submitting is ignored
    let dup = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(dup, Vec::new());
    Ok(())
}

#[test]
fn tab_is_disabled_when_custom_enabled_is_false() -> TestResult {
    let (mut state, _, _) = seeded_state(false)?;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('m'))));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::BackTab)));
    assert!(matches!(
        &state.overlay,
        Overlay::RemindPicker(modal)
            if !modal.custom_enabled && modal.focus == RemindPickerFocus::Presets
    ));
    Ok(())
}

#[test]
fn custom_input_parse_error_and_valid_submit() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, post_id) = seeded_state(true)?;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('m'))));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));

    for ch in "nonsense".chars() {
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(ch))));
    }
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(effects, Vec::new());
    assert!(matches!(
        &state.overlay,
        Overlay::RemindPicker(modal)
            if modal.focus == RemindPickerFocus::Custom
                && modal.error.is_some()
                && !modal.submitting
    ));

    for _ in 0.."nonsense".len() {
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Backspace)));
    }
    let _ = reduce(&mut state, Action::Paste("+30m".to_owned()));
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(effects.len(), 1);
    assert!(matches!(
        &effects[0],
        Effect::Post(PostEffect::SetPostReminder(SetPostReminderParams {
            post_id: pid,
            target: ReminderTarget::CustomUnixSecs(secs),
            ..
        })) if *pid == post_id && *secs > 0
    ));
    Ok(())
}

#[test]
fn post_reminder_set_ignores_stale_generation_and_closes_on_success() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, post_id) = seeded_state(true)?;
    let generation = state.workspace_generation;

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('m'))));
    assert!(!state.needs_tick());
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(state.needs_tick());

    // Stale generation is ignored
    let _ = reduce(
        &mut state,
        Action::Post(PostAction::ReminderSet {
            generation: generation + 99,
            post_id,
            target: ReminderTarget::Preset(ReminderPreset::Minutes30),
            result: Ok(()),
        }),
    );
    assert!(matches!(state.overlay, Overlay::RemindPicker(_)));
    assert!(state.needs_tick());
    assert!(state.banner.is_none());

    // Matching generation closes modal and sets info toast
    let _ = reduce(
        &mut state,
        Action::Post(PostAction::ReminderSet {
            generation,
            post_id,
            target: ReminderTarget::Preset(ReminderPreset::Minutes30),
            result: Ok(()),
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(!state.needs_tick());
    assert!(matches!(
        &state.banner,
        Some(banner)
            if banner.kind == BannerKind::Info && banner.text == "Reminder set (In 30 minutes)."
    ));
    Ok(())
}

#[test]
fn post_reminder_set_keeps_modal_open_on_403_and_422_for_custom_target() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, post_id) = seeded_state(true)?;
    let generation = state.workspace_generation;

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('m'))));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    let _ = reduce(&mut state, Action::Paste("+30m".to_owned()));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));

    // 403 Forbidden keeps modal open & preserves input
    let _ = reduce(
        &mut state,
        Action::Post(PostAction::ReminderSet {
            generation,
            post_id,
            target: ReminderTarget::CustomUnixSecs(2_000_000_000),
            result: Err(LoadError::new(
                LoadErrorKind::Forbidden,
                LoadErrorReason::Forbidden(None),
            )),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::RemindPicker(modal)
            if !modal.submitting
                && modal.custom_text() == "+30m"
                && modal.error.as_deref().is_some_and(|e| e.contains("HTTP 403"))
    ));

    // 422 Unprocessable keeps modal open & preserves input
    let _ = reduce(
        &mut state,
        Action::Post(PostAction::ReminderSet {
            generation,
            post_id,
            target: ReminderTarget::CustomUnixSecs(2_000_000_000),
            result: Err(LoadError::other(LoadErrorReason::Unprocessable(Some(
                "invalid target_time".to_owned(),
            )))),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::RemindPicker(modal)
            if !modal.submitting
                && modal.custom_text() == "+30m"
                && modal.error.as_deref().is_some_and(|e| e.contains("HTTP 422"))
    ));
    Ok(())
}

#[test]
fn mouse_click_preset_scroll_and_outside_dismiss() -> TestResult {
    let (mut state, _, post_id) = seeded_state(true)?;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('m'))));

    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(5, 3, 70, 17);
    regions.overlay_list = Rect::new(7, 7, 66, 5);
    regions.overlay_list_offset = 0;
    state.layout.set(regions);

    let _ = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 10,
            row: 8,
            modifiers: Modifiers::NONE,
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::RemindPicker(m) if m.selected_preset == 1
    ));

    let effects = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 10,
            row: 10,
            modifiers: Modifiers::NONE,
        }),
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::Post(PostEffect::SetPostReminder(SetPostReminderParams {
            post_id: pid,
            target: ReminderTarget::Preset(ReminderPreset::Tomorrow),
            ..
        }))] if *pid == post_id
    ));

    let _ = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 0,
            row: 0,
            modifiers: Modifiers::NONE,
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn remind_picker_custom_input_moves_back_to_presets_via_common_nav_move_up() -> TestResult {
    let (mut state, _, _) = seeded_state(true)?;
    state.apply_keymap(kerm_tui::KeymapPreset::Vim);
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('m'))));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    assert!(matches!(
        &state.overlay,
        Overlay::RemindPicker(m) if m.focus == RemindPickerFocus::Custom
    ));

    // In Vim preset, Ctrl+P (`MoveUp`) moves focus from custom input back to presets.
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('p'), Modifiers::CONTROL)),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::RemindPicker(m) if m.focus == RemindPickerFocus::Presets
    ));

    // When `Up` is unbound from `[common.nav] move_up`, pressing `Up` keeps focus in Custom.
    let custom = kerm_tui::KeymapFile::parse_toml("[common.nav]\nmove_up = [\"Ctrl+P\"]\n");
    state.keymap = crate::keymap::ChatKeymap::load(kerm_tui::KeymapPreset::Default, &custom);
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Up)));
    assert!(matches!(
        &state.overlay,
        Overlay::RemindPicker(m) if m.focus == RemindPickerFocus::Custom
    ));
    Ok(())
}
