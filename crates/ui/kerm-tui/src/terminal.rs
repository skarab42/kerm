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
    io::{Stdout, Write, stdout},
    sync::Mutex,
    thread::ThreadId,
    time::Duration,
};

use crossterm::{
    cursor::{Hide, Show},
    execute,
    terminal::{
        BeginSynchronizedUpdate, EndSynchronizedUpdate, EnterAlternateScreen, LeaveAlternateScreen,
        disable_raw_mode, enable_raw_mode,
    },
};
use ratatui::{DefaultTerminal, Frame};

use self::modes::{
    disable_mouse_tracking, disable_terminal_modes, enable_mouse_tracking, enable_terminal_modes,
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

static ACTIVE_UI_THREAD: Mutex<Option<ThreadId>> = Mutex::new(None);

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

/// RAII terminal session managing Ratatui raw/alternate screen and active terminal protocol modes.
///
/// Manages bracketed paste, focus tracking, mouse capture, Kitty Keyboard Protocol, Mode 2027
/// (Unicode Core), `OSC 9;4` progress teardown reset, and optional steady cursor style.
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
    /// Disables terminal modes (progress bar reset, window title reset, cursor style, Mode 2027,
    /// Kitty keyboard flags, mouse capture, focus reporting, bracketed paste), leaves the
    /// alternate screen, restores cursor visibility, disables raw mode, and flushes stdout.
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
        self.suspended = false;
        let mut out = stdout();
        execute!(out, EnterAlternateScreen, Hide)?;
        out.flush()?;
        enable_terminal_modes(self.options);
        self.terminal.clear()?;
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
