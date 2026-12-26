//! Terminal session RAII lifecycle, synchronized drawing, Windows `AltGr` normalization,
//! bounded mouse-wheel burst coalescing, and VT100 render post-passes.

mod capabilities;
mod events;
#[cfg(test)]
mod tests;
mod vt_fix;

use std::{
    io::{Stdout, Write, stdout},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::ThreadId,
    time::Duration,
};

#[cfg(windows)]
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::{
    cursor::{Hide, SetCursorStyle, Show},
    event::{DisableBracketedPaste, DisableFocusChange, EnableBracketedPaste, EnableFocusChange},
    execute,
    terminal::{
        BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen,
        disable_raw_mode, enable_raw_mode,
    },
};
use ratatui::{DefaultTerminal, Frame};

pub use self::{
    capabilities::TerminalCapabilities,
    events::{
        MAX_COALESCE_POLLS, MAX_WHEEL_STEPS_PER_FRAME, TerminalEvent, drain_wheel_burst,
        map_terminal_event, normalize_altgr_key, poll_ready_terminal_event, wheel_scroll_direction,
    },
    vt_fix::{
        BorderCell, FrameFixes, RectRowClear, SplitRowReanchor, collect_rect_interior_clears,
        collect_rect_line_tails, collect_split_reanchors, flush_interior_clears, flush_line_tails,
        flush_split_reanchors,
    },
};

static ACTIVE_UI_THREAD: Mutex<Option<ThreadId>> = Mutex::new(None);
static CURSOR_STYLE_MODIFIED: AtomicBool = AtomicBool::new(false);

/// UI animation / spinner / status tick interval shared across `kerm` TUI runtimes.
pub const UI_TICK_INTERVAL: Duration = Duration::from_millis(150);

/// Configuration options for initializing a [`TerminalSession`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalOptions {
    /// Whether terminal mouse capture is enabled.
    pub mouse_capture: bool,
    /// Whether reduced-motion mode is active (sets a steady non-blinking cursor on enter/resume).
    pub reduced_motion: bool,
}

impl TerminalOptions {
    /// Default terminal options: mouse capture enabled, reduced motion disabled.
    pub const DEFAULT: Self = Self {
        mouse_capture: true,
        reduced_motion: false,
    };
}

impl Default for TerminalOptions {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// RAII terminal session managing Ratatui raw/alternate screen, bracketed paste, focus tracking,
/// mouse capture, and optional steady cursor style.
///
/// Automatically restores terminal state on drop, including during UI-thread panic unwinds.
/// Background-thread panics are logged via `tracing` without corrupting the active alternate screen.
#[expect(
    missing_debug_implementations,
    reason = "wraps ratatui::DefaultTerminal which does not implement Debug"
)]
pub struct TerminalSession {
    terminal: DefaultTerminal,
    options: TerminalOptions,
    suspended: bool,
}

impl TerminalSession {
    /// Enters raw mode, alternate screen, bracketed paste, and mouse capture using
    /// [`TerminalOptions::default()`].
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while initializing raw mode or the alternate screen.
    pub fn enter() -> std::io::Result<Self> {
        Self::enter_with_options(TerminalOptions::default())
    }

    /// Enters raw mode, alternate screen, bracketed paste, and configured terminal options.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while initializing raw mode or the alternate screen.
    pub fn enter_with_options(options: TerminalOptions) -> std::io::Result<Self> {
        Self::enter_with_init(ratatui::try_init, ratatui::try_restore, options)
    }

    fn enter_with_init(
        init: impl FnOnce() -> std::io::Result<DefaultTerminal>,
        restore: impl FnOnce() -> std::io::Result<()>,
        options: TerminalOptions,
    ) -> std::io::Result<Self> {
        let terminal = match init() {
            Ok(terminal) => terminal,
            Err(err) => {
                if let Err(restore_err) = restore() {
                    tracing::debug!(
                        error = %restore_err,
                        "terminal restore after failed init returned error"
                    );
                }
                return Err(err);
            }
        };
        let prev_hook = std::panic::take_hook();
        if let Ok(mut guard) = ACTIVE_UI_THREAD.lock() {
            *guard = Some(std::thread::current().id());
        }
        std::panic::set_hook(Box::new(move |info| {
            let active_ui = ACTIVE_UI_THREAD.lock().ok().and_then(|g| *g);
            match active_ui {
                Some(ui_id) if ui_id == std::thread::current().id() => {
                    disable_terminal_modes();
                    ratatui::restore();
                    prev_hook(info);
                }
                Some(_) => {
                    tracing::error!(panic = %info, "background thread panicked while TUI was active");
                }
                None => prev_hook(info),
            }
        }));
        enable_terminal_modes(options);
        Ok(Self {
            terminal,
            options,
            suspended: false,
        })
    }

    /// Dynamically enables or disables terminal mouse capture while the TUI session is active.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised when toggling mouse tracking on stdout/console.
    pub fn set_mouse_capture(&mut self, enabled: bool) -> std::io::Result<()> {
        self.options.mouse_capture = enabled;
        if enabled {
            enable_mouse_tracking()
        } else {
            disable_mouse_tracking()
        }
    }

    /// Temporarily suspends the TUI session so an interactive child process (e.g. `kerm-meet`)
    /// can own the terminal cleanly.
    ///
    /// Disables mouse capture, focus reporting, and bracketed paste, leaves the alternate screen,
    /// restores cursor visibility, disables raw mode, and flushes stdout.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while restoring terminal modes.
    pub fn suspend(&mut self) -> std::io::Result<()> {
        if self.suspended {
            return Ok(());
        }
        disable_terminal_modes();
        let mut out = stdout();
        execute!(out, Show, LeaveAlternateScreen)?;
        disable_raw_mode()?;
        out.flush()?;
        self.suspended = true;
        Ok(())
    }

    /// Resumes a previously suspended TUI session, re-entering raw mode and the alternate screen,
    /// restoring configured input modes, and clearing the terminal buffer for a full repaint.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while re-initializing terminal modes or clearing the screen.
    pub fn resume(&mut self) -> std::io::Result<()> {
        if !self.suspended {
            return Ok(());
        }
        enable_raw_mode()?;
        let mut out = stdout();
        execute!(out, EnterAlternateScreen, Hide)?;
        out.flush()?;
        enable_terminal_modes(self.options);
        self.terminal.clear()?;
        self.suspended = false;
        Ok(())
    }

    /// Renders a frame inside a synchronized terminal update (`BSU`/`ESU`), optionally clearing
    /// the screen before drawing and running `post_flush` before ending the synchronized block.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised by `ratatui::Terminal::draw`.
    pub fn draw_synchronized<T>(
        &mut self,
        full_repaint: bool,
        render: impl FnOnce(&mut Frame<'_>) -> T,
        post_flush: impl FnOnce(T, &mut DefaultTerminal, &mut Stdout),
    ) -> std::io::Result<()> {
        let mut out = stdout();
        if let Err(err) = execute!(out, BeginSynchronizedUpdate) {
            tracing::warn!(error = %err, "failed to begin synchronized terminal update");
        }
        if full_repaint && let Err(err) = self.terminal.clear() {
            tracing::warn!(error = %err, "failed to clear terminal before full repaint");
        }
        let mut render_out = None;
        let result = self
            .terminal
            .draw(|frame| {
                render_out = Some(render(frame));
            })
            .map(|_| ());
        if result.is_ok()
            && let Some(data) = render_out
        {
            post_flush(data, &mut self.terminal, &mut out);
        }
        if let Err(err) = execute!(out, EndSynchronizedUpdate) {
            tracing::warn!(error = %err, "failed to end synchronized terminal update");
        }
        result
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        if let Ok(mut guard) = ACTIVE_UI_THREAD.lock() {
            *guard = None;
        }
        if !self.suspended {
            disable_terminal_modes();
            ratatui::restore();
        }
    }
}

fn enable_terminal_modes(options: TerminalOptions) {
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
    let _ =
        apply_steady_cursor_if_requested(options.reduced_motion, &CURSOR_STYLE_MODIFIED, |style| {
            execute!(stdout(), style)
        });
}

fn disable_terminal_modes() {
    crate::notify::reset_window_title_if_modified();
    let _ =
        reset_cursor_style_if_modified(&CURSOR_STYLE_MODIFIED, |style| execute!(stdout(), style));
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

fn apply_steady_cursor_if_requested(
    reduced_motion: bool,
    modified: &AtomicBool,
    emit: impl FnOnce(SetCursorStyle) -> std::io::Result<()>,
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

fn reset_cursor_style_if_modified(
    modified: &AtomicBool,
    emit: impl FnOnce(SetCursorStyle) -> std::io::Result<()>,
) -> bool {
    if !modified.swap(false, Ordering::AcqRel) {
        return false;
    }
    if let Err(err) = emit(SetCursorStyle::DefaultUserShape) {
        tracing::warn!(error = %err, "failed to reset cursor style");
    }
    true
}

#[cfg(windows)]
fn enable_mouse_tracking() -> std::io::Result<()> {
    // On Windows, crossterm reads Win32 `MOUSE_EVENT_RECORD` via `SetConsoleMode(ENABLE_MOUSE_INPUT)`
    // rather than VT escape sequences; `EnableMouseCapture` delegates to WinAPI and never emits `?1003h`.
    execute!(stdout(), EnableMouseCapture)
}

#[cfg(not(windows))]
fn enable_mouse_tracking() -> std::io::Result<()> {
    // Normal click/wheel + SGR extended coordinates only (`?1000h ?1006h`). `crossterm`'s
    // `EnableMouseCapture` additionally enables `?1003h` any-motion tracking, which floods
    // terminals like Warp with one event per cursor pixel under load.
    let mut out = stdout();
    write!(out, "\x1b[?1000h\x1b[?1006h")?;
    out.flush()
}

#[cfg(windows)]
fn disable_mouse_tracking() -> std::io::Result<()> {
    execute!(stdout(), DisableMouseCapture)
}

#[cfg(not(windows))]
fn disable_mouse_tracking() -> std::io::Result<()> {
    let mut out = stdout();
    write!(out, "\x1b[?1006l\x1b[?1000l")?;
    out.flush()
}
