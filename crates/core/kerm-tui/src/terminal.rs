//! Terminal session RAII lifecycle, Windows `AltGr` normalization, and VT100 render post-passes.

use std::{
    io::{Write, stdout},
    sync::Mutex,
    thread::ThreadId,
};

#[cfg(windows)]
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::{
    cursor::MoveTo,
    event::{
        DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind,
        KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    },
    execute, queue,
    terminal::{Clear, ClearType},
};
use ratatui::{
    DefaultTerminal,
    backend::Backend,
    buffer::{Buffer, Cell},
    layout::Rect,
    style::Color,
};

static ACTIVE_UI_THREAD: Mutex<Option<ThreadId>> = Mutex::new(None);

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
    #[must_use]
    pub fn enter() -> Self {
        let prev_hook = std::panic::take_hook();
        let terminal = ratatui::init();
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
        enable_terminal_modes();
        Self { terminal }
    }

    /// Returns a mutable reference to the underlying [`DefaultTerminal`].
    pub const fn terminal_mut(&mut self) -> &mut DefaultTerminal {
        &mut self.terminal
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

fn enable_terminal_modes() {
    if let Err(err) = execute!(stdout(), EnableBracketedPaste) {
        tracing::warn!(error = %err, "failed to enable bracketed paste");
    }
    if let Err(err) = enable_mouse_tracking() {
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

/// Captured right-pane row cells to re-anchor with an explicit `MoveTo` after clearing any
/// stranded or emoji-drifted characters between a left column and a split divider.
#[derive(Debug, Clone)]
pub struct SplitRowReanchor {
    clear_from_x: u16,
    y: u16,
    cells: Vec<(u16, Cell)>,
}

/// Computes `(tail_x, y)` past the last non-blank cell on each row of `rect`.
pub fn collect_rect_line_tails(buf: &Buffer, rect: Rect, tails: &mut Vec<(u16, u16)>) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    for y in rect.y..rect.bottom() {
        let tail_x = row_tail_start(buf, rect, y);
        if tail_x < rect.right() {
            tails.push((tail_x, y));
        }
    }
}

/// Captures split-pane divider + right-pane rows so scrolling the left column or rendering wide
/// emojis never leaves ghost or shifted divider segments.
///
/// Returns `true` when split mode was active.
pub fn collect_split_reanchors(
    buf: &Buffer,
    left: Rect,
    right: Rect,
    reanchors: &mut Vec<SplitRowReanchor>,
) -> bool {
    if left.width == 0 || right.width == 0 || right.x <= left.x {
        return false;
    }
    let divider_x = right.x.saturating_sub(1);
    let left_col = Rect::new(left.x, right.y, left.width, right.height);
    for y in right.y..right.bottom() {
        let clear_from_x = row_tail_start(buf, left_col, y).min(divider_x);
        let right_end_x = row_tail_start(buf, right, y).max(divider_x.saturating_add(1));
        let cells = (divider_x..right_end_x.min(right.right()))
            .map(|x| (x, buf[(x, y)].clone()))
            .collect();
        reanchors.push(SplitRowReanchor {
            clear_from_x,
            y,
            cells,
        });
    }
    true
}

/// Re-anchors split-pane divider + right-pane rows with explicit `MoveTo` and `EL` (`\x1b[K`).
pub fn flush_split_reanchors<B: Backend>(
    reanchors: &[SplitRowReanchor],
    backend: &mut B,
    out: &mut impl Write,
) where
    B::Error: std::fmt::Display,
{
    if reanchors.is_empty() {
        return;
    }
    if let Err(err) = clear_split_rows(reanchors, out) {
        tracing::warn!(error = %err, "failed to clear split-pane reanchor rows");
    }
    if let Err(err) = redraw_split_rows(reanchors, backend) {
        tracing::warn!(error = %err, "failed to redraw split-pane reanchor rows");
    }
}

fn clear_split_rows(reanchors: &[SplitRowReanchor], out: &mut impl Write) -> std::io::Result<()> {
    for row in reanchors {
        queue!(
            out,
            MoveTo(row.clear_from_x, row.y),
            Clear(ClearType::UntilNewLine)
        )?;
    }
    out.flush()
}

fn redraw_split_rows<B: Backend>(
    reanchors: &[SplitRowReanchor],
    backend: &mut B,
) -> Result<(), B::Error> {
    for row in reanchors {
        let iter = row.cells.iter().map(|(x, cell)| (*x, row.y, cell));
        backend.draw(iter)?;
    }
    backend.flush()
}

/// Emits VT100 `EL` (`CSI K`) at each `(tail_x, y)` so `ConPTY`/`xterm.js` never leaves stranded
/// trailing characters after incremental scrolling, without clearing the screen or causing flicker.
pub fn flush_line_tails(tails: &[(u16, u16)], out: &mut impl Write) {
    if tails.is_empty() {
        return;
    }
    for &(tail_x, y) in tails {
        if let Err(err) = queue!(out, MoveTo(tail_x, y), Clear(ClearType::UntilNewLine)) {
            tracing::warn!(error = %err, row = y, "failed to queue line-tail clear");
        }
    }
    if let Err(err) = out.flush() {
        tracing::warn!(error = %err, "failed to flush line-tail clears");
    }
}

fn row_tail_start(buf: &Buffer, rect: Rect, y: u16) -> u16 {
    let mut last_non_blank: Option<u16> = None;
    for x in rect.x..rect.right() {
        let cell = &buf[(x, y)];
        let is_blank = cell.symbol() == " " && cell.bg == Color::Reset && cell.modifier.is_empty();
        if !is_blank {
            last_non_blank = Some(x);
        }
    }
    last_non_blank.map_or(rect.x, |x| x.saturating_add(1))
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::normalize_altgr_key;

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
}
