//! Frameless single-line input field with `┃`/`▎` focus bar, `▌` cursor, and optional masking.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{Theme, fill_surface, input_accent_bar, sanitize_terminal_text, tail_to_width};

/// Rendering parameters for [`render_input_box`].
#[derive(Debug, Clone, Copy)]
pub struct InputBoxProps<'a> {
    /// Field label rendered on row 0.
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

/// Renders a frameless 3-row input field into `area`.
///
/// Layout:
/// - Row 0: label styled with [`Theme::title_style`] (`BOLD` / `DIM` in `NO_COLOR`).
/// - Row 1: `surface_input` tonal fill, `┃ ` (focused) or `▎ ` (unfocused) accent bar, value or
///   placeholder, and `▌` cursor when focused.
/// - Row 2: breathing spacer inheriting the underlying surface.
pub fn render_input_box(
    frame: &mut Frame<'_>,
    area: Rect,
    props: &InputBoxProps<'_>,
    theme: &Theme,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let label_style = if theme.monochrome && !props.focused {
        theme.title_style(false).add_modifier(Modifier::DIM)
    } else {
        theme.title_style(props.focused)
    };
    let row0 = Rect::new(area.x, area.y, area.width, 1);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(props.label, label_style))),
        row0,
    );

    if area.height < 2 {
        return;
    }
    let row1 = Rect::new(area.x, area.y.saturating_add(1), area.width, 1);
    fill_surface(frame, row1, theme.surface_input);
    let line = build_input_row_line(props, row1.width, theme);
    frame.render_widget(Paragraph::new(line), row1);
}

fn build_input_row_line(props: &InputBoxProps<'_>, width: u16, theme: &Theme) -> Line<'static> {
    let (accent_glyph, accent_style) = input_accent_bar(props.focused, theme);
    let mut spans = vec![Span::styled(format!("{accent_glyph} "), accent_style)];
    if props.value.is_empty() && (!props.focused || props.masked) {
        spans.push(Span::styled(
            props.placeholder.to_owned(),
            Style::default().fg(theme.text_muted),
        ));
        return Line::from(spans);
    }

    let display = if props.masked {
        "•".repeat(props.value.chars().count())
    } else {
        sanitize_terminal_text(props.value)
    };
    let text_budget = usize::from(width).saturating_sub(2 + usize::from(props.focused));
    let visible = tail_to_width(&display, text_budget);
    let fg = if props.masked {
        theme.accent
    } else {
        theme.text
    };
    spans.push(Span::styled(visible, Style::default().fg(fg)));
    if props.focused {
        let cursor_style = if theme.monochrome {
            Style::default().add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.accent_secondary)
        };
        spans.push(Span::styled("▌", cursor_style));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use ratatui::{
        Terminal,
        backend::TestBackend,
        layout::Rect,
        style::{Color, Modifier, Style},
    };

    use super::{InputBoxProps, render_input_box};
    use crate::{Theme, ThemePreset};

    fn render_row1(props: &InputBoxProps<'_>, width: u16, theme: &Theme) -> String {
        let backend = TestBackend::new(width, 3);
        let mut terminal = Terminal::new(backend).unwrap_or_else(|_| unreachable!());
        let _ = terminal.draw(|f| {
            render_input_box(f, Rect::new(0, 0, width, 3), props, theme);
        });
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        let mut x = 0;
        while x < width {
            let sym = buf[(x, 1)].symbol();
            out.push_str(sym);
            let step = u16::try_from(ratatui::text::Span::raw(sym).width().max(1)).unwrap_or(1);
            x = x.saturating_add(step);
        }
        out
    }

    #[test]
    fn long_url_shows_tail_and_cursor_inside_row() {
        let url = "https://kmeet.infomaniak.com/standup-engineering-sync-token-9876";
        assert_eq!(url.len(), 64);
        let theme = Theme::from_preset(ThemePreset::Charm);
        let row = render_row1(
            &InputBoxProps {
                label: "Room",
                value: url,
                placeholder: "",
                focused: true,
                masked: false,
            },
            40,
            &theme,
        );
        assert!(row.starts_with("┃ "), "expected focused bar in {row:?}");
        assert!(row.contains('…'), "expected ellipsis in {row:?}");
        assert!(
            row.contains("token-9876▌"),
            "expected tail and cursor inside row, got {row:?}"
        );
    }

    #[test]
    fn wide_cjk_and_emoji_input_keeps_tail_and_cursor_inside_row() {
        let wide = "https://example.com/用户/文档/非常长的路径/🚀🎉测试终尾";
        let theme = Theme::from_preset(ThemePreset::Charm);
        let row = render_row1(
            &InputBoxProps {
                label: "URL",
                value: wide,
                placeholder: "",
                focused: true,
                masked: false,
            },
            40,
            &theme,
        );
        assert!(row.starts_with("┃ "), "expected focused bar in {row:?}");
        assert!(row.contains('…'), "expected ellipsis in {row:?}");
        assert!(
            row.contains("🚀🎉测试终尾▌"),
            "expected wide tail and cursor inside row, got {row:?}"
        );
    }

    #[test]
    fn renders_surface_input_and_focus_bar_without_clobbering_row2()
    -> Result<(), std::convert::Infallible> {
        let theme = Theme::from_preset(ThemePreset::Charm);
        let expected_input_bg = theme
            .surface_input
            .unwrap_or_else(|| unreachable!("Charm has surface_input"));
        let mut terminal = Terminal::new(TestBackend::new(30, 3))?;
        terminal.draw(|f| {
            let area = Rect::new(0, 0, 30, 3);
            f.buffer_mut()
                .set_style(area, Style::default().bg(Color::Blue));
            render_input_box(
                f,
                area,
                &InputBoxProps {
                    label: "Token",
                    value: "abc",
                    placeholder: "paste",
                    focused: false,
                    masked: true,
                },
                &theme,
            );
        })?;
        let buf = terminal.backend().buffer();
        assert_eq!(buf[(0, 0)].symbol(), "T");
        assert_eq!(buf[(0, 0)].bg, Color::Blue);
        assert_eq!(buf[(0, 1)].symbol(), "▎");
        assert_eq!(buf[(0, 1)].bg, expected_input_bg);
        assert_eq!(buf[(2, 1)].symbol(), "•");
        assert_eq!(buf[(29, 1)].bg, expected_input_bg);
        assert_eq!(buf[(0, 2)].bg, Color::Blue);
        Ok(())
    }

    #[test]
    fn transparent_and_no_color_modes_stay_frameless_without_painted_bg()
    -> Result<(), std::convert::Infallible> {
        let mut transparent = Theme::from_preset(ThemePreset::Charm);
        transparent.surface_input = None;
        let mut term = Terminal::new(TestBackend::new(24, 3))?;
        term.draw(|f| {
            render_input_box(
                f,
                Rect::new(0, 0, 24, 3),
                &InputBoxProps {
                    label: "Name",
                    value: "general",
                    placeholder: "",
                    focused: true,
                    masked: false,
                },
                &transparent,
            );
        })?;
        let buf = term.backend().buffer();
        assert_eq!(buf[(0, 1)].symbol(), "┃");
        assert_eq!(buf[(0, 1)].bg, Color::Reset);
        assert_eq!(buf[(9, 1)].symbol(), "▌");

        let mono = Theme::monochrome();
        let mut mono_term = Terminal::new(TestBackend::new(24, 3))?;
        mono_term.draw(|f| {
            render_input_box(
                f,
                Rect::new(0, 0, 24, 3),
                &InputBoxProps {
                    label: "Name",
                    value: "",
                    placeholder: "type here",
                    focused: false,
                    masked: false,
                },
                &mono,
            );
        })?;
        let mono_buf = mono_term.backend().buffer();
        assert_eq!(mono_buf[(0, 0)].symbol(), "N");
        assert!(mono_buf[(0, 0)].modifier.contains(Modifier::DIM));
        assert_eq!(mono_buf[(0, 1)].symbol(), "▎");
        assert!(mono_buf[(0, 1)].modifier.contains(Modifier::DIM));
        for cell in mono_buf.content() {
            assert_eq!(cell.fg, Color::Reset);
            assert_eq!(cell.bg, Color::Reset);
        }
        Ok(())
    }
}
