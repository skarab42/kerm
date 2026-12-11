//! Single-line `String` editing helpers (used by modal inputs, onboarding, and filter boxes).

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui_textarea::TextArea;

/// Sanitizes pasted `text` for a single-line input buffer (stripping ANSI/OSC escape sequences
/// and control characters) and appends it to `buf`, optionally trimming surrounding whitespace.
pub fn apply_line_paste(buf: &mut String, text: &str, trim: bool) {
    let cleaned = crate::sanitize_terminal_text(text);
    let slice = if trim {
        cleaned.trim()
    } else {
        cleaned.as_str()
    };
    buf.push_str(slice);
}

/// Normalizes `\r\n` and `\r` line endings to `\n`, strips ANSI/OSC escape sequences and
/// control characters while preserving newlines, and inserts the result into `textarea`.
pub fn apply_composer_paste(textarea: &mut TextArea<'_>, text: &str) {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let cleaned = crate::sanitize_multiline_text(&normalized);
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
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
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
