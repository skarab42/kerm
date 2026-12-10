//! Open multi-line composer (`  ❯ ` + `ratatui-textarea`) shared across `kerm` TUIs.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use ratatui_textarea::TextArea;

use crate::Theme;

/// Applies a [`KeyEvent`] to a [`TextArea`] composer with cross-platform word deletion.
///
/// Normalizes `Alt+Backspace` (macOS `Option+Backspace`), `Ctrl+Backspace`, `Alt+Delete`, and
/// `Ctrl+Delete` before delegating to [`TextArea::input`]. Returns `true` if the buffer changed.
pub fn apply_composer_key(textarea: &mut TextArea<'_>, key: KeyEvent) -> bool {
    if key.kind == KeyEventKind::Release {
        return false;
    }
    let has_word_mod =
        key.modifiers.contains(KeyModifiers::ALT) || key.modifiers.contains(KeyModifiers::CONTROL);
    if has_word_mod {
        match key.code {
            KeyCode::Backspace | KeyCode::Char('\x7f') => return textarea.delete_word(),
            KeyCode::Delete => return textarea.delete_next_word(),
            _ => {}
        }
    }
    textarea.input(key)
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Deletes the previous word (including any trailing whitespace) from a single-line input buffer.
pub fn delete_prev_word(buf: &mut String) {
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

/// Renders the open composer (`1`-row top/bottom breathing room, 4-col `  ❯ ` prompt,
/// and `textarea`) and returns the inner `textarea` rectangle (for optional ghost completions).
pub fn render_open_composer(
    frame: &mut Frame<'_>,
    area: Rect,
    focused: bool,
    textarea: &TextArea<'_>,
    theme: &Theme,
) -> Rect {
    let inner = Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(2).max(1),
    );
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(4), Constraint::Min(10)])
        .split(inner);

    let prompt_color = if focused {
        theme.accent
    } else {
        theme.text_muted
    };
    let prompt = Line::from(Span::styled(
        "  ❯ ",
        Style::default()
            .fg(prompt_color)
            .add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(Paragraph::new(prompt), cols[0]);
    frame.render_widget(textarea, cols[1]);
    cols[1]
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
    use ratatui_textarea::{CursorMove, TextArea};

    use super::{apply_composer_key, apply_line_key, delete_prev_word};

    #[test]
    fn alt_and_ctrl_backspace_delete_previous_word() {
        let mut ta = TextArea::default();
        ta.insert_str("alpha beta gamma");

        assert!(apply_composer_key(
            &mut ta,
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT)
        ));
        assert_eq!(ta.lines(), &["alpha beta "]);

        assert!(apply_composer_key(
            &mut ta,
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::CONTROL)
        ));
        assert_eq!(ta.lines(), &["alpha "]);

        assert!(apply_composer_key(
            &mut ta,
            KeyEvent::new(KeyCode::Char('\x7f'), KeyModifiers::ALT)
        ));
        assert_eq!(ta.lines(), &[""]);
    }

    #[test]
    fn alt_and_ctrl_delete_remove_next_word() {
        let mut ta = TextArea::default();
        ta.insert_str("one two three");
        ta.move_cursor(CursorMove::Head);

        assert!(apply_composer_key(
            &mut ta,
            KeyEvent::new(KeyCode::Delete, KeyModifiers::ALT)
        ));
        assert_eq!(ta.lines(), &[" two three"]);

        assert!(apply_composer_key(
            &mut ta,
            KeyEvent::new(KeyCode::Delete, KeyModifiers::CONTROL)
        ));
        assert_eq!(ta.lines(), &[" three"]);
    }

    #[test]
    fn plain_backspace_and_ctrl_h_delete_single_char_and_release_is_ignored() {
        let mut ta = TextArea::default();
        ta.insert_str("hello");

        assert!(!apply_composer_key(
            &mut ta,
            KeyEvent::new_with_kind(KeyCode::Backspace, KeyModifiers::ALT, KeyEventKind::Release)
        ));
        assert_eq!(ta.lines(), &["hello"]);

        assert!(apply_composer_key(
            &mut ta,
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)
        ));
        assert_eq!(ta.lines(), &["hell"]);

        assert!(apply_composer_key(
            &mut ta,
            KeyEvent::new(KeyCode::Char('h'), KeyModifiers::CONTROL)
        ));
        assert_eq!(ta.lines(), &["hel"]);
    }

    #[test]
    fn line_key_edits_chars_backspace_word_delete_and_ctrl_u() {
        let mut buf = "hello world  ".to_owned();
        assert!(apply_line_key(
            &mut buf,
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT)
        ));
        assert_eq!(buf, "hello ");

        assert!(apply_line_key(
            &mut buf,
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)
        ));
        assert_eq!(buf, "hello");

        buf.push_str("-test");
        assert!(apply_line_key(
            &mut buf,
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::CONTROL)
        ));
        assert_eq!(buf, "hello-");

        delete_prev_word(&mut buf);
        assert_eq!(buf, "hello");

        buf.push_str(" again");
        assert!(apply_line_key(
            &mut buf,
            KeyEvent::new(KeyCode::Char('\x7f'), KeyModifiers::ALT)
        ));
        assert_eq!(buf, "hello ");

        assert!(apply_line_key(
            &mut buf,
            KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)
        ));
        assert!(apply_line_key(
            &mut buf,
            KeyEvent::new(KeyCode::Char('B'), KeyModifiers::SHIFT)
        ));
        assert_eq!(buf, "hello aB");

        assert!(apply_line_key(
            &mut buf,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)
        ));
        assert_eq!(buf, "");
    }

    #[test]
    fn line_key_rejects_modified_control_and_release_events() {
        let mut buf = "keep".to_owned();

        for key in [
            KeyEvent::new(KeyCode::Char('a'), KeyModifiers::ALT),
            KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL),
            KeyEvent::new(KeyCode::Char('\n'), KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Char('\x07'), KeyModifiers::NONE),
            KeyEvent::new_with_kind(KeyCode::Backspace, KeyModifiers::ALT, KeyEventKind::Release),
            KeyEvent::new_with_kind(
                KeyCode::Char('x'),
                KeyModifiers::NONE,
                KeyEventKind::Release,
            ),
            KeyEvent::new_with_kind(
                KeyCode::Char('u'),
                KeyModifiers::CONTROL,
                KeyEventKind::Release,
            ),
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        ] {
            assert!(!apply_line_key(&mut buf, key), "expected rejected: {key:?}");
        }
        assert_eq!(buf, "keep");
    }

    #[test]
    fn delete_prev_word_handles_punctuation_runs_and_utf8() {
        for (input, expected) in [
            ("https://", "https"),
            ("hello---", "hello"),
            ("foo :: ", "foo "),
            ("---", ""),
            ("   ", ""),
            ("", ""),
        ] {
            let mut buf = input.to_owned();
            delete_prev_word(&mut buf);
            assert_eq!(buf, expected, "input={input:?}");
        }

        let mut utf8 = "café—".to_owned();
        delete_prev_word(&mut utf8);
        assert_eq!(utf8, "café");
        delete_prev_word(&mut utf8);
        assert_eq!(utf8, "");
    }
}
