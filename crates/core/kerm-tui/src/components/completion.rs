//! Shared Charm slash-command completion strip and inline ghost-text widgets.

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

/// Renders the dim inline ghost-text suffix at the end of a single-line composer when the
/// cursor is at the end of the line.
pub fn render_ghost_text(
    frame: &mut Frame<'_>,
    textarea_area: Rect,
    textarea: &TextArea<'_>,
    completions: &[SlashCompletion],
    theme: &Theme,
) {
    if textarea.lines().len() != 1 {
        return;
    }
    let line = textarea.lines()[0].as_str();
    let col = textarea.cursor().1;
    if col < line.chars().count() {
        return;
    }
    let Some(suffix) = ghost_suffix(line, completions) else {
        return;
    };
    let offset = u16::try_from(Span::raw(line).width().saturating_add(1)).unwrap_or(u16::MAX);
    if offset >= textarea_area.width {
        return;
    }
    let ghost_area = Rect::new(
        textarea_area.x.saturating_add(offset),
        textarea_area.y,
        textarea_area.width.saturating_sub(offset),
        1,
    );
    let safe_suffix = sanitize_terminal_text(&suffix);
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
    use ratatui_textarea::TextArea;

    use super::render_ghost_text;
    use crate::{SlashCompletion, Theme};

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
}
