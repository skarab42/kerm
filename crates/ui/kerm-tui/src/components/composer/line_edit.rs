//! Single-line `String` editing helpers (used by modal inputs, onboarding, and filter boxes).

use ratatui_textarea::{Input, Key as TextAreaKey, TextArea};
use termina::event::{KeyCode, KeyEvent, KeyEventKind, Modifiers};

/// Converts a [`termina::event::KeyEvent`] into a [`ratatui_textarea::Input`].
#[must_use]
pub(super) fn key_event_to_textarea_input(key: KeyEvent) -> Input {
    if key.kind == KeyEventKind::Release {
        return Input::default();
    }
    let ctrl = key.modifiers.contains(Modifiers::CONTROL);
    let alt = key.modifiers.contains(Modifiers::ALT);
    if key.code == KeyCode::BackTab {
        return Input {
            key: TextAreaKey::Tab,
            ctrl,
            alt,
            shift: true,
        };
    }
    let mapped = match key.code {
        KeyCode::Char(c) => TextAreaKey::Char(c),
        KeyCode::Backspace => TextAreaKey::Backspace,
        KeyCode::Enter => TextAreaKey::Enter,
        KeyCode::Left => TextAreaKey::Left,
        KeyCode::Right => TextAreaKey::Right,
        KeyCode::Up => TextAreaKey::Up,
        KeyCode::Down => TextAreaKey::Down,
        KeyCode::Tab => TextAreaKey::Tab,
        KeyCode::Delete => TextAreaKey::Delete,
        KeyCode::Home => TextAreaKey::Home,
        KeyCode::End => TextAreaKey::End,
        KeyCode::PageUp => TextAreaKey::PageUp,
        KeyCode::PageDown => TextAreaKey::PageDown,
        KeyCode::Escape => TextAreaKey::Esc,
        KeyCode::Function(n) => TextAreaKey::F(n),
        _ => TextAreaKey::Null,
    };
    Input {
        key: mapped,
        ctrl,
        alt,
        shift: key.modifiers.contains(Modifiers::SHIFT),
    }
}

/// Sanitizes pasted `text` for a single-line buffer, preserving Unicode while stripping escapes.
///
/// Optionally trims surrounding whitespace before appending to `buf`.
pub fn apply_line_paste(buf: &mut String, text: &str, trim: bool) {
    let cleaned = crate::sanitize_pasted_text(text, false);
    let slice = if trim {
        cleaned.trim()
    } else {
        cleaned.as_str()
    };
    buf.push_str(slice);
}

/// Sanitizes pasted `text` for a multi-line composer and inserts it into `textarea`.
///
/// Normalizes `\r\n` and `\r` to `\n`, strips ANSI/OSC escapes and control characters, and
/// preserves legitimate Unicode.
pub fn apply_composer_paste(textarea: &mut TextArea<'_>, text: &str) {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let cleaned = crate::sanitize_pasted_text(&normalized, true);
    textarea.insert_str(&cleaned);
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Deletes the previous word (including any trailing whitespace) from a single-line input buffer.
pub(super) fn delete_prev_word(buf: &mut String) {
    let trimmed = buf.trim_end();
    let Some(last) = trimmed.chars().next_back() else {
        buf.clear();
        return;
    };
    let remaining = if is_word_char(last) {
        trimmed.trim_end_matches(is_word_char)
    } else {
        trimmed.trim_end_matches(|c: char| !is_word_char(c) && !c.is_whitespace())
    };
    let cut = remaining.len();
    buf.truncate(cut);
}

/// Applies a single-line editing [`KeyEvent`] to a `String` buffer.
///
/// Handles `Ctrl+U` (clear), `Backspace` / `\x7f` (with `Alt`/`Ctrl` deleting the previous word),
/// and printable character insertion. Ignores key releases and other keys. Returns `true` when
/// the event was handled.
pub fn apply_line_key(buf: &mut String, key: KeyEvent) -> bool {
    if key.kind == KeyEventKind::Release {
        return false;
    }
    let ctrl = key.modifiers.contains(Modifiers::CONTROL);
    let alt = key.modifiers.contains(Modifiers::ALT);
    if ctrl && key.code == KeyCode::Char('u') {
        buf.clear();
        return true;
    }
    match key.code {
        KeyCode::Backspace | KeyCode::Char('\x7f') => {
            if alt || ctrl {
                delete_prev_word(buf);
            } else {
                buf.pop();
            }
            true
        }
        KeyCode::Char(ch) if !ctrl && !alt && !ch.is_control() => {
            buf.push(ch);
            true
        }
        _ => false,
    }
}
