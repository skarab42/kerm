//! Terminal session RAII lifecycle, synchronized drawing, Windows `AltGr` normalization,
//! bounded mouse-wheel burst coalescing, and VT100 render post-passes.

#[cfg(test)]
mod tests;
mod vt_fix;

#[cfg(not(windows))]
use std::io::Write;
use std::{
    io::{Stdout, stdout},
    sync::Mutex,
    thread::ThreadId,
    time::Duration,
};

#[cfg(windows)]
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::{
    event::{
        DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind,
        KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    },
    execute,
    terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
};
use ratatui::{DefaultTerminal, Frame};

pub use self::vt_fix::{
    BorderCell, FrameFixes, RectRowClear, SplitRowReanchor, collect_rect_interior_clears,
    collect_rect_line_tails, collect_split_reanchors, flush_interior_clears, flush_line_tails,
    flush_split_reanchors,
};

static ACTIVE_UI_THREAD: Mutex<Option<ThreadId>> = Mutex::new(None);

/// UI animation / spinner / status tick interval shared across `kerm` TUI runtimes.
pub const UI_TICK_INTERVAL: Duration = Duration::from_millis(150);

/// Extra queued same-direction wheel events applied per frame beyond the triggering one.
///
/// The rest stay queued in `crossterm`'s input buffer for subsequent frames, so trackpad
/// momentum bursts drain at a bounded pace without one unbounded jump or 1-frame-per-tick lag.
pub const MAX_WHEEL_STEPS_PER_FRAME: usize = 6;

/// Upper bound on raw ignored terminal events (e.g. `MouseEventKind::Moved`, `KeyEventKind::Release`)
/// skipped while draining a queued wheel burst so cursor motion cannot spin the drain loop.
pub const MAX_COALESCE_POLLS: usize = 32;

/// RAII terminal session managing Ratatui raw/alternate screen, bracketed paste, and mouse capture.
///
/// Automatically restores terminal state on drop, including during UI-thread panic unwinds.
/// Background-thread panics are logged via `tracing` without corrupting the active alternate screen.
#[expect(
    missing_debug_implementations,
    reason = "wraps ratatui::DefaultTerminal which does not implement Debug"
)]
pub struct TerminalSession {
    terminal: DefaultTerminal,
}

impl TerminalSession {
    /// Enters raw mode, alternate screen, bracketed paste, and mouse capture.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while initializing raw mode or the alternate screen.
    pub fn enter() -> std::io::Result<Self> {
        Self::enter_with_mouse(true)
    }

    /// Enters raw mode, alternate screen, bracketed paste, and optional mouse capture.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised while initializing raw mode or the alternate screen.
    pub fn enter_with_mouse(mouse_capture: bool) -> std::io::Result<Self> {
        Self::enter_with_init(ratatui::try_init, ratatui::try_restore, mouse_capture)
    }

    fn enter_with_init(
        init: impl FnOnce() -> std::io::Result<DefaultTerminal>,
        restore: impl FnOnce() -> std::io::Result<()>,
        mouse_capture: bool,
    ) -> std::io::Result<Self> {
        let prev_hook = std::panic::take_hook();
        let terminal = match init() {
            Ok(terminal) => terminal,
            Err(err) => {
                std::panic::set_hook(prev_hook);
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
        enable_terminal_modes(mouse_capture);
        Ok(Self { terminal })
    }

    /// Dynamically enables or disables terminal mouse capture while the TUI session is active.
    ///
    /// # Errors
    ///
    /// Returns any I/O error raised when toggling mouse tracking on stdout/console.
    pub fn set_mouse_capture(&mut self, enabled: bool) -> std::io::Result<()> {
        if enabled {
            enable_mouse_tracking()
        } else {
            disable_mouse_tracking()
        }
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
        disable_terminal_modes();
        ratatui::restore();
    }
}

fn enable_terminal_modes(mouse_capture: bool) {
    if let Err(err) = execute!(stdout(), EnableBracketedPaste) {
        tracing::warn!(error = %err, "failed to enable bracketed paste");
    }
    if mouse_capture && let Err(err) = enable_mouse_tracking() {
        tracing::warn!(error = %err, "failed to enable mouse tracking");
    }
}

fn disable_terminal_modes() {
    if let Err(err) = disable_mouse_tracking() {
        tracing::warn!(error = %err, "failed to disable mouse tracking");
    }
    if let Err(err) = execute!(stdout(), DisableBracketedPaste) {
        tracing::warn!(error = %err, "failed to disable bracketed paste");
    }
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

/// Normalized terminal event produced by [`map_terminal_event`] for all `kerm` TUI loops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalEvent {
    /// Filtered `Press | Repeat` key event with Windows `AltGr` normalized.
    Key(KeyEvent),
    /// Filtered left-click or vertical wheel scroll mouse event.
    Mouse(MouseEvent),
    /// Bracketed paste payload.
    Paste(String),
    /// Full terminal repaint requested (`F5`, `Ctrl+L`, or `Resize`).
    Redraw,
    /// Input stream closed or errored; caller should exit cleanly.
    Quit,
    /// Unhandled/ignored event (`KeyEventKind::Release`, mouse move, etc.).
    Ignore,
}

/// Maps a raw `crossterm` event stream item into a normalized [`TerminalEvent`].
#[must_use]
pub fn map_terminal_event(maybe_event: Option<std::io::Result<Event>>) -> TerminalEvent {
    match maybe_event {
        Some(Ok(Event::Key(key)))
            if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat)
                && (key.code == KeyCode::F(5)
                    || (key.code == KeyCode::Char('l')
                        && key.modifiers.contains(KeyModifiers::CONTROL))) =>
        {
            TerminalEvent::Redraw
        }
        Some(Ok(Event::Key(key)))
            if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) =>
        {
            TerminalEvent::Key(normalize_altgr_key(key))
        }
        Some(Ok(Event::Mouse(mouse)))
            if matches!(
                mouse.kind,
                MouseEventKind::Down(MouseButton::Left)
                    | MouseEventKind::ScrollUp
                    | MouseEventKind::ScrollDown
            ) =>
        {
            TerminalEvent::Mouse(mouse)
        }
        Some(Ok(Event::Paste(text))) => TerminalEvent::Paste(text),
        Some(Ok(Event::Resize(_, _))) => TerminalEvent::Redraw,
        Some(Err(err)) => {
            tracing::error!(error = %err, "terminal event stream failed");
            TerminalEvent::Quit
        }
        None => TerminalEvent::Quit,
        _ => TerminalEvent::Ignore,
    }
}

/// Strips `CONTROL | ALT` (`AltGr` on Windows European keyboards) from printable character events
/// so text editors do not drop `\`, `@`, `#`, `{`, `}`, `[`, `]`, `|`, or `~`.
#[must_use]
pub fn normalize_altgr_key(mut key: KeyEvent) -> KeyEvent {
    let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;
    if matches!(key.code, KeyCode::Char(_)) && key.modifiers.contains(altgr) {
        key.modifiers.remove(altgr);
    }
    key
}

/// Non-blocking poll of `crossterm`'s shared internal event reader without touching
/// `EventStream`'s background waker.
#[must_use]
pub fn poll_ready_terminal_event() -> Option<TerminalEvent> {
    match crossterm::event::poll(Duration::ZERO) {
        Ok(true) => Some(map_terminal_event(Some(crossterm::event::read()))),
        Ok(false) => None,
        Err(err) => {
            tracing::warn!(error = %err, "failed to poll ready terminal events during wheel coalesce");
            None
        }
    }
}

/// Returns `Some(kind)` when `kind` is a vertical mouse-wheel scroll (`ScrollUp` or `ScrollDown`),
/// or `None` for any other mouse event kind.
#[must_use]
pub const fn wheel_scroll_direction(kind: MouseEventKind) -> Option<MouseEventKind> {
    match kind {
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => Some(kind),
        _ => None,
    }
}

/// Applies up to [`MAX_WHEEL_STEPS_PER_FRAME`] queued same-direction wheel events.
///
/// Ignored events (such as `MouseEventKind::Moved`) are skipped; the first non-matching
/// meaningful event is returned to run on the next loop iteration in order.
pub fn drain_wheel_burst<FNext, FApply>(
    direction: MouseEventKind,
    mut next_ready: FNext,
    mut apply_wheel: FApply,
) -> Option<TerminalEvent>
where
    FNext: FnMut() -> Option<TerminalEvent>,
    FApply: FnMut(MouseEvent),
{
    let mut applied = 0;
    for _ in 0..MAX_COALESCE_POLLS {
        if applied >= MAX_WHEEL_STEPS_PER_FRAME {
            break;
        }
        let Some(event) = next_ready() else {
            break;
        };
        match event {
            TerminalEvent::Mouse(mouse) if mouse.kind == direction => {
                apply_wheel(mouse);
                applied += 1;
            }
            TerminalEvent::Ignore => {}
            other => return Some(other),
        }
    }
    None
}
