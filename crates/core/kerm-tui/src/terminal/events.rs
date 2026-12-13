//! Normalized terminal input events, Windows `AltGr` normalization, and bounded mouse-wheel
//! burst coalescing shared across `kerm` TUI loops.

use std::time::Duration;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

/// Extra queued same-direction wheel events applied per frame beyond the triggering one.
///
/// The rest stay queued in `crossterm`'s input buffer for subsequent frames, so trackpad
/// momentum bursts drain at a bounded pace without one unbounded jump or 1-frame-per-tick lag.
pub const MAX_WHEEL_STEPS_PER_FRAME: usize = 6;

/// Upper bound on raw ignored terminal events (e.g. `MouseEventKind::Moved`, `KeyEventKind::Release`)
/// skipped while draining a queued wheel burst so cursor motion cannot spin the drain loop.
pub const MAX_COALESCE_POLLS: usize = 32;

/// Normalized terminal event produced by [`map_terminal_event`] for all `kerm` TUI loops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalEvent {
    /// Filtered `Press | Repeat` key event with Windows `AltGr` normalized.
    Key(KeyEvent),
    /// Filtered left-click or vertical wheel scroll mouse event.
    Mouse(MouseEvent),
    /// Bracketed paste payload.
    Paste(String),
    /// Terminal window or pane regained focus (`CSI I`).
    FocusGained,
    /// Terminal window or pane lost focus (`CSI O`).
    FocusLost,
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
        Some(Ok(Event::FocusGained)) => TerminalEvent::FocusGained,
        Some(Ok(Event::FocusLost)) => TerminalEvent::FocusLost,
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
