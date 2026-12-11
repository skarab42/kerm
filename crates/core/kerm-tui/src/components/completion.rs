//! Shared slash-command completion strip and inline ghost-text widgets.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};
use ratatui_textarea::TextArea;

use crate::{SlashCompletion, Theme, ghost_suffix, sanitize_terminal_text, truncate_to_width};

/// Clears `area` and renders the inline `[Tab] /cmd  ...` slash-command suggestion strip.
pub fn render_completion_strip(
    frame: &mut Frame<'_>,
    area: Rect,
    current_line: &str,
    completions: &[SlashCompletion],
    theme: &Theme,
) {
    frame.render_widget(Clear, area);
    let mut spans = vec![Span::styled(
        "  [Tab] ",
        Style::default()
            .fg(theme.accent_secondary)
            .add_modifier(Modifier::BOLD),
    )];

    for (idx, item) in completions.iter().take(8).enumerate() {
        if idx > 0 {
            spans.push(Span::raw("  "));
        }
        let is_active = item.insert == current_line
            || (idx == 0 && !completions.iter().any(|c| c.insert == current_line));
        let style = if is_active {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_muted)
        };
        spans.push(Span::styled(sanitize_terminal_text(&item.label), style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// Renders the completion strip into `slot_area` when `completions` is non-empty.
///
/// Returns the `y` coordinate immediately above the strip (or the bottom of `slot_area` when
/// empty) for stacking floating toast banners.
pub fn render_completion_slot(
    frame: &mut Frame<'_>,
    slot_area: Rect,
    textarea: &TextArea<'_>,
    completions: &[SlashCompletion],
    theme: &Theme,
) -> u16 {
    if completions.is_empty() {
        return slot_area.y.saturating_add(slot_area.height);
    }
    let strip_area = Rect::new(slot_area.x, slot_area.y, slot_area.width, 1);
    let current = textarea.lines().first().map_or("", String::as_str);
    render_completion_strip(frame, strip_area, current, completions, theme);
    strip_area.y
}

/// Active inline ghost-text completion eligible for rendering or right-arrow acceptance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveGhost<'a> {
    /// Current single-line composer text.
    pub line: &'a str,
    /// Dimmed suffix extending `line`.
    pub suffix: String,
    /// Full replacement string from the top completion candidate.
    pub insert: &'a str,
}

/// Resolves the active inline ghost-text completion for a single-line composer when the cursor
/// is at the end of the line.
#[must_use]
pub fn active_ghost_completion<'a>(
    textarea: &'a TextArea<'_>,
    completions: &'a [SlashCompletion],
) -> Option<ActiveGhost<'a>> {
    if textarea.lines().len() != 1 {
        return None;
    }
    let line = textarea.lines()[0].as_str();
    if textarea.cursor().1 < line.chars().count() {
        return None;
    }
    let suffix = ghost_suffix(line, completions)?;
    let insert = completions.first()?.insert.as_str();
    Some(ActiveGhost {
        line,
        suffix,
        insert,
    })
}

/// Renders the dim inline ghost-text suffix at the end of a single-line composer when the
/// cursor is at the end of the line.
pub fn render_ghost_text(
    frame: &mut Frame<'_>,
    textarea_area: Rect,
    textarea: &TextArea<'_>,
    completions: &[SlashCompletion],
    theme: &Theme,
) {
    let Some(ghost) = active_ghost_completion(textarea, completions) else {
        return;
    };
    let offset = u16::try_from(Span::raw(ghost.line).width().saturating_add(1)).unwrap_or(u16::MAX);
    if offset >= textarea_area.width {
        return;
    }
    let ghost_area = Rect::new(
        textarea_area.x.saturating_add(offset),
        textarea_area.y,
        textarea_area.width.saturating_sub(offset),
        1,
    );
    let safe_suffix = sanitize_terminal_text(&ghost.suffix);
    let trimmed = truncate_to_width(&safe_suffix, usize::from(ghost_area.width));
    let span = Span::styled(
        trimmed,
        Style::default()
            .fg(theme.text_muted)
            .add_modifier(Modifier::DIM),
    );
    frame.render_widget(Paragraph::new(Line::from(span)), ghost_area);
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};
    use ratatui_textarea::{CursorMove, TextArea};

    use super::{ActiveGhost, active_ghost_completion, render_completion_slot, render_ghost_text};
    use crate::{SlashCompletion, Theme};

    #[test]
    fn active_ghost_completion_checks_single_line_cursor_end_and_suffix() {
        let completions = vec![SlashCompletion {
            label: "/theme".to_owned(),
            insert: "/theme ".to_owned(),
        }];

        let mut ta = TextArea::default();
        ta.insert_str("/th");
        assert_eq!(
            active_ghost_completion(&ta, &completions),
            Some(ActiveGhost {
                line: "/th",
                suffix: "eme".to_owned(),
                insert: "/theme ",
            })
        );

        // Cursor not at end of line -> ineligible
        ta.move_cursor(CursorMove::Back);
        assert_eq!(active_ghost_completion(&ta, &completions), None);

        // Multi-line buffer -> ineligible
        ta.move_cursor(CursorMove::End);
        ta.insert_newline();
        assert_eq!(active_ghost_completion(&ta, &completions), None);
    }

    #[test]
    fn ghost_text_sanitizes_ansi_escape_sequences() -> Result<(), std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(40, 1))?;
        let mut textarea = TextArea::default();
        textarea.insert_str("/join ");
        let completions = vec![SlashCompletion {
            label: "general".to_owned(),
            insert: "/join \x1b[31mgeneral\x1b[0m".to_owned(),
        }];
        let theme = Theme::monochrome();

        terminal.draw(|frame| {
            render_ghost_text(frame, frame.area(), &textarea, &completions, &theme);
        })?;

        let rendered: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect();
        assert!(rendered.contains("general"));
        assert!(!rendered.contains('\x1b'));
        assert!(!rendered.chars().any(char::is_control));
        Ok(())
    }

    #[test]
    fn render_completion_slot_returns_bottom_when_empty_and_top_when_present()
    -> Result<(), std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(40, 4))?;
        let mut textarea = TextArea::default();
        textarea.insert_str("/he");
        let slot = ratatui::layout::Rect::new(0, 2, 40, 1);
        let theme = Theme::monochrome();
        let completions = vec![SlashCompletion {
            label: "/help".to_owned(),
            insert: "/help".to_owned(),
        }];

        let mut empty_bottom = 0;
        let mut active_bottom = 0;
        terminal.draw(|frame| {
            empty_bottom = render_completion_slot(frame, slot, &textarea, &[], &theme);
            active_bottom = render_completion_slot(frame, slot, &textarea, &completions, &theme);
        })?;
        assert_eq!(empty_bottom, 3);
        assert_eq!(active_bottom, 2);
        Ok(())
    }
}
