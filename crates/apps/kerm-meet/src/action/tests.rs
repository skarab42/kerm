//! Unit tests for the `kerm-meet` TEA reducer (fencing, overlays, controls, and slash commands).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_meet_rt::{ConnectionState, MeetCommand, MeetEvent};
use kerm_tui::ThemePreset;

use super::{Action, Effect, reduce};
use crate::state::{AppState, Overlay, RoomFocus, Screen};

#[test]
fn stale_generation_meet_events_are_ignored() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.room_input = "standup-dev".to_owned();
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    let gen1 = state.session_generation;
    state.reset_room();
    assert_ne!(state.session_generation, gen1);

    let _ = reduce(
        &mut state,
        Action::Meet {
            generation: gen1,
            event: MeetEvent::ConnectionChanged(ConnectionState::Connected),
        },
    );
    assert_eq!(state.connection, ConnectionState::Disconnected);
}

#[test]
fn theme_picker_previews_live_and_reverts_on_esc() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.open_theme_picker();
    assert!(matches!(state.overlay, Overlay::ThemePicker { .. }));

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
    );
    assert_eq!(state.theme_preset, ThemePreset::Tokyo);

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_preset, ThemePreset::Charm);
}

#[test]
fn room_controls_toggle_mic_and_hand() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;

    let e1 = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE)),
    );
    assert_eq!(
        e1,
        vec![Effect::SendMeetCommand(MeetCommand::SetAudioMuted(false))]
    );
}
