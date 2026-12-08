//! Rounded Charm single-line input box with `▌` accent cursor and optional secret masking.

use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
};

use crate::{Theme, sanitize_terminal_text};

/// Rendering parameters for [`render_input_box`].
#[derive(Debug, Clone, Copy)]
pub struct InputBoxProps<'a> {
    /// Box title label.
    pub label: &'a str,
    /// Current raw field value (sanitized before display).
    pub value: &'a str,
    /// Placeholder text shown when empty and unfocused (or always when empty for masked inputs).
    pub placeholder: &'a str,
    /// Whether this input box currently holds keyboard focus.
    pub focused: bool,
    /// When `true`, displays `•` glyphs instead of plaintext characters (e.g. API tokens).
    pub masked: bool,
}

/// Renders a `BorderType::Rounded` Charm input box into `area`.
pub fn render_input_box(
    frame: &mut Frame<'_>,
    area: Rect,
    props: &InputBoxProps<'_>,
    theme: &Theme,
) {
    let title_style = if props.focused {
        theme.title_style(true)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme.border_style(props.focused))
        .title(Span::styled(format!(" {} ", props.label), title_style));

    let line = if props.value.is_empty() && (!props.focused || props.masked) {
        Line::from(Span::styled(
            format!(" {}", props.placeholder),
            Style::default().fg(theme.text_muted),
        ))
    } else {
        let display = if props.masked {
            "•".repeat(props.value.chars().count())
        } else {
            sanitize_terminal_text(props.value)
        };
        let fg = if props.masked {
            theme.accent
        } else {
            theme.text
        };
        let mut spans = vec![
            Span::raw(" "),
            Span::styled(display, Style::default().fg(fg)),
        ];
        if props.focused {
            spans.push(Span::styled(
                "▌",
                Style::default().fg(theme.accent_secondary),
            ));
        }
        Line::from(spans)
    };

    frame.render_widget(Paragraph::new(line).block(block), area);
}
