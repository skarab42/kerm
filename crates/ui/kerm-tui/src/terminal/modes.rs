//! Terminal mode enable/disable lifecycle using typed [`termina`] CSI sequences: bracketed paste,
//! focus reporting, SGR mouse tracking, Kitty Keyboard Protocol, Mode 2027 (Unicode Core),
//! Mode 2031 (color-scheme change notifications + initial `CSI ? 996 n` query), `DECAWM` autowrap,
//! steady cursor style, and guaranteed teardown ordering.

use std::{
    fmt::Display,
    io::{self, Write, stdout},
    panic::PanicHookInfo,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::ThreadId,
};

use termina::{
    PlatformTerminal, Terminal as _,
    escape::csi::{
        Csi, Cursor, DecPrivateMode, DecPrivateModeCode, Keyboard, KittyKeyboardFlags, Mode,
    },
    style::CursorStyle,
};

use super::{
    TerminalOptions, background::reset_terminal_background_if_modified,
    progress::reset_terminal_progress_if_active,
};

pub(super) static ACTIVE_UI_THREAD: Mutex<Option<ThreadId>> = Mutex::new(None);
pub(super) static PANIC_RESTORED: AtomicBool = AtomicBool::new(false);

static AUTOWRAP_DISABLED: AtomicBool = AtomicBool::new(false);
static CURSOR_STYLE_MODIFIED: AtomicBool = AtomicBool::new(false);
static KITTY_KEYBOARD_ENABLED: AtomicBool = AtomicBool::new(false);
static THEME_NOTIFY_ENABLED: AtomicBool = AtomicBool::new(false);
static UNICODE_CORE_ENABLED: AtomicBool = AtomicBool::new(false);

pub(super) const fn dec_set(code: DecPrivateModeCode) -> Csi {
    Csi::Mode(Mode::SetDecPrivateMode(DecPrivateMode::Code(code)))
}

pub(super) const fn dec_reset(code: DecPrivateModeCode) -> Csi {
    Csi::Mode(Mode::ResetDecPrivateMode(DecPrivateMode::Code(code)))
}

pub(super) fn enable_terminal_modes(options: TerminalOptions) {
    if let Err(err) = write_stdout_csi(dec_set(DecPrivateModeCode::BracketedPaste)) {
        tracing::warn!(error = %err, "failed to enable bracketed paste");
    }
    if let Err(err) = write_stdout_csi(dec_set(DecPrivateModeCode::FocusTracking)) {
        tracing::warn!(error = %err, "failed to enable focus change reporting");
    }
    if options.mouse_capture
        && let Err(err) = set_mouse_tracking(true)
    {
        tracing::warn!(error = %err, "failed to enable mouse tracking");
    }
    let _ = enable_mode_with(
        &KITTY_KEYBOARD_ENABLED,
        "Kitty keyboard enhancement",
        Csi::Keyboard(Keyboard::PushFlags(
            KittyKeyboardFlags::DISAMBIGUATE_ESCAPE_CODES,
        )),
        write_stdout_csi,
    );
    let _ = enable_mode_with(
        &UNICODE_CORE_ENABLED,
        "Mode 2027 (Unicode Core)",
        dec_set(DecPrivateModeCode::GraphemeClustering),
        write_stdout_csi,
    );
    let _ = enable_mode_with(
        &AUTOWRAP_DISABLED,
        "DECAWM autowrap disable",
        dec_reset(DecPrivateModeCode::AutoWrap),
        write_stdout_csi,
    );
    let _ = enable_theme_notifications(&THEME_NOTIFY_ENABLED, write_stdout_pair);
    let _ = apply_steady_cursor_if_requested(
        options.reduced_motion,
        &CURSOR_STYLE_MODIFIED,
        write_stdout_csi,
    );
}

pub(super) fn disable_terminal_modes() {
    reset_terminal_progress_if_active();
    reset_terminal_background_if_modified();
    crate::notify::reset_window_title_if_modified();
    let _ = reset_cursor_style_if_modified(&CURSOR_STYLE_MODIFIED, write_stdout_csi);
    let _ = disable_mode_with(
        &THEME_NOTIFY_ENABLED,
        "Mode 2031 (theme notifications)",
        dec_reset(DecPrivateModeCode::Theme),
        write_stdout_csi,
    );
    let _ = disable_mode_with(
        &AUTOWRAP_DISABLED,
        "DECAWM autowrap",
        dec_set(DecPrivateModeCode::AutoWrap),
        write_stdout_csi,
    );
    let _ = disable_mode_with(
        &UNICODE_CORE_ENABLED,
        "Mode 2027 (Unicode Core)",
        dec_reset(DecPrivateModeCode::GraphemeClustering),
        write_stdout_csi,
    );
    let _ = disable_mode_with(
        &KITTY_KEYBOARD_ENABLED,
        "Kitty keyboard enhancement",
        Csi::Keyboard(Keyboard::PopFlags(1)),
        write_stdout_csi,
    );
    if let Err(err) = set_mouse_tracking(false) {
        tracing::warn!(error = %err, "failed to disable mouse tracking");
    }
    if let Err(err) = write_stdout_csi(dec_reset(DecPrivateModeCode::FocusTracking)) {
        tracing::warn!(error = %err, "failed to disable focus change reporting");
    }
    if let Err(err) = write_stdout_csi(dec_reset(DecPrivateModeCode::BracketedPaste)) {
        tracing::warn!(error = %err, "failed to disable bracketed paste");
    }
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

pub(super) fn enable_theme_notifications(
    active: &AtomicBool,
    emit: impl FnOnce(Csi, Csi) -> io::Result<()>,
) -> bool {
    if let Err(err) = emit(
        dec_set(DecPrivateModeCode::Theme),
        Csi::Mode(Mode::QueryTheme),
    ) {
        tracing::warn!(
            error = %err,
            "failed to enable Mode 2031 theme notifications / query initial theme"
        );
        return false;
    }
    active.store(true, Ordering::Release);
    true
}

pub(super) fn apply_steady_cursor_if_requested(
    reduced_motion: bool,
    modified: &AtomicBool,
    emit: impl FnOnce(Csi) -> io::Result<()>,
) -> bool {
    if !reduced_motion {
        return false;
    }
    if let Err(err) = emit(Csi::Cursor(Cursor::CursorStyle(CursorStyle::SteadyBar))) {
        tracing::warn!(error = %err, "failed to set steady cursor style");
        return false;
    }
    modified.store(true, Ordering::Release);
    true
}

pub(super) fn reset_cursor_style_if_modified(
    modified: &AtomicBool,
    emit: impl FnOnce(Csi) -> io::Result<()>,
) -> bool {
    disable_mode_with(
        modified,
        "cursor",
        Csi::Cursor(Cursor::CursorStyle(CursorStyle::Default)),
        emit,
    )
}

/// Toggles normal click/wheel + SGR extended mouse coordinates (`?1000h ?1006h` / `?1006l ?1000l`)
/// without `?1003h` any-motion tracking, unified across Unix and Windows VTE input mode.
pub(super) fn set_mouse_tracking(enabled: bool) -> io::Result<()> {
    let (first, second) = if enabled {
        (
            dec_set(DecPrivateModeCode::MouseTracking),
            dec_set(DecPrivateModeCode::SGRMouse),
        )
    } else {
        (
            dec_reset(DecPrivateModeCode::SGRMouse),
            dec_reset(DecPrivateModeCode::MouseTracking),
        )
    };
    write_stdout_pair(first, second)
}

/// Switches between the alternate screen (cursor hidden) and main screen (cursor visible).
pub(super) fn set_alternate_screen(out: &mut impl Write, enter: bool) -> io::Result<()> {
    let (first, second) = if enter {
        (
            dec_set(DecPrivateModeCode::ClearAndEnableAlternateScreen),
            dec_reset(DecPrivateModeCode::ShowCursor),
        )
    } else {
        (
            dec_set(DecPrivateModeCode::ShowCursor),
            dec_reset(DecPrivateModeCode::ClearAndEnableAlternateScreen),
        )
    };
    write!(out, "{first}{second}")?;
    out.flush()
}

pub(super) fn leave_alternate_screen_stdout() -> io::Result<()> {
    let mut out = stdout().lock();
    set_alternate_screen(&mut out, false)
}

fn write_stdout_csi(seq: impl Display) -> io::Result<()> {
    let mut out = stdout().lock();
    write!(out, "{seq}")?;
    out.flush()
}

fn write_stdout_pair(first: impl Display, second: impl Display) -> io::Result<()> {
    let mut out = stdout().lock();
    write!(out, "{first}{second}")?;
    out.flush()
}

type PanicHook = Arc<dyn Fn(&PanicHookInfo<'_>) + Send + Sync>;

pub(super) fn install_ui_panic_hook(pt: &mut PlatformTerminal) {
    let prev_hook: PanicHook = Arc::from(std::panic::take_hook());
    let prev_for_termina = Arc::clone(&prev_hook);
    std::panic::set_hook(Box::new(move |info| prev_for_termina(info)));
    pt.set_panic_hook(|out| {
        disable_terminal_modes();
        if let Err(err) = set_alternate_screen(out, false) {
            tracing::debug!(error = %err, "failed to leave alternate screen in panic hook");
        }
    });
    let termina_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let active_ui = ACTIVE_UI_THREAD.lock().ok().and_then(|g| *g);
        dispatch_panic_hook(
            active_ui,
            std::thread::current().id(),
            || {
                PANIC_RESTORED.store(true, Ordering::Release);
                termina_hook(info);
            },
            || prev_hook(info),
            || tracing::error!(panic = %info, "background thread panicked while TUI was active"),
        );
    }));
}

pub(super) fn dispatch_panic_hook(
    active_ui: Option<ThreadId>,
    current: ThreadId,
    ui_hook: impl FnOnce(),
    prev_hook: impl FnOnce(),
    on_background: impl FnOnce(),
) {
    match active_ui {
        Some(ui_id) if ui_id == current => ui_hook(),
        Some(_) => on_background(),
        None => prev_hook(),
    }
}

pub(super) fn should_teardown_on_drop(
    suspended: bool,
    panicking: bool,
    panic_restored: &AtomicBool,
) -> bool {
    let already_restored = panic_restored.swap(false, Ordering::AcqRel);
    !(suspended || (panicking && already_restored))
}
