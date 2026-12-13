//! Deterministic `TestBackend` render tests for `Overlay::DmPicker` and Quick Switcher `New DM`.

use kerm_chat_api::models::user::{PresenceState, User};
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend};
use uuid::Uuid;

use crate::{
    state::{AppState, DmPickerState, LoadStatus, Overlay, QuickSwitcherState},
    ui::draw,
};

fn render_checked_modal(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<String, std::convert::Infallible> {
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| draw(frame, state))?;
    let buf = terminal.backend().buffer();
    let modal = state.layout.get().overlay_modal;
    let right_x = modal.x + modal.width - 1;
    assert_eq!(buf[(right_x, modal.y)].symbol(), "╮");
    assert_eq!(buf[(right_x, modal.y + modal.height - 1)].symbol(), "╯");
    for y in (modal.y + 1)..(modal.y + modal.height - 1) {
        assert_eq!(buf[(right_x, y)].symbol(), "│");
    }
    let text = (0..height)
        .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(text)
}

fn fixture_user(id: Uuid, username: &str, nick: &str) -> User {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "username": username,
        "nickname": nick
    }))
    .unwrap_or_else(|e| unreachable!("{e}"))
}

fn sample_state() -> AppState {
    let mut state = AppState::new(ThemePreset::Charm);
    let (me_id, alice_id, bob_id) = (
        Uuid::from_u128(10),
        Uuid::from_u128(11),
        Uuid::from_u128(12),
    );
    state.load_status = LoadStatus::Ready;
    let me_json = format!(r#"{{"id":"{me_id}","user_id":1,"username":"me"}}"#);
    state.me = Some(serde_json::from_str(&me_json).unwrap_or_else(|e| unreachable!("{e}")));
    let ch_id = Uuid::from_u128(100);
    let team_id = Uuid::from_u128(1);
    let dm_json = format!(
        r#"{{"id":"{ch_id}","team_id":"{team_id}","type":"D","display_name":"","name":"{me_id}__{alice_id}"}}"#
    );
    state.channels = vec![serde_json::from_str(&dm_json).unwrap_or_else(|e| unreachable!("{e}"))];
    state.insert_users([
        fixture_user(alice_id, "alice", "Alice Martin"),
        fixture_user(bob_id, "bob", "\x1b]52;c;ZGF0YQ==\x07Bob Ross"),
    ]);
    state.statuses.insert(alice_id, PresenceState::Online);
    state.statuses.insert(bob_id, PresenceState::Away);
    state.rebuild_sidebar();
    state
}

#[test]
fn dm_picker_renders_loading_and_empty_states_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let mut state = sample_state();
    state.users.clear();

    state.open_overlay(Overlay::DmPicker(Box::new(DmPickerState {
        query: String::new(),
        selected: 0,
        loading: true,
        request_id: 1,
        results: Vec::new(),
        pending_message: None,
    })));
    for (w, h) in [(80, 24), (120, 36)] {
        let rendered = render_checked_modal(&state, w, h)?;
        assert!(
            rendered.contains("Searching users"),
            "missing loading at {w}x{h}"
        );
    }

    state.open_overlay(Overlay::DmPicker(Box::new(DmPickerState {
        query: "zzz".to_owned(),
        selected: 0,
        loading: false,
        request_id: 2,
        results: Vec::new(),
        pending_message: None,
    })));
    for (w, h) in [(80, 24), (120, 36)] {
        let rendered = render_checked_modal(&state, w, h)?;
        assert!(
            rendered.contains("No matching user"),
            "missing empty at {w}x{h}"
        );
    }
    Ok(())
}

#[test]
fn dm_picker_renders_populated_sanitized_rows_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let mut state = sample_state();
    state.open_overlay(Overlay::DmPicker(Box::new(DmPickerState {
        query: String::new(),
        selected: 0,
        loading: false,
        request_id: 3,
        results: Vec::new(),
        pending_message: None,
    })));
    for (w, h) in [(80, 24), (120, 36)] {
        let rendered = render_checked_modal(&state, w, h)?;
        assert!(rendered.contains("Alice"));
        assert!(rendered.contains("Bob"));
        assert!(rendered.contains("New DM"));
        assert!(!rendered.contains('\x1b'));
        assert!(!rendered.contains('\x07'));
    }
    Ok(())
}

#[test]
fn quick_switcher_renders_new_dm_badge_at_80x24_and_120x36() -> Result<(), std::convert::Infallible>
{
    let mut state = sample_state();
    state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState {
        query: "bob".to_owned(),
        selected: 0,
    }));
    for (w, h) in [(80, 24), (120, 36)] {
        let rendered = render_checked_modal(&state, w, h)?;
        assert!(rendered.contains("Bob"));
        assert!(rendered.contains("New DM"));
    }
    Ok(())
}
