//! Unit tests for the `kerm-meet` TEA reducer (fencing, overlays, controls, and slash commands).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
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

#[test]
fn composer_slash_autocomplete_ghost_text_and_esc_dismiss_work() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;

    for ch in "/th".chars() {
        let _ = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE)),
        );
    }
    // `→` accepts inline ghost completion `/theme `
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE)),
    );
    assert_eq!(state.composer_text(), "/theme ");

    // `Tab` cycles theme preset arguments without losing focus
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
    );
    assert_eq!(state.room_focus, RoomFocus::Chat);
    assert_eq!(state.composer_text(), "/theme charm");

    // `Esc` dismisses the completion strip first, then clears the composer on second `Esc`
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
    );
    assert_eq!(
        state.completion_visibility,
        kerm_tui::CompletionVisibility::Dismissed
    );
    assert_eq!(state.composer_text(), "/theme charm");
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
    );
    assert_eq!(state.composer_text(), "");
}

#[test]
fn composer_history_recall_and_ctrl_t_in_room_work() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;

    for ch in "hello room".chars() {
        let _ = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE)),
        );
    }
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    assert_eq!(
        effects,
        vec![Effect::SendMeetCommand(MeetCommand::SendChat(
            "hello room".to_owned()
        ))]
    );

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)),
    );
    assert_eq!(state.composer_text(), "hello room");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL)),
    );
    assert!(matches!(state.overlay, Overlay::ThemePicker(_)));
}

#[test]
fn page_up_clamps_chat_scroll_offset_to_zero_when_unscrollable() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    let mut regions = state.layout.get();
    regions.chat_max_scroll = 0;
    state.layout.set(regions);

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE)),
    );
    assert_eq!(state.chat_scroll_offset, 0);
    assert_eq!(state.unread_below, 0);
}

#[test]
fn mouse_wheel_routes_to_help_overlay_without_scrolling_room_chat() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.overlay = Overlay::Help { scroll: 0 };
    let mut regions = state.layout.get();
    regions.chat_max_scroll = 20;
    regions.help_max_scroll = 5;
    state.layout.set(regions);

    let wheel_down = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 40,
        row: 12,
        modifiers: KeyModifiers::NONE,
    };
    let _ = reduce(&mut state, Action::Mouse(wheel_down));

    assert_eq!(state.chat_scroll_offset, 0);
    assert_eq!(state.overlay, Overlay::Help { scroll: 3 });
}
