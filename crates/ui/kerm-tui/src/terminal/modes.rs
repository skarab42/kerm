//! Terminal mode enable/disable lifecycle: bracketed paste, focus reporting, mouse tracking,
//! Kitty Keyboard Protocol progressive enhancement, Mode 2027 (Unicode Core), steady cursor
//! style, and guaranteed teardown ordering.

use std::{
    io::{self, Write, stdout},
    sync::atomic::{AtomicBool, Ordering},
};

#[cfg(windows)]
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::{
    cursor::SetCursorStyle,
    event::{
        DisableBracketedPaste, DisableFocusChange, EnableBracketedPaste, EnableFocusChange,
        KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
    },
    execute,
    terminal::supports_keyboard_enhancement,
};

use super::{
    TerminalOptions, background::reset_terminal_background_if_modified,
    progress::reset_terminal_progress_if_active,
};

/// DEC private mode 2027 enable sequence (Unicode Core grapheme cluster width).
pub(super) const ENABLE_UNICODE_CORE_SEQ: &str = "\x1b[?2027h";
/// DEC private mode 2027 disable sequence (Unicode Core grapheme cluster width).
pub(super) const DISABLE_UNICODE_CORE_SEQ: &str = "\x1b[?2027l";
/// DEC private mode 7 disable sequence (`DECAWM` off — prevents EOL autowrap drift in ConPTY/xterm.js).
pub(super) const DISABLE_AUTOWRAP_SEQ: &str = "\x1b[?7l";
/// DEC private mode 7 enable sequence (`DECAWM` on — restores normal terminal line wrapping).
pub(super) const ENABLE_AUTOWRAP_SEQ: &str = "\x1b[?7h";

static AUTOWRAP_DISABLED: AtomicBool = AtomicBool::new(false);
static CURSOR_STYLE_MODIFIED: AtomicBool = AtomicBool::new(false);
static KITTY_KEYBOARD_ENABLED: AtomicBool = AtomicBool::new(false);
static UNICODE_CORE_ENABLED: AtomicBool = AtomicBool::new(false);

pub(super) fn enable_terminal_modes(options: TerminalOptions) {
    if let Err(err) = execute!(stdout(), EnableBracketedPaste) {
        tracing::warn!(error = %err, "failed to enable bracketed paste");
    }
    if let Err(err) = execute!(stdout(), EnableFocusChange) {
        tracing::warn!(error = %err, "failed to enable focus change reporting");
    }
    if options.mouse_capture
        && let Err(err) = enable_mouse_tracking()
    {
        tracing::warn!(error = %err, "failed to enable mouse tracking");
    }
    let _ = enable_kitty_keyboard_if_supported(
        &KITTY_KEYBOARD_ENABLED,
        supports_keyboard_enhancement,
        |flags| execute!(stdout(), PushKeyboardEnhancementFlags(flags)),
    );
    let _ = enable_unicode_core_mode(&UNICODE_CORE_ENABLED, write_stdout_mode);
    let _ = enable_mode_with(
        &AUTOWRAP_DISABLED,
        "DECAWM autowrap disable",
        DISABLE_AUTOWRAP_SEQ,
        write_stdout_mode,
    );
    let _ =
        apply_steady_cursor_if_requested(options.reduced_motion, &CURSOR_STYLE_MODIFIED, |style| {
            execute!(stdout(), style)
        });
}

pub(super) fn disable_terminal_modes() {
    reset_terminal_progress_if_active();
    reset_terminal_background_if_modified();
    crate::notify::reset_window_title_if_modified();
    let _ =
        reset_cursor_style_if_modified(&CURSOR_STYLE_MODIFIED, |style| execute!(stdout(), style));
    let _ = disable_mode_with(
        &AUTOWRAP_DISABLED,
        "DECAWM autowrap",
        ENABLE_AUTOWRAP_SEQ,
        write_stdout_mode,
    );
    let _ = disable_unicode_core_mode_if_enabled(&UNICODE_CORE_ENABLED, write_stdout_mode);
    let _ = disable_kitty_keyboard_if_enabled(&KITTY_KEYBOARD_ENABLED, || {
        execute!(stdout(), PopKeyboardEnhancementFlags)
    });
    if let Err(err) = disable_mouse_tracking() {
        tracing::warn!(error = %err, "failed to disable mouse tracking");
    }
    if let Err(err) = execute!(stdout(), DisableFocusChange) {
        tracing::warn!(error = %err, "failed to disable focus change reporting");
    }
    if let Err(err) = execute!(stdout(), DisableBracketedPaste) {
        tracing::warn!(error = %err, "failed to disable bracketed paste");
    }
}

pub(super) fn enable_kitty_keyboard_if_supported(
    enabled: &AtomicBool,
    supports: impl FnOnce() -> io::Result<bool>,
    push: impl FnOnce(KeyboardEnhancementFlags) -> io::Result<()>,
) -> bool {
    match supports() {
        Ok(true) => {
            if let Err(err) = push(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES) {
                tracing::warn!(
                    error = %err,
                    "failed to push Kitty keyboard enhancement flags"
                );
                return false;
            }
            enabled.store(true, Ordering::Release);
            true
        }
        Ok(false) => false,
        Err(err) => {
            tracing::debug!(
                error = %err,
                "failed to query Kitty keyboard enhancement support"
            );
            false
        }
    }
}

pub(super) fn disable_mode_with<T>(
    active: &AtomicBool,
    mode: &'static str,
    payload: T,
    emit: impl FnOnce(T) -> io::Result<()>,
) -> bool {
    if !active.swap(false, Ordering::AcqRel) {
        return false;
    }
    if let Err(err) = emit(payload) {
        tracing::warn!(error = %err, mode, "failed to disable terminal mode");
    }
    true
}

pub(super) fn disable_kitty_keyboard_if_enabled(
    enabled: &AtomicBool,
    pop: impl FnOnce() -> io::Result<()>,
) -> bool {
    disable_mode_with(enabled, "Kitty keyboard enhancement", (), |()| pop())
}

pub(super) fn enable_mode_with<T>(
    active: &AtomicBool,
    mode: &'static str,
    payload: T,
    emit: impl FnOnce(T) -> io::Result<()>,
) -> bool {
    if let Err(err) = emit(payload) {
        tracing::warn!(error = %err, mode, "failed to enable terminal mode");
        return false;
    }
    active.store(true, Ordering::Release);
    true
}

pub(super) fn enable_unicode_core_mode(
    enabled: &AtomicBool,
    emit: impl FnOnce(&str) -> io::Result<()>,
) -> bool {
    if let Err(err) = emit(ENABLE_UNICODE_CORE_SEQ) {
        tracing::warn!(error = %err, "failed to enable Mode 2027 (Unicode Core)");
        return false;
    }
    enabled.store(true, Ordering::Release);
    true
}

pub(super) fn disable_unicode_core_mode_if_enabled(
    enabled: &AtomicBool,
    emit: impl FnOnce(&str) -> io::Result<()>,
) -> bool {
    disable_mode_with(enabled, "Mode 2027", DISABLE_UNICODE_CORE_SEQ, emit)
}

pub(super) fn apply_steady_cursor_if_requested(
    reduced_motion: bool,
    modified: &AtomicBool,
    emit: impl FnOnce(SetCursorStyle) -> io::Result<()>,
) -> bool {
    if !reduced_motion {
        return false;
    }
    if let Err(err) = emit(SetCursorStyle::SteadyBar) {
        tracing::warn!(error = %err, "failed to set steady cursor style");
        return false;
    }
    modified.store(true, Ordering::Release);
    true
}

pub(super) fn reset_cursor_style_if_modified(
    modified: &AtomicBool,
    emit: impl FnOnce(SetCursorStyle) -> io::Result<()>,
) -> bool {
    disable_mode_with(modified, "cursor", SetCursorStyle::DefaultUserShape, emit)
}

fn write_stdout_mode(sequence: &str) -> io::Result<()> {
    let mut out = stdout().lock();
    out.write_all(sequence.as_bytes())?;
    out.flush()
}

#[cfg(windows)]
pub(super) fn enable_mouse_tracking() -> io::Result<()> {
    // On Windows, crossterm reads Win32 `MOUSE_EVENT_RECORD` via `SetConsoleMode(ENABLE_MOUSE_INPUT)`
    // rather than VT escape sequences; `EnableMouseCapture` delegates to WinAPI and never emits `?1003h`.
    execute!(stdout(), EnableMouseCapture)
}

#[cfg(not(windows))]
pub(super) fn enable_mouse_tracking() -> io::Result<()> {
    // Normal click/wheel + SGR extended coordinates only (`?1000h ?1006h`). `crossterm`'s
    // `EnableMouseCapture` additionally enables `?1003h` any-motion tracking, which floods
    // terminals like Warp with one event per cursor pixel under load.
    write_stdout_mode("\x1b[?1000h\x1b[?1006h")
}

#[cfg(windows)]
pub(super) fn disable_mouse_tracking() -> io::Result<()> {
    execute!(stdout(), DisableMouseCapture)
}

#[cfg(not(windows))]
pub(super) fn disable_mouse_tracking() -> io::Result<()> {
    write_stdout_mode("\x1b[?1006l\x1b[?1000l")
}
