//! Reducer and interaction tests for `/reminders` and `Overlay::RemindersModal`.

use std::collections::HashSet;

use kerm_chat_api::models::{channel::Channel, post::Post, server::Server, user::User};
use kerm_chat_core::{
    loader::{LoadError, LoadErrorKind, LoadErrorReason, LoadedReminders},
    reminders::ReminderEntry,
};
use kerm_tui::{
    ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::layout::Rect;
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, PostAction, PostEffect, QueryEffect,
    params::{DeleteReminderParams, LoadRemindersParams},
    reduce,
};
use crate::{
    i18n::TestLocaleGuard,
    state::{AppState, BannerKind, FocusPane, LoadStatus, Overlay, RemindersModalState},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn press(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    reduce(state, Action::Key(KeyEvent::new(code, Modifiers::NONE)))
}

fn press_ctrl(state: &mut AppState, ch: char) -> Vec<Effect> {
    reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Char(ch), Modifiers::CONTROL)),
    )
}

fn make_post(
    id: u128,
    ch_id: Uuid,
    user_id: Uuid,
    root_id: Option<Uuid>,
    message: &str,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": ch_id,
        "user_id": user_id,
        "root_id": root_id,
        "message": message,
        "create_at": 1_700_000_000_000_u64
    }))
}

fn make_entry(id: u128, post_id: u128, ms: i64, post: Option<Post>) -> ReminderEntry {
    ReminderEntry {
        id: Uuid::from_u128(id),
        post_id: Uuid::from_u128(post_id),
        planned_at_ms: Some(ms),
        planned_at_raw: "2026-12-20T09:00:00Z".to_owned(),
        post,
    }
}

fn seeded_state() -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch_id = Uuid::from_u128(10);
    let known_user_id = Uuid::from_u128(20);
    let server: Server = serde_json::from_value(json!({
        "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme", "team_id": Uuid::from_u128(1)
    }))?;
    let channel: Channel = serde_json::from_value(json!({
        "id": ch_id, "team_id": Uuid::from_u128(1), "type": "O", "display_name": "General", "name": "general"
    }))?;
    let user: User = serde_json::from_value(json!({
        "id": known_user_id, "username": "alice", "first_name": "Alice", "last_name": "Smith"
    }))?;
    state.servers = vec![server];
    state.active_server_idx = 0;
    state.channels = vec![channel];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.users.insert(known_user_id, user);
    state.focus = FocusPane::Composer;
    Ok((state, ch_id, known_user_id))
}

fn open_two_entry_modal(
    state: &mut AppState,
    ch_id: Uuid,
    author_id: Uuid,
    selected: usize,
) -> Result<(Uuid, Uuid), serde_json::Error> {
    let p1 = make_post(31, ch_id, author_id, None, "First")?;
    let p2 = make_post(32, ch_id, author_id, None, "Second")?;
    state.open_overlay(Overlay::RemindersModal(Box::new(RemindersModalState {
        loading: false,
        entries: vec![
            make_entry(201, 31, 1_000, Some(p1)),
            make_entry(202, 32, 2_000, Some(p2)),
        ],
        selected,
        deleting_id: None,
        error: None,
    })));
    Ok((Uuid::from_u128(201), Uuid::from_u128(202)))
}

#[test]
fn slash_reminders_opens_loading_modal_from_main_and_thread_composers() -> TestResult {
    let (mut state, ch_id, known_user_id) = seeded_state()?;

    state.replace_composer_text("/reminders");
    let effects = press(&mut state, KeyCode::Enter);
    assert!(matches!(
        &state.overlay,
        Overlay::RemindersModal(modal) if modal.loading && modal.entries.is_empty()
    ));
    assert!(state.needs_tick(), "loading reminders modal must tick");
    assert!(effects.contains(&Effect::Query(QueryEffect::LoadReminders(
        LoadRemindersParams {
            generation: state.workspace_generation,
            subdomain: state.servers[0].name.clone(),
            known_user_ids: HashSet::from([known_user_id]),
        }
    ))));

    let root = make_post(50, ch_id, known_user_id, None, "Thread root")?;
    state.dismiss_overlay();
    state.open_thread(ch_id, root);
    state.focus = FocusPane::ThreadComposer;
    state.replace_thread_composer_text("/reminders");
    let thread_effects = press(&mut state, KeyCode::Enter);
    assert!(matches!(
        &state.overlay,
        Overlay::RemindersModal(modal) if modal.loading
    ));
    assert!(
        thread_effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadReminders(_))))
    );
    Ok(())
}

#[test]
fn reminders_loaded_merges_users_populates_list_and_ignores_stale_generation() -> TestResult {
    let (mut state, ch_id, _) = seeded_state()?;
    let new_author_id = Uuid::from_u128(21);
    let new_author: User = serde_json::from_value(json!({
        "id": new_author_id, "username": "bob", "first_name": "Bob", "last_name": "Jones"
    }))?;
    let post = make_post(30, ch_id, new_author_id, None, "Check deployment")?;
    let entry = make_entry(100, 30, 1_797_757_200_000, Some(post));

    state.open_overlay(Overlay::RemindersModal(Box::new(
        RemindersModalState::loading(),
    )));
    let generation = state.workspace_generation;

    reduce(
        &mut state,
        Action::Post(PostAction::RemindersLoaded {
            generation: generation + 99,
            result: Ok(Box::new(LoadedReminders {
                entries: vec![entry.clone()],
                users: vec![new_author.clone()],
            })),
        }),
    );
    assert!(!state.users.contains_key(&new_author_id));

    reduce(
        &mut state,
        Action::Post(PostAction::RemindersLoaded {
            generation,
            result: Ok(Box::new(LoadedReminders {
                entries: vec![entry],
                users: vec![new_author],
            })),
        }),
    );
    assert!(state.users.contains_key(&new_author_id));
    assert!(matches!(
        &state.overlay,
        Overlay::RemindersModal(m) if !m.loading && m.entries.len() == 1 && m.selected == 0
    ));
    assert!(!state.needs_tick());
    Ok(())
}

#[test]
fn reminders_load_error_sets_inline_error_or_banner_when_closed() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_state()?;
    state.open_overlay(Overlay::RemindersModal(Box::new(
        RemindersModalState::loading(),
    )));

    let generation = state.workspace_generation;
    let err = LoadError::new(LoadErrorKind::Other, LoadErrorReason::Unexpected);
    reduce(
        &mut state,
        Action::Post(PostAction::RemindersLoaded {
            generation,
            result: Err(err.clone()),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::RemindersModal(m) if !m.loading && m.error.is_some()
    ));

    state.dismiss_overlay();
    reduce(
        &mut state,
        Action::Post(PostAction::RemindersLoaded {
            generation,
            result: Err(err),
        }),
    );
    assert!(matches!(&state.banner, Some(b) if b.kind == BannerKind::Error));
    Ok(())
}

#[test]
fn keyboard_navigation_moves_selection_and_dismisses_with_q() -> TestResult {
    let (mut state, ch_id, author_id) = seeded_state()?;
    let ch_post = make_post(31, ch_id, author_id, None, "Channel post")?;
    let reply = make_post(33, ch_id, author_id, Some(Uuid::from_u128(32)), "Reply")?;
    state.open_overlay(Overlay::RemindersModal(Box::new(RemindersModalState {
        loading: false,
        entries: vec![
            make_entry(101, 31, 1_000, Some(ch_post)),
            make_entry(102, 33, 2_000, Some(reply)),
            make_entry(103, 34, 3_000, None),
        ],
        selected: 0,
        deleting_id: None,
        error: None,
    })));

    // Default preset ignores Vim `j`/`q`.
    press(&mut state, KeyCode::Char('j'));
    assert!(matches!(&state.overlay, Overlay::RemindersModal(m) if m.selected == 0));
    press(&mut state, KeyCode::Char('q'));
    assert!(matches!(&state.overlay, Overlay::RemindersModal(_)));

    // Vim preset navigates via `j`/`k`/`Ctrl+n`/`Ctrl+p`/`G`/`Home` and dismisses via `q`.
    state.apply_keymap(kerm_tui::KeymapPreset::Vim);
    press(&mut state, KeyCode::Char('j'));
    assert!(matches!(&state.overlay, Overlay::RemindersModal(m) if m.selected == 1));
    press_ctrl(&mut state, 'n');
    assert!(matches!(&state.overlay, Overlay::RemindersModal(m) if m.selected == 2));
    press_ctrl(&mut state, 'p');
    assert!(matches!(&state.overlay, Overlay::RemindersModal(m) if m.selected == 1));
    press(&mut state, KeyCode::Char('k'));
    assert!(matches!(&state.overlay, Overlay::RemindersModal(m) if m.selected == 0));
    press(&mut state, KeyCode::Char('G'));
    assert!(matches!(&state.overlay, Overlay::RemindersModal(m) if m.selected == 2));
    press(&mut state, KeyCode::Home);
    assert!(matches!(&state.overlay, Overlay::RemindersModal(m) if m.selected == 0));
    press(&mut state, KeyCode::Char('q'));
    assert!(matches!(state.overlay, Overlay::None));
    Ok(())
}

#[test]
fn jump_opens_channel_or_thread_post_and_handles_unavailable_post() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, ch_id, author_id) = seeded_state()?;
    let ch_post = make_post(31, ch_id, author_id, None, "Channel post")?;
    let reply = make_post(33, ch_id, author_id, Some(Uuid::from_u128(32)), "Reply")?;
    let modal = RemindersModalState {
        loading: false,
        entries: vec![
            make_entry(101, 31, 1_000, Some(ch_post)),
            make_entry(102, 33, 2_000, Some(reply)),
            make_entry(103, 34, 3_000, None),
        ],
        selected: 2,
        deleting_id: None,
        error: None,
    };
    state.open_overlay(Overlay::RemindersModal(Box::new(modal.clone())));

    assert_eq!(press(&mut state, KeyCode::Enter), []);
    assert!(matches!(&state.overlay, Overlay::RemindersModal(_)));
    assert!(matches!(
        &state.banner,
        Some(b) if b.kind == BannerKind::Info && b.text.contains("no longer available")
    ));

    press(&mut state, KeyCode::Home);
    let ch_effects = press(&mut state, KeyCode::Char('o'));
    assert!(matches!(state.overlay, Overlay::None));
    assert!(
        ch_effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(_))))
    );

    state.open_overlay(Overlay::RemindersModal(Box::new(RemindersModalState {
        selected: 1,
        ..modal
    })));
    let thread_effects = press(&mut state, KeyCode::Enter);
    assert!(matches!(state.overlay, Overlay::None));
    assert!(state.thread.is_some());
    assert!(
        thread_effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadPostThread(_))))
    );
    Ok(())
}

#[test]
fn delete_cancels_reminder_guards_duplicates_and_handles_error_or_ok() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, ch_id, author_id) = seeded_state()?;
    let (rem1, rem2) = open_two_entry_modal(&mut state, ch_id, author_id, 1)?;
    let generation = state.workspace_generation;

    let effects = press(&mut state, KeyCode::Char('d'));
    assert_eq!(
        effects,
        vec![Effect::Post(PostEffect::DeleteReminder(
            DeleteReminderParams {
                generation,
                subdomain: state.servers[0].name.clone(),
                reminder_id: rem2,
            }
        ))]
    );
    assert!(state.needs_tick());
    assert_eq!(press(&mut state, KeyCode::Delete), []);

    let err = LoadError::new(LoadErrorKind::Other, LoadErrorReason::Unexpected);
    reduce(
        &mut state,
        Action::Post(PostAction::ReminderDeleted {
            generation,
            reminder_id: rem2,
            result: Err(err),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::RemindersModal(m) if m.entries.len() == 2 && m.deleting_id.is_none() && m.error.is_some()
    ));

    assert_eq!(press(&mut state, KeyCode::Delete).len(), 1);
    reduce(
        &mut state,
        Action::Post(PostAction::ReminderDeleted {
            generation,
            reminder_id: rem2,
            result: Ok(()),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::RemindersModal(m) if m.entries.len() == 1 && m.entries[0].id == rem1 && m.selected == 0
    ));
    assert!(matches!(
        &state.banner,
        Some(b) if b.kind == BannerKind::Info && b.text.contains("Reminder canceled")
    ));
    Ok(())
}

#[test]
fn mouse_wheel_row_click_and_outside_click_work() -> TestResult {
    let (mut state, ch_id, author_id) = seeded_state()?;
    let _ = open_two_entry_modal(&mut state, ch_id, author_id, 0)?;
    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(2, 2, 76, 20);
    regions.overlay_list = Rect::new(4, 4, 72, 4);
    regions.overlay_list_offset = 0;
    state.layout.set(regions);

    let mouse = |kind, column, row| {
        Action::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: Modifiers::NONE,
        })
    };
    reduce(&mut state, mouse(MouseEventKind::ScrollDown, 10, 5));
    assert!(matches!(&state.overlay, Overlay::RemindersModal(m) if m.selected == 1));

    let effects = reduce(
        &mut state,
        mouse(MouseEventKind::Down(MouseButton::Left), 10, 4),
    );
    assert!(matches!(state.overlay, Overlay::None));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(_))))
    );

    state.open_overlay(Overlay::RemindersModal(Box::new(
        RemindersModalState::loading(),
    )));
    state.layout.set(regions);
    reduce(
        &mut state,
        mouse(MouseEventKind::Down(MouseButton::Left), 0, 0),
    );
    assert!(matches!(state.overlay, Overlay::None));
    Ok(())
}
