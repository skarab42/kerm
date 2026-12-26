//! Unit tests for `kerm_tui::terminal` key normalization and wheel-burst coalescing.

use std::{collections::VecDeque, io, sync::atomic::AtomicBool};

use crossterm::{
    cursor::SetCursorStyle,
    event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
};

use super::{
    ACTIVE_UI_THREAD, MAX_COALESCE_POLLS, MAX_WHEEL_STEPS_PER_FRAME, TerminalEvent,
    TerminalOptions, TerminalSession, apply_steady_cursor_if_requested, drain_wheel_burst,
    map_terminal_event, normalize_altgr_key, reset_cursor_style_if_modified,
    wheel_scroll_direction,
};

fn wheel_event(kind: MouseEventKind) -> MouseEvent {
    MouseEvent {
        kind,
        column: 10,
        row: 5,
        modifiers: KeyModifiers::NONE,
    }
}

#[test]
fn strips_ctrl_alt_from_printable_altgr_characters() {
    let key = KeyEvent::new(
        KeyCode::Char('\\'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    );
    let normalized = normalize_altgr_key(key);
    assert_eq!(normalized.code, KeyCode::Char('\\'));
    assert_eq!(normalized.modifiers, KeyModifiers::NONE);
}

#[test]
fn preserves_plain_ctrl_shortcuts() {
    let key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    let normalized = normalize_altgr_key(key);
    assert_eq!(normalized.modifiers, KeyModifiers::CONTROL);
}

#[test]
fn drain_wheel_burst_merges_same_direction_skips_ignored_and_returns_next_event() {
    let scroll_up = wheel_event(MouseEventKind::ScrollUp);
    let next_key = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
    let mut queue = VecDeque::from([
        TerminalEvent::Ignore,
        TerminalEvent::Mouse(scroll_up),
        TerminalEvent::Mouse(scroll_up),
        TerminalEvent::Key(next_key),
    ]);

    let mut applied = 0;
    let leftover = drain_wheel_burst(
        MouseEventKind::ScrollUp,
        || queue.pop_front(),
        |_| applied += 1,
    );

    assert_eq!(applied, 2);
    assert_eq!(leftover, Some(TerminalEvent::Key(next_key)));
    assert_eq!(queue, VecDeque::new());
}

#[test]
fn drain_wheel_burst_caps_steps_per_frame() {
    let scroll_up = wheel_event(MouseEventKind::ScrollUp);
    let mut queue = VecDeque::from(vec![TerminalEvent::Mouse(scroll_up); 10]);

    let mut applied = 0;
    let leftover = drain_wheel_burst(
        MouseEventKind::ScrollUp,
        || queue.pop_front(),
        |_| applied += 1,
    );

    assert_eq!(applied, MAX_WHEEL_STEPS_PER_FRAME);
    assert!(leftover.is_none());
    assert_eq!(queue.len(), 10 - MAX_WHEEL_STEPS_PER_FRAME);
}

#[test]
fn drain_wheel_burst_stops_on_opposite_wheel_direction() {
    let scroll_up = wheel_event(MouseEventKind::ScrollUp);
    let scroll_down = wheel_event(MouseEventKind::ScrollDown);
    let mut queue = VecDeque::from([
        TerminalEvent::Mouse(scroll_up),
        TerminalEvent::Mouse(scroll_down),
        TerminalEvent::Mouse(scroll_up),
    ]);

    let mut applied = 0;
    let leftover = drain_wheel_burst(
        MouseEventKind::ScrollUp,
        || queue.pop_front(),
        |_| applied += 1,
    );

    assert_eq!(applied, 1);
    assert_eq!(leftover, Some(TerminalEvent::Mouse(scroll_down)));
    assert_eq!(queue.len(), 1);
}

#[test]
fn drain_wheel_burst_caps_ignored_polls() {
    let mut polls = 0;
    let mut applied = 0;
    let leftover = drain_wheel_burst(
        MouseEventKind::ScrollDown,
        || {
            polls += 1;
            Some(TerminalEvent::Ignore)
        },
        |_| applied += 1,
    );

    assert_eq!(polls, MAX_COALESCE_POLLS);
    assert_eq!(applied, 0);
    assert!(leftover.is_none());
}

#[test]
fn wheel_scroll_direction_recognizes_vertical_and_horizontal_scroll() {
    for kind in [
        MouseEventKind::ScrollUp,
        MouseEventKind::ScrollDown,
        MouseEventKind::ScrollLeft,
        MouseEventKind::ScrollRight,
    ] {
        assert_eq!(wheel_scroll_direction(kind), Some(kind));
    }
    assert_eq!(
        wheel_scroll_direction(MouseEventKind::Down(MouseButton::Left)),
        None
    );
    assert_eq!(wheel_scroll_direction(MouseEventKind::Moved), None);
}

#[test]
fn map_terminal_event_forwards_horizontal_mouse_scroll() {
    for kind in [MouseEventKind::ScrollLeft, MouseEventKind::ScrollRight] {
        let mouse = MouseEvent {
            kind,
            column: 10,
            row: 5,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(
            map_terminal_event(Some(Ok(Event::Mouse(mouse)))),
            TerminalEvent::Mouse(mouse)
        );
    }
}

#[test]
fn enter_with_init_error_propagates_and_attempts_restore() {
    let mut restored = false;
    let result = TerminalSession::enter_with_init(
        || Err(io::Error::new(io::ErrorKind::Unsupported, "no tty")),
        || {
            restored = true;
            Err(io::Error::other("restore failed"))
        },
        TerminalOptions::default(),
    );

    assert!(restored, "expected restore cleanup to run on init failure");
    assert_eq!(
        result.err().map(|err| err.kind()),
        Some(io::ErrorKind::Unsupported)
    );
    let active = ACTIVE_UI_THREAD.lock().ok().and_then(|g| *g);
    assert!(active.is_none());
}

#[test]
fn maps_focus_gained_and_focus_lost_events() {
    assert_eq!(
        map_terminal_event(Some(Ok(Event::FocusGained))),
        TerminalEvent::FocusGained
    );
    assert_eq!(
        map_terminal_event(Some(Ok(Event::FocusLost))),
        TerminalEvent::FocusLost
    );
}

#[test]
fn terminal_options_defaults_to_mouse_capture_without_reduced_motion() {
    assert_eq!(
        TerminalOptions::default(),
        TerminalOptions {
            mouse_capture: true,
            reduced_motion: false,
        }
    );
}

#[test]
fn steady_cursor_tracking_only_emits_and_resets_when_reduced_motion_enabled() {
    let modified = AtomicBool::new(false);
    let mut emitted = Vec::new();

    assert!(!apply_steady_cursor_if_requested(
        false,
        &modified,
        |style| {
            emitted.push(style);
            Ok(())
        }
    ));
    assert_eq!(emitted, Vec::new());
    assert!(!reset_cursor_style_if_modified(&modified, |style| {
        emitted.push(style);
        Ok(())
    }));
    assert_eq!(emitted, Vec::new());

    assert!(!apply_steady_cursor_if_requested(true, &modified, |_| {
        Err(io::Error::other("tty write failed"))
    }));
    assert!(!reset_cursor_style_if_modified(&modified, |style| {
        emitted.push(style);
        Ok(())
    }));
    assert_eq!(emitted, Vec::new());

    assert!(apply_steady_cursor_if_requested(true, &modified, |style| {
        emitted.push(style);
        Ok(())
    }));
    assert_eq!(emitted, vec![SetCursorStyle::SteadyBar]);

    assert!(reset_cursor_style_if_modified(&modified, |style| {
        emitted.push(style);
        Ok(())
    }));
    assert_eq!(
        emitted,
        vec![SetCursorStyle::SteadyBar, SetCursorStyle::DefaultUserShape]
    );

    assert!(!reset_cursor_style_if_modified(&modified, |style| {
        emitted.push(style);
        Ok(())
    }));
    assert_eq!(emitted.len(), 2);
}
