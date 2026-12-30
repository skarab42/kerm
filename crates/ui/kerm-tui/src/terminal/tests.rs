//! Unit tests for `kerm_tui::terminal` key normalization, Mode 2031, and wheel-burst coalescing.

use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Mutex, atomic::AtomicBool, mpsc},
    thread,
    time::Duration,
};

use kerm_app::theme::ColorScheme;
use termina::{
    Event, Parser,
    escape::csi::{Csi, Cursor, DecPrivateModeCode, Keyboard, KittyKeyboardFlags, Mode, ThemeMode},
    event::{
        KeyCode, KeyEvent, KeyEventKind, KeyEventState, Modifiers, MouseButton, MouseEvent,
        MouseEventKind,
    },
    style::CursorStyle,
};

use super::{
    MAX_COALESCE_POLLS, MAX_WHEEL_STEPS_PER_FRAME, ProgressTracker, TerminalEvent, TerminalOptions,
    TerminalProgress, TerminalSession, drain_wheel_burst, encode_osc9_progress, map_terminal_event,
    modes::{
        ACTIVE_UI_THREAD, apply_steady_cursor_if_requested, dec_reset, dec_set, disable_mode_with,
        dispatch_panic_hook, enable_mode_with, enable_theme_notifications,
        reset_cursor_style_if_modified, should_teardown_on_drop,
    },
    normalize_altgr_key,
    progress::{reset_terminal_progress_if_active_with, set_terminal_progress_with},
    wheel_scroll_direction,
};

fn wheel_event(kind: MouseEventKind) -> MouseEvent {
    MouseEvent {
        kind,
        column: 10,
        row: 5,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn strips_ctrl_alt_from_printable_altgr_characters() {
    for ch in ['\\', '@', '{', '}', '[', ']', '#', '|', '~', '€', 'é'] {
        let key = KeyEvent::new(KeyCode::Char(ch), Modifiers::CONTROL | Modifiers::ALT);
        let normalized = normalize_altgr_key(key);
        assert_eq!(normalized.code, KeyCode::Char(ch));
        assert_eq!(normalized.modifiers, Modifiers::NONE);
    }
}

#[test]
fn preserves_ctrl_alt_alphanumeric_shortcuts() {
    for ch in ['k', 'c', 'p', 'i', 'K', 'C', 'P', 'I', '1'] {
        let key = KeyEvent::new(KeyCode::Char(ch), Modifiers::CONTROL | Modifiers::ALT);
        let normalized = normalize_altgr_key(key);
        assert_eq!(normalized.code, KeyCode::Char(ch));
        assert_eq!(normalized.modifiers, Modifiers::CONTROL | Modifiers::ALT);
    }
}

#[test]
fn preserves_plain_ctrl_shortcuts() {
    let key = KeyEvent::new(KeyCode::Char('c'), Modifiers::CONTROL);
    let normalized = normalize_altgr_key(key);
    assert_eq!(normalized.modifiers, Modifiers::CONTROL);
}

#[test]
fn drain_wheel_burst_merges_same_direction_skips_ignored_and_returns_next_event() {
    let scroll_up = wheel_event(MouseEventKind::ScrollUp);
    let next_key = KeyEvent::new(KeyCode::Char('x'), Modifiers::NONE);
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
            modifiers: Modifiers::NONE,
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
fn maps_focus_and_theme_report_events() {
    assert_eq!(
        map_terminal_event(Some(Ok(Event::FocusIn))),
        TerminalEvent::FocusGained
    );
    assert_eq!(
        map_terminal_event(Some(Ok(Event::FocusOut))),
        TerminalEvent::FocusLost
    );
    assert_eq!(
        map_terminal_event(Some(Ok(Event::Csi(Csi::Mode(Mode::ReportTheme(
            ThemeMode::Dark
        )))))),
        TerminalEvent::ColorSchemeChanged(ColorScheme::Dark)
    );
    assert_eq!(
        map_terminal_event(Some(Ok(Event::Csi(Csi::Mode(Mode::ReportTheme(
            ThemeMode::Light
        )))))),
        TerminalEvent::ColorSchemeChanged(ColorScheme::Light)
    );
}

#[test]
fn raw_csi_997_bytes_parse_into_color_scheme_changed_events() {
    for (bytes, expected) in [
        (b"\x1b[?997;1n".as_slice(), ColorScheme::Dark),
        (b"\x1b[?997;2n".as_slice(), ColorScheme::Light),
    ] {
        let mut parser = Parser::default();
        parser.parse(bytes, false);
        let parsed = parser.pop();
        assert!(parsed.is_some(), "expected parsed CSI 997 event");
        assert_eq!(
            map_terminal_event(parsed.map(Ok)),
            TerminalEvent::ColorSchemeChanged(expected)
        );
        assert_eq!(parser.pop(), None);
    }
}

#[test]
fn mode_2031_enables_queries_and_disables_idempotently() {
    let active = AtomicBool::new(false);
    let mut seqs = Vec::new();

    assert!(enable_theme_notifications(&active, |enable, query| {
        seqs.push(format!("{enable}{query}"));
        Ok(())
    }));
    assert_eq!(seqs, vec!["\x1b[?2031h\x1b[?996n"]);

    assert!(disable_mode_with(
        &active,
        "Mode 2031",
        dec_reset(DecPrivateModeCode::Theme),
        |seq| {
            seqs.push(seq.to_string());
            Ok(())
        }
    ));
    assert!(!disable_mode_with(
        &active,
        "Mode 2031",
        dec_reset(DecPrivateModeCode::Theme),
        |seq| {
            seqs.push(seq.to_string());
            Ok(())
        }
    ));
    assert_eq!(seqs, vec!["\x1b[?2031h\x1b[?996n", "\x1b[?2031l"]);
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
    assert_eq!(
        emitted,
        vec![Csi::Cursor(Cursor::CursorStyle(CursorStyle::SteadyBar))]
    );

    assert!(reset_cursor_style_if_modified(&modified, |style| {
        emitted.push(style);
        Ok(())
    }));
    assert_eq!(
        emitted,
        vec![
            Csi::Cursor(Cursor::CursorStyle(CursorStyle::SteadyBar)),
            Csi::Cursor(Cursor::CursorStyle(CursorStyle::Default)),
        ]
    );

    assert!(!reset_cursor_style_if_modified(&modified, |style| {
        emitted.push(style);
        Ok(())
    }));
    assert_eq!(emitted.len(), 2);
}

#[test]
fn kitty_keyboard_pushes_and_pops_idempotently() {
    let enabled = AtomicBool::new(false);
    let mut seqs = Vec::new();

    assert!(enable_mode_with(
        &enabled,
        "Kitty keyboard enhancement",
        Csi::Keyboard(Keyboard::PushFlags(
            KittyKeyboardFlags::DISAMBIGUATE_ESCAPE_CODES,
        )),
        |seq| {
            seqs.push(seq.to_string());
            Ok(())
        }
    ));
    assert!(disable_mode_with(
        &enabled,
        "Kitty keyboard enhancement",
        Csi::Keyboard(Keyboard::PopFlags(1)),
        |seq| {
            seqs.push(seq.to_string());
            Ok(())
        }
    ));
    assert!(!disable_mode_with(
        &enabled,
        "Kitty keyboard enhancement",
        Csi::Keyboard(Keyboard::PopFlags(1)),
        |seq| {
            seqs.push(seq.to_string());
            Ok(())
        }
    ));
    assert_eq!(seqs, vec!["\x1b[>1u", "\x1b[<1u"]);
}

#[test]
fn map_terminal_event_handles_press_repeat_release_and_kitty_disambiguated_keys() {
    let shift_enter = KeyEvent {
        code: KeyCode::Enter,
        modifiers: Modifiers::SHIFT,
        kind: KeyEventKind::Press,
        state: KeyEventState::NONE,
    };
    let ctrl_shift_m = KeyEvent {
        code: KeyCode::Char('m'),
        modifiers: Modifiers::CONTROL | Modifiers::SHIFT,
        kind: KeyEventKind::Repeat,
        state: KeyEventState::NONE,
    };
    let released = KeyEvent {
        code: KeyCode::Enter,
        modifiers: Modifiers::SHIFT,
        kind: KeyEventKind::Release,
        state: KeyEventState::NONE,
    };

    assert_eq!(
        map_terminal_event(Some(Ok(Event::Key(shift_enter)))),
        TerminalEvent::Key(shift_enter)
    );
    assert_eq!(
        map_terminal_event(Some(Ok(Event::Key(ctrl_shift_m)))),
        TerminalEvent::Key(ctrl_shift_m)
    );
    assert_eq!(
        map_terminal_event(Some(Ok(Event::Key(released)))),
        TerminalEvent::Ignore
    );
}

#[test]
fn unicode_core_mode_enables_disables_once_and_handles_errors() {
    let enabled = AtomicBool::new(false);
    let mut emitted = Vec::new();

    assert!(!enable_mode_with(
        &enabled,
        "Mode 2027",
        dec_set(DecPrivateModeCode::GraphemeClustering),
        |_| Err(io::Error::other("write failed"))
    ));
    assert!(!disable_mode_with(
        &enabled,
        "Mode 2027",
        dec_reset(DecPrivateModeCode::GraphemeClustering),
        |seq| {
            emitted.push(seq.to_string());
            Ok(())
        }
    ));
    assert_eq!(emitted, Vec::<String>::new());

    assert!(enable_mode_with(
        &enabled,
        "Mode 2027",
        dec_set(DecPrivateModeCode::GraphemeClustering),
        |seq| {
            emitted.push(seq.to_string());
            Ok(())
        }
    ));
    assert!(disable_mode_with(
        &enabled,
        "Mode 2027",
        dec_reset(DecPrivateModeCode::GraphemeClustering),
        |seq| {
            emitted.push(seq.to_string());
            Ok(())
        }
    ));
    assert_eq!(emitted, vec!["\x1b[?2027h", "\x1b[?2027l"]);

    assert!(!disable_mode_with(
        &enabled,
        "Mode 2027",
        dec_reset(DecPrivateModeCode::GraphemeClustering),
        |seq| {
            emitted.push(seq.to_string());
            Ok(())
        }
    ));
    assert_eq!(emitted.len(), 2);
}

#[test]
fn encode_osc9_progress_formats_all_states_clamps_percentages_and_wraps_tmux() {
    assert_eq!(
        encode_osc9_progress(TerminalProgress::Hidden, false),
        "\x1b]9;4;0\x07"
    );
    assert_eq!(
        encode_osc9_progress(TerminalProgress::Normal(42), false),
        "\x1b]9;4;1;42\x07"
    );
    assert_eq!(
        encode_osc9_progress(TerminalProgress::Normal(200), false),
        "\x1b]9;4;1;100\x07"
    );
    assert_eq!(
        encode_osc9_progress(TerminalProgress::Error(None), false),
        "\x1b]9;4;2\x07"
    );
    assert_eq!(
        encode_osc9_progress(TerminalProgress::Error(Some(150)), false),
        "\x1b]9;4;2;100\x07"
    );
    assert_eq!(
        encode_osc9_progress(TerminalProgress::Indeterminate, false),
        "\x1b]9;4;3\x07"
    );
    assert_eq!(
        encode_osc9_progress(TerminalProgress::Paused(None), false),
        "\x1b]9;4;4\x07"
    );
    assert_eq!(
        encode_osc9_progress(TerminalProgress::Paused(Some(75)), false),
        "\x1b]9;4;4;75\x07"
    );
    assert_eq!(
        encode_osc9_progress(TerminalProgress::Indeterminate, true),
        "\x1bPtmux;\x1b\x1b]9;4;3\x07\x1b\\"
    );
}

fn record_seq(out: &mut Vec<String>) -> impl FnOnce(&str) -> io::Result<()> + '_ {
    move |seq: &str| {
        out.push(seq.to_owned());
        Ok(())
    }
}

#[test]
fn terminal_progress_state_resets_only_when_active_and_preserves_tmux_wrapping() {
    let active = AtomicBool::new(false);
    let in_tmux = AtomicBool::new(false);
    let mut emitted = Vec::new();

    assert!(!reset_terminal_progress_if_active_with(
        &active,
        &in_tmux,
        record_seq(&mut emitted)
    ));
    assert!(!set_terminal_progress_with(
        TerminalProgress::Indeterminate,
        true,
        &active,
        &in_tmux,
        |_| Err(io::Error::other("stdout closed")),
    ));
    assert!(!reset_terminal_progress_if_active_with(
        &active,
        &in_tmux,
        record_seq(&mut emitted)
    ));
    assert_eq!(emitted, Vec::<String>::new());

    assert!(set_terminal_progress_with(
        TerminalProgress::Indeterminate,
        true,
        &active,
        &in_tmux,
        record_seq(&mut emitted),
    ));
    assert!(reset_terminal_progress_if_active_with(
        &active,
        &in_tmux,
        record_seq(&mut emitted)
    ));
    assert_eq!(
        emitted,
        vec![
            "\x1bPtmux;\x1b\x1b]9;4;3\x07\x1b\\",
            "\x1bPtmux;\x1b\x1b]9;4;0\x07\x1b\\",
        ]
    );
    assert!(!reset_terminal_progress_if_active_with(
        &active,
        &in_tmux,
        record_seq(&mut emitted)
    ));
    assert_eq!(emitted.len(), 2);
}

#[test]
fn progress_tracker_ref_counts_overlapping_guards_and_disabled_mode() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let events_ref = Arc::clone(&events);
    let tracker = ProgressTracker::with_emitter(move |progress| {
        if let Ok(mut guard) = events_ref.lock() {
            guard.push(progress);
        }
    });

    assert_eq!(tracker.active_count(), 0);
    let g1 = tracker.begin_indeterminate();
    assert_eq!(tracker.active_count(), 1);
    let g2 = tracker.begin_indeterminate();
    assert_eq!(tracker.active_count(), 2);
    drop(g1);
    assert_eq!(tracker.active_count(), 1);
    drop(g2);
    assert_eq!(tracker.active_count(), 0);

    let g3 = tracker.begin_indeterminate();
    drop(g3);

    let recorded = events.lock().map_or_default(|g| g.clone());
    assert_eq!(
        recorded,
        vec![
            TerminalProgress::Indeterminate,
            TerminalProgress::Hidden,
            TerminalProgress::Indeterminate,
            TerminalProgress::Hidden,
        ]
    );

    let disabled = ProgressTracker::disabled();
    let d1 = disabled.begin_indeterminate();
    assert_eq!(disabled.active_count(), 1);
    drop(d1);
    assert_eq!(disabled.active_count(), 0);
}

#[test]
fn progress_tracker_serializes_concurrent_drop_and_begin_emissions() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let (entered_hidden_tx, entered_hidden_rx) = mpsc::channel();
    let (release_hidden_tx, release_hidden_rx) = mpsc::channel();
    let release_hidden_rx = Mutex::new(release_hidden_rx);
    let events_ref = Arc::clone(&events);

    let tracker = ProgressTracker::with_emitter(move |progress| {
        if progress == TerminalProgress::Hidden {
            assert_eq!(entered_hidden_tx.send(()), Ok(()));
            if let Ok(rx) = release_hidden_rx.lock() {
                assert_eq!(rx.recv(), Ok(()));
            }
        }
        if let Ok(mut guard) = events_ref.lock() {
            guard.push(progress);
        }
    });

    let g1 = tracker.begin_indeterminate();
    let drop_handle = thread::spawn(move || drop(g1));
    assert_eq!(entered_hidden_rx.recv(), Ok(()));

    let (b_started_tx, b_started_rx) = mpsc::channel();
    let tracker_b = tracker.clone();
    let begin_handle = thread::spawn(move || {
        assert_eq!(b_started_tx.send(()), Ok(()));
        tracker_b.begin_indeterminate()
    });
    assert_eq!(b_started_rx.recv(), Ok(()));
    thread::sleep(Duration::from_millis(20));

    assert_eq!(release_hidden_tx.send(()), Ok(()));
    assert!(drop_handle.join().is_ok());
    let g2 = begin_handle.join().ok();
    assert!(g2.is_some());
    assert_eq!(tracker.active_count(), 1);
    assert_eq!(
        events.lock().map_or_default(|g| g.clone()),
        vec![
            TerminalProgress::Indeterminate,
            TerminalProgress::Hidden,
            TerminalProgress::Indeterminate,
        ]
    );

    assert_eq!(release_hidden_tx.send(()), Ok(()));
    drop(g2);
    assert_eq!(tracker.active_count(), 0);
    assert_eq!(
        events.lock().map_or_default(|g| g.clone()).last().copied(),
        Some(TerminalProgress::Hidden)
    );
}

#[test]
fn autowrap_mode_disables_and_restores_idempotently() {
    let disabled = AtomicBool::new(false);
    let mut seqs = Vec::new();
    assert!(enable_mode_with(
        &disabled,
        "DECAWM autowrap disable",
        dec_reset(DecPrivateModeCode::AutoWrap),
        |s| {
            seqs.push(s.to_string());
            Ok(())
        }
    ));
    assert!(disable_mode_with(
        &disabled,
        "DECAWM autowrap",
        dec_set(DecPrivateModeCode::AutoWrap),
        |s| {
            seqs.push(s.to_string());
            Ok(())
        }
    ));
    assert!(!disable_mode_with(
        &disabled,
        "DECAWM autowrap",
        dec_set(DecPrivateModeCode::AutoWrap),
        |s| {
            seqs.push(s.to_string());
            Ok(())
        }
    ));
    assert_eq!(seqs, vec!["\x1b[?7l", "\x1b[?7h"]);
}

#[test]
fn panic_hook_dispatch_restores_cooked_mode_before_prev_hook_on_ui_thread_only() {
    use std::cell::RefCell;

    let ui_id = thread::current().id();
    let Some(bg_id) = thread::spawn(|| thread::current().id()).join().ok() else {
        return;
    };

    let run = |active: Option<thread::ThreadId>, current: thread::ThreadId| {
        let events = RefCell::new(Vec::new());
        dispatch_panic_hook(
            active,
            current,
            || {
                events.borrow_mut().push("restore_cooked");
                events.borrow_mut().push("prev_hook");
            },
            || events.borrow_mut().push("direct_prev_hook"),
            || events.borrow_mut().push("background_log"),
        );
        events.into_inner()
    };

    // UI thread panic: runs termina ui_hook (modes + alt screen + cooked mode) strictly before prev_hook.
    assert_eq!(run(Some(ui_id), ui_id), vec!["restore_cooked", "prev_hook"]);
    // Background thread panic while TUI is active: logs only, never restores or prints to alt screen.
    assert_eq!(run(Some(ui_id), bg_id), vec!["background_log"]);
    // Post-drop panic (active_ui == None): delegates directly to prev_hook without terminal teardown.
    assert_eq!(run(None, ui_id), vec!["direct_prev_hook"]);
}

#[test]
fn drop_teardown_skips_when_suspended_or_already_restored_by_ui_panic_hook() {
    let panic_restored = AtomicBool::new(false);

    // Normal drop (not suspended, not panicking): runs teardown.
    assert!(should_teardown_on_drop(false, false, &panic_restored));

    // Suspended drop: skips teardown.
    assert!(!should_teardown_on_drop(true, false, &panic_restored));

    // UI-thread panic unwind after panic hook already restored terminal: skips double-teardown
    // and clears the flag for any subsequent session.
    panic_restored.store(true, std::sync::atomic::Ordering::Release);
    assert!(!should_teardown_on_drop(false, true, &panic_restored));
    assert!(!panic_restored.load(std::sync::atomic::Ordering::Acquire));

    // Panic unwind when panic hook did NOT restore terminal: still runs teardown.
    assert!(should_teardown_on_drop(false, true, &panic_restored));
}
