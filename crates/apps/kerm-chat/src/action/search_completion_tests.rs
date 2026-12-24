//! Unit tests for search-bar operator autocomplete (`from:`, `in:`, `on:`, `before:`, `after:`,
//! `ext:`) and keyboard precedence inside `Overlay::Search`.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::{channel::Channel, user::User};
use uuid::Uuid;

use super::{Action, reduce};
use crate::state::{AppState, Overlay, SEARCH_DEBOUNCE_TICKS, SearchTab};

fn press(state: &mut AppState, code: KeyCode, mods: KeyModifiers) {
    let _ = reduce(state, Action::Key(KeyEvent::new(code, mods)));
}

fn type_str(state: &mut AppState, text: &str) {
    for ch in text.chars() {
        press(state, KeyCode::Char(ch), KeyModifiers::NONE);
    }
}

fn open_search_with(initial_typed: &str) -> Result<AppState, serde_json::Error> {
    let (mut state, _) = crate::test_helpers::ready_general_state();
    let ops: Channel = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(21),
        "team_id": Uuid::from_u128(1),
        "type": "O",
        "display_name": "Ops Alerts",
        "name": "ops-alerts"
    }))?;
    state.channels.push(ops);
    let users: Vec<User> = serde_json::from_value(serde_json::json!([
        {"id": Uuid::from_u128(11), "username": "alice", "nickname": "Alice Ops"},
        {"id": Uuid::from_u128(12), "username": "bob", "nickname": "Bob Dev"}
    ]))?;
    for user in users {
        state.users.insert(user.id, user);
    }
    state.rebuild_sidebar();
    press(&mut state, KeyCode::Char('f'), KeyModifiers::CONTROL);
    type_str(&mut state, initial_typed);
    Ok(state)
}

fn modal_query(state: &AppState) -> Result<&str, &'static str> {
    match &state.overlay {
        Overlay::Search(modal) => Ok(modal.query()),
        _ => Err("expected Overlay::Search"),
    }
}

fn has_completion(state: &AppState) -> bool {
    matches!(
        &state.overlay,
        Overlay::Search(m) if state.search_operator_completion(m).is_some()
    )
}

#[test]
fn operator_prefix_then_user_completion_cycles_forward_and_backward()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = open_search_with("fr")?;

    press(&mut state, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(modal_query(&state)?, "from:");
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.tab == SearchTab::Search && m.debounce_ticks == 0
    ));

    // Second Tab completes the first workspace user and arms debounce
    press(&mut state, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(modal_query(&state)?, "from:alice ");
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.debounce_ticks == SEARCH_DEBOUNCE_TICKS && m.selected == 0
    ));

    // Third Tab cycles to the next workspace user
    press(&mut state, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(modal_query(&state)?, "from:bob ");

    // Shift+Tab cycles backward to alice
    press(&mut state, KeyCode::BackTab, KeyModifiers::SHIFT);
    assert_eq!(modal_query(&state)?, "from:alice ");
    Ok(())
}

#[test]
fn channel_date_and_extension_operators_complete_deterministically()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = open_search_with("in:ge")?;

    // in: completes channel slug
    press(&mut state, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(modal_query(&state)?, "in:general ");

    // ext: completes file extension
    press(&mut state, KeyCode::Char('u'), KeyModifiers::CONTROL);
    type_str(&mut state, "ext:pd");
    press(&mut state, KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(modal_query(&state)?, "ext:pdf ");

    // on: / before: / after: complete deterministic ISO date (YYYY-MM-DD)
    kerm_tui::with_timezone_override("UTC", || -> Result<(), Box<dyn std::error::Error>> {
        let today = kerm_tui::local_today().to_string();
        for op in ["on:", "before:", "after:"] {
            press(&mut state, KeyCode::Char('u'), KeyModifiers::CONTROL);
            type_str(&mut state, op);
            press(&mut state, KeyCode::Tab, KeyModifiers::NONE);
            assert_eq!(modal_query(&state)?, format!("{op}{today} "));
        }
        Ok(())
    })??;
    Ok(())
}

#[test]
fn esc_dismisses_completion_before_closing_modal_and_editing_reenables_it()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = open_search_with("from:")?;
    assert!(has_completion(&state));

    // First Esc dismisses completion strip without closing Overlay::Search
    press(&mut state, KeyCode::Esc, KeyModifiers::NONE);
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.operator_dismissed));
    assert!(!has_completion(&state));

    // Tab now switches tabs since completion is dismissed
    press(&mut state, KeyCode::Tab, KeyModifiers::NONE);
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Files));
    // Switching tab resets operator_dismissed, so completion is active again on Files tab
    assert!(has_completion(&state));

    // Dismiss again, then verify typing re-enables completion
    press(&mut state, KeyCode::Esc, KeyModifiers::NONE);
    assert!(!has_completion(&state));
    type_str(&mut state, "a");
    assert!(has_completion(&state));

    // Dismiss once, then second Esc closes the modal completely
    press(&mut state, KeyCode::Esc, KeyModifiers::NONE);
    assert!(matches!(&state.overlay, Overlay::Search(_)));
    press(&mut state, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn alt_number_switches_tabs_while_completion_is_active_and_saved_tab_disables_completion()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = open_search_with("from:")?;
    assert!(has_completion(&state));

    // Alt+2 jumps to Files tab even while completion is active
    press(&mut state, KeyCode::Char('2'), KeyModifiers::ALT);
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Files));

    // Alt+3 jumps to Mentions tab and Alt+4 jumps to Saved tab — operator completion is inactive on both
    press(&mut state, KeyCode::Char('3'), KeyModifiers::ALT);
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Mentions));
    assert!(!has_completion(&state));

    press(&mut state, KeyCode::Char('4'), KeyModifiers::ALT);
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Saved));
    assert!(!has_completion(&state));

    // Tab on Saved tab switches back to Search even though input is "from:"
    press(&mut state, KeyCode::Tab, KeyModifiers::NONE);
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Search));
    Ok(())
}
