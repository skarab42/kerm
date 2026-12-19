//! Rounded single-line input box with `▌` accent cursor and optional secret masking.

use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
};

use crate::{Theme, sanitize_terminal_text, tail_to_width};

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

/// Renders a `BorderType::Rounded` input box into `area`.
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

    let inner_width = usize::from(block.inner(area).width);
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
        let cursor_width = usize::from(props.focused);
        let text_budget = inner_width.saturating_sub(1 + cursor_width);
        let visible = tail_to_width(&display, text_budget);
        let fg = if props.masked {
            theme.accent
        } else {
            theme.text
        };
        let mut spans = vec![
            Span::raw(" "),
            Span::styled(visible, Style::default().fg(fg)),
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

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};

    use super::{InputBoxProps, render_input_box};
    use crate::{Theme, ThemePreset};

    fn render_box(props: &InputBoxProps<'_>, width: u16) -> String {
        let backend = TestBackend::new(width, 3);
        let mut terminal = Terminal::new(backend).unwrap_or_else(|_| unreachable!());
        let theme = Theme::from_preset(ThemePreset::Charm);
        let _ = terminal.draw(|f| {
            render_input_box(f, Rect::new(0, 0, width, 3), props, &theme);
        });
        let buf = terminal.backend().buffer();
        let end_x = width.saturating_sub(1);
        let mut out = String::new();
        let mut x = 1;
        while x < end_x {
            let sym = buf[(x, 1)].symbol();
            out.push_str(sym);
            let step = u16::try_from(ratatui::text::Span::raw(sym).width().max(1)).unwrap_or(1);
            x = x.saturating_add(step);
        }
        out
    }

    #[test]
    fn long_url_shows_tail_and_cursor_inside_inner_rect() {
        let url = "https://kmeet.infomaniak.com/standup-engineering-sync-token-9876";
        assert_eq!(url.len(), 64);
        let inner = render_box(
            &InputBoxProps {
                label: "Room",
                value: url,
                placeholder: "",
                focused: true,
                masked: false,
            },
            40,
        );
        assert!(inner.contains('…'), "expected ellipsis in {inner:?}");
        assert!(
            inner.contains("token-9876▌"),
            "expected tail and cursor inside inner rect, got {inner:?}"
        );
    }

    #[test]
    fn wide_cjk_and_emoji_input_keeps_tail_and_cursor_inside_inner_rect() {
        let wide = "https://example.com/用户/文档/非常长的路径/🚀🎉测试终尾";
        let inner = render_box(
            &InputBoxProps {
                label: "URL",
                value: wide,
                placeholder: "",
                focused: true,
                masked: false,
            },
            40,
        );
        assert!(inner.contains('…'), "expected ellipsis in {inner:?}");
        assert!(
            inner.contains("🚀🎉测试终尾▌"),
            "expected wide tail and cursor inside inner rect, got {inner:?}"
        );
    }
}
