//! Deterministic `TestBackend` render tests for `Overlay::RemindersModal` (`/reminders`).

use kerm_chat_api::models::{channel::Channel, post::Post, user::User};
use kerm_chat_core::reminders::ReminderEntry;
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;
use uuid::Uuid;

use super::draw;
use crate::{
    i18n::TestLocaleGuard,
    state::{AppState, Overlay, RemindersModalState},
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn render_text(state: &AppState, width: u16, height: u16) -> TestResult<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| draw(frame, state))?;
    let buf = terminal.backend().buffer();
    Ok((0..height)
        .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n"))
}

fn populated_state() -> Result<AppState, serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Charm);
    let ch_id = Uuid::from_u128(10);
    let author_id = Uuid::from_u128(20);
    let channel: Channel = serde_json::from_value(json!({
        "id": ch_id, "team_id": Uuid::from_u128(1), "type": "O", "display_name": "General", "name": "general"
    }))?;
    let user: User = serde_json::from_value(json!({
        "id": author_id, "username": "alice", "first_name": "Alice", "last_name": "Smith"
    }))?;
    let post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(30),
        "channel_id": ch_id,
        "user_id": author_id,
        "message": "Deploy **v0.2** before noon",
        "create_at": 1_700_000_000_000_u64
    }))?;
    state.channels = vec![channel];
    state.users.insert(author_id, user);

    let deleting_id = Uuid::from_u128(101);
    state.open_overlay(Overlay::RemindersModal(Box::new(RemindersModalState {
        loading: false,
        entries: vec![
            ReminderEntry {
                id: deleting_id,
                post_id: post.id,
                planned_at_ms: Some(1_797_757_200_000),
                planned_at_raw: "2026-12-20T09:00:00Z".to_owned(),
                post: Some(post),
            },
            ReminderEntry {
                id: Uuid::from_u128(102),
                post_id: Uuid::from_u128(31),
                planned_at_ms: None,
                planned_at_raw: "2026-12-21T10:00:00Z".to_owned(),
                post: None,
            },
        ],
        selected: 0,
        deleting_id: Some(deleting_id),
        error: None,
    })));
    Ok(state)
}

#[test]
fn reminders_modal_renders_loading_empty_and_error_states_at_80x24_and_120x36() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Charm);

    state.open_overlay(Overlay::RemindersModal(Box::new(
        RemindersModalState::loading(),
    )));
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_text(&state, w, h)?;
        assert!(out.contains("Reminders") && out.contains("Loading reminders"));
    }

    state.open_overlay(Overlay::RemindersModal(Box::new(RemindersModalState {
        loading: false,
        entries: Vec::new(),
        selected: 0,
        deleting_id: None,
        error: None,
    })));
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_text(&state, w, h)?;
        assert!(out.contains("No active reminders") && out.contains("[m]"));
    }

    state.open_overlay(Overlay::RemindersModal(Box::new(RemindersModalState {
        loading: false,
        entries: Vec::new(),
        selected: 0,
        deleting_id: None,
        error: Some("Server returned HTTP 500.".to_owned()),
    })));
    assert!(render_text(&state, 80, 24)?.contains("Server returned HTTP 500."));
    Ok(())
}

#[test]
fn reminders_modal_renders_populated_rows_unavailable_post_and_deleting_spinner() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let state = populated_state()?;

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_text(&state, w, h)?;
        for expected in [
            "Reminders (2)",
            "#General",
            "alice",
            "Deploy **v0.2** before noon",
            "[Message unavailable]",
            "⠋",
            "[↑/↓] Select",
            "[↵/o] Open",
            "[d] Cancel",
            "[Esc] Close",
        ] {
            assert!(out.contains(expected), "{w}x{h} missing {expected}:\n{out}");
        }
    }
    Ok(())
}

#[test]
fn reminders_modal_french_locale_fits_cleanly_at_80x24() -> TestResult {
    let _locale = TestLocaleGuard::set("fr");
    let mut state = AppState::new(ThemePreset::Charm);
    state.open_overlay(Overlay::RemindersModal(Box::new(RemindersModalState {
        loading: false,
        entries: vec![ReminderEntry {
            id: Uuid::from_u128(105),
            post_id: Uuid::from_u128(35),
            planned_at_ms: None,
            planned_at_raw: "2026-12-21T10:00:00Z".to_owned(),
            post: None,
        }],
        selected: 0,
        deleting_id: None,
        error: None,
    })));

    let out = render_text(&state, 80, 24)?;
    for expected in [
        "Rappels (1)",
        "[Message indisponible]",
        "[↑/↓] Choisir",
        "[↵/o] Ouvrir",
        "[d] Annuler",
        "[Esc] Fermer",
    ] {
        assert!(out.contains(expected), "80x24 missing {expected}:\n{out}");
    }
    Ok(())
}
