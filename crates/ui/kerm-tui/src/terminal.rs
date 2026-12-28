//! Terminal session RAII lifecycle, synchronized drawing, Windows `AltGr` normalization,
//! bounded mouse-wheel burst coalescing, native progress reporting, and VT100 render post-passes.

mod background;
mod capabilities;
mod events;
mod modes;
mod progress;
#[cfg(test)]
mod tests;
mod vt_fix;

use std::{
    io::{self, Stdout, Write, stdout},
    sync::atomic::Ordering,
    time::Duration,
};

use ratatui::{Frame, Terminal, backend::TerminaBackend};
use termina::{
    EventReader, EventStream, OneBased, PlatformTerminal, Terminal as _,
    escape::csi::{Csi, Cursor, DecPrivateModeCode},
};

use self::modes::{
    ACTIVE_UI_THREAD, PANIC_RESTORED, dec_reset, dec_set, disable_terminal_modes,
    enable_terminal_modes, install_ui_panic_hook, leave_alternate_screen_stdout,
    set_alternate_screen, set_mouse_tracking, should_teardown_on_drop,
};
pub use self::{
    background::{
        encode_osc11_background, reset_terminal_background_if_modified, sync_terminal_background,
    },
    capabilities::TerminalCapabilities,
    events::{
        MAX_COALESCE_POLLS, MAX_WHEEL_STEPS_PER_FRAME, TerminalEvent, drain_wheel_burst,
        map_terminal_event, normalize_altgr_key, poll_ready_terminal_event, wheel_scroll_direction,
    },
    progress::{
        ProgressGuard, ProgressTracker, TerminalProgress, encode_osc9_progress,
        reset_terminal_progress_if_active, set_terminal_progress,
    },
    vt_fix::{
        BorderCell, FrameFixes, LineTail, RectRowClear, SplitRowReanchor,
        collect_rect_interior_clears, collect_rect_line_tails, collect_split_reanchors,
        flush_interior_clears, flush_line_tails, flush_split_reanchors,
    },
};

/// Ratatui terminal backed by [`termina::PlatformTerminal`].
pub type AppTerminal = Terminal<TerminaBackend<PlatformTerminal>>;

/// UI animation / spinner / status tick interval shared across `kerm` TUI runtimes.
pub const UI_TICK_INTERVAL: Duration = Duration::from_millis(150);

/// Builds a typed `CSI <line>;<col> H` cursor-position sequence from zero-based coordinates.
pub(crate) const fn move_to_csi(col: u16, row: u16) -> Csi {
    let clamped_col = if col == u16::MAX { u16::MAX - 1 } else { col };
    let clamped_row = if row == u16::MAX { u16::MAX - 1 } else { row };
    Csi::Cursor(Cursor::Position {
        line: OneBased::from_zero_based(clamped_row),
        col: OneBased::from_zero_based(clamped_col),
    })
}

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

/// RAII terminal session managing Ratatui's `TerminaBackend`, raw/alternate screen, event reader,
/// and active terminal protocol modes.
///
/// Manages bracketed paste, focus tracking, SGR mouse capture, Kitty Keyboard Protocol, Mode 2027
/// (Unicode Core), Mode 2031 (color-scheme change notifications + initial `CSI ? 996 n` query),
/// `OSC 9;4` progress teardown reset, and optional steady cursor style. Automatically restores
/// terminal state on drop, including during UI-thread panic unwinds. Background-thread panics are
/// logged via `tracing` without corrupting the active alternate screen.
#[derive(Debug)]
pub struct TerminalSession {
    terminal: AppTerminal,
    event_reader: EventReader,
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
    pub fn enter() -> io::Result<Self> {
        Self::enter_with_options(TerminalOptions::default())
    }

    /// Enters raw mode, alternate screen, bracketed paste, and configured terminal options.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while initializing raw mode or the alternate screen.
    pub fn enter_with_options(options: TerminalOptions) -> io::Result<Self> {
        Self::enter_with_init(
            init_termina_terminal,
            leave_alternate_screen_stdout,
            options,
        )
    }

    fn enter_with_init(
        init: impl FnOnce() -> io::Result<(AppTerminal, EventReader)>,
        restore: impl FnOnce() -> io::Result<()>,
        options: TerminalOptions,
    ) -> io::Result<Self> {
        let (mut terminal, event_reader) = match init() {
            Ok(pair) => pair,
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
        if let Ok(mut guard) = ACTIVE_UI_THREAD.lock() {
            *guard = Some(std::thread::current().id());
        }
        PANIC_RESTORED.store(false, Ordering::Release);
        install_ui_panic_hook(terminal.backend_mut().terminal_mut());
        enable_terminal_modes(options);
        Ok(Self {
            terminal,
            event_reader,
            options,
            suspended: false,
        })
    }

    /// Returns a cloneable [`EventReader`] backed by this session's terminal input handle.
    #[must_use]
    pub fn event_reader(&self) -> EventReader {
        self.event_reader.clone()
    }

    /// Creates an async [`EventStream`] backed by this session's terminal input handle.
    #[must_use]
    pub fn event_stream(&self) -> EventStream {
        EventStream::new(self.event_reader.clone(), |_| true)
    }

    /// Non-blocking poll of this session's event reader for wheel-burst coalescing.
    #[must_use]
    pub fn poll_ready_event(&self) -> Option<TerminalEvent> {
        poll_ready_terminal_event(&self.event_reader)
    }

    /// Synchronizes the terminal's native background (`OSC 11` / `OSC 111`) with `surface_base`
    /// while the session is active (no-op while suspended).
    pub fn sync_background(&self, surface_base: Option<ratatui::style::Color>) {
        if !self.suspended {
            sync_terminal_background(surface_base);
        }
    }

    /// Dynamically enables or disables terminal mouse capture while the TUI session is active.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised when toggling mouse tracking on stdout/console.
    pub fn set_mouse_capture(&mut self, enabled: bool) -> io::Result<()> {
        self.options.mouse_capture = enabled;
        set_mouse_tracking(enabled)
    }

    /// Temporarily suspends the TUI session so an interactive child process (e.g. `kerm-meet`)
    /// can own the terminal cleanly.
    ///
    /// Disables terminal modes (progress bar reset, window title reset, cursor style, Mode 2031,
    /// Mode 2027, Kitty keyboard flags, mouse capture, focus reporting, bracketed paste), leaves
    /// the alternate screen, restores cursor visibility, enters cooked mode, and flushes output.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while restoring terminal modes.
    pub fn suspend(&mut self) -> io::Result<()> {
        if self.suspended {
            return Ok(());
        }
        disable_terminal_modes();
        let backend = self.terminal.backend_mut();
        set_alternate_screen(backend, false)?;
        backend.terminal_mut().enter_cooked_mode()?;
        self.suspended = true;
        Ok(())
    }

    /// Resumes a previously suspended TUI session, re-entering raw mode and the alternate screen,
    /// restoring configured input modes, and clearing the terminal buffer for a full repaint.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while re-initializing terminal modes or clearing the screen.
    pub fn resume(&mut self) -> io::Result<()> {
        if !self.suspended {
            return Ok(());
        }
        let backend = self.terminal.backend_mut();
        backend.terminal_mut().enter_raw_mode()?;
        self.suspended = false;
        set_alternate_screen(backend, true)?;
        enable_terminal_modes(self.options);
        self.terminal.clear()?;
        Ok(())
    }

    /// Renders a frame inside a synchronized terminal update (`BSU`/`ESU`, Mode 2026), optionally
    /// clearing the screen before drawing and running `post_flush` before ending the synchronized
    /// block.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised by `ratatui::Terminal::draw`.
    pub fn draw_synchronized<T>(
        &mut self,
        full_repaint: bool,
        render: impl FnOnce(&mut Frame<'_>) -> T,
        post_flush: impl FnOnce(T, &mut AppTerminal, &mut Stdout),
    ) -> io::Result<()> {
        let mut out = stdout();
        let begin_sync = dec_set(DecPrivateModeCode::SynchronizedOutput);
        let end_sync = dec_reset(DecPrivateModeCode::SynchronizedOutput);
        if let Err(err) = write!(out, "{begin_sync}").and_then(|()| out.flush()) {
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
        if let Err(err) = write!(out, "{end_sync}").and_then(|()| out.flush()) {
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
        if should_teardown_on_drop(self.suspended, std::thread::panicking(), &PANIC_RESTORED) {
            disable_terminal_modes();
            let backend = self.terminal.backend_mut();
            if let Err(err) = set_alternate_screen(backend, false) {
                tracing::debug!(error = %err, "failed to leave alternate screen on drop");
            }
            if let Err(err) = backend.terminal_mut().enter_cooked_mode() {
                tracing::debug!(error = %err, "failed to restore cooked mode on drop");
            }
        }
    }
}

fn init_termina_terminal() -> io::Result<(AppTerminal, EventReader)> {
    let mut pt = PlatformTerminal::new()?;
    pt.enter_raw_mode()?;
    set_alternate_screen(&mut pt, true)?;
    let reader = pt.event_reader();
    let backend = TerminaBackend::new(pt);
    let terminal = Terminal::new(backend)?;
    Ok((terminal, reader))
}
