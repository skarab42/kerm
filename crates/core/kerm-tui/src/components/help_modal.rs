//! Scrollable 2-column `/help` modal shared across all `kerm` TUI applications.

use crossterm::event::KeyEvent;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Padding, Paragraph, Wrap},
};

use crate::{
    ModalFrame, ModalFrameSpec, Theme, build_help_bar_line,
    keymap::{CommonNavAction, DispatchOutcome, Keymap},
    modal_footer_esc_rect, render_modal_frame_with_padding,
};

/// A single titled section inside [`render_help_modal`] (e.g. `KEYBINDINGS` or `SLASH COMMANDS`).
#[derive(Debug, Clone)]
pub struct HelpSection<'a> {
    /// Uppercase section heading.
    pub heading: &'a str,
    /// Two-column `(lhs_key_or_cmd, rhs_description)` rows.
    pub rows: Vec<(String, String)>,
}

/// Localized footer labels for [`render_help_modal`].
#[derive(Debug, Clone, Copy)]
pub struct HelpModalLabels<'a> {
    /// Modal window title.
    pub title: &'a str,
    /// Scroll hint label (shown only when content overflows vertically).
    pub scroll: &'a str,
    /// Close hint label (`Esc` / `↵`).
    pub close: &'a str,
}

/// Action outcome produced by [`handle_help_modal_key`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpModalOutcome {
    /// Updated vertical scroll offset (clamped to `max_scroll`).
    Scroll(u16),
    /// User dismissed the modal (`Esc`, `Enter`, or `q`).
    Close,
    /// Key was not handled by the help modal.
    Unhandled,
}

/// Processes a keyboard event for the `/help` modal using the active [`CommonNavAction`] keymap.
pub fn handle_help_modal_key(
    nav: &mut Keymap<CommonNavAction>,
    scroll: u16,
    max_scroll: u16,
    key: KeyEvent,
) -> HelpModalOutcome {
    match nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Cancel | CommonNavAction::Confirm) => {
            HelpModalOutcome::Close
        }
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => {
            HelpModalOutcome::Scroll(scroll.saturating_sub(1))
        }
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => {
            HelpModalOutcome::Scroll(scroll.saturating_add(1).min(max_scroll))
        }
        DispatchOutcome::Matched(CommonNavAction::PageUp) => {
            HelpModalOutcome::Scroll(scroll.saturating_sub(6))
        }
        DispatchOutcome::Matched(CommonNavAction::PageDown) => {
            HelpModalOutcome::Scroll(scroll.saturating_add(6).min(max_scroll))
        }
        DispatchOutcome::Matched(CommonNavAction::HalfPageUp) => {
            HelpModalOutcome::Scroll(scroll.saturating_sub(3))
        }
        DispatchOutcome::Matched(CommonNavAction::HalfPageDown) => {
            HelpModalOutcome::Scroll(scroll.saturating_add(3).min(max_scroll))
        }
        DispatchOutcome::Matched(CommonNavAction::JumpTop) => HelpModalOutcome::Scroll(0),
        DispatchOutcome::Matched(CommonNavAction::JumpBottom) => {
            HelpModalOutcome::Scroll(max_scroll)
        }
        DispatchOutcome::Matched(_) | DispatchOutcome::Pending(_) | DispatchOutcome::Unmatched => {
            HelpModalOutcome::Unhandled
        }
    }
}

/// Computes the next vertical scroll offset for a mouse wheel step (`3` lines, clamped to `max_scroll`).
#[must_use]
pub const fn scroll_help_modal(scroll: u16, max_scroll: u16, up: bool) -> u16 {
    if up {
        scroll.saturating_sub(3)
    } else {
        let next = scroll.saturating_add(3);
        if next < max_scroll { next } else { max_scroll }
    }
}

/// Recorded layout geometry returned by [`render_help_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HelpModalLayout {
    /// Outer modal bounds.
    pub modal: Rect,
    /// Maximum vertical scroll offset for clamping `↑`/`↓`.
    pub max_scroll: u16,
    /// Hit-rect of the `[Esc]` close cue in the footer.
    pub cancel_btn: Option<Rect>,
}

/// Renders the canonical scrollable 2-column `/help` modal.
pub fn render_help_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    content: (&[HelpSection<'_>], u16),
    labels: &HelpModalLabels<'_>,
    theme: &Theme,
) -> HelpModalLayout {
    let (sections, scroll) = content;
    let ModalFrame { outer, inner } = render_modal_frame_with_padding(
        frame,
        area,
        ModalFrameSpec {
            size: (76, 22),
            padding: Padding::new(2, 2, 0, 0),
            title: labels.title,
            border_style: None,
        },
        theme,
    );

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(4), Constraint::Length(1)])
        .split(inner);

    let lines = build_help_lines(sections, theme);
    let body = Paragraph::new(lines).wrap(Wrap { trim: false });
    let total_rows = u16::try_from(body.line_count(chunks[0].width)).unwrap_or(u16::MAX);
    let max_scroll = total_rows.saturating_sub(chunks[0].height);
    frame.render_widget(body.scroll((scroll.min(max_scroll), 0)), chunks[0]);

    let bindings: Vec<(&str, &str)> = if max_scroll > 0 {
        vec![
            ("↑/↓", labels.scroll),
            ("Esc", labels.close),
            ("↵", labels.close),
        ]
    } else {
        vec![("Esc", labels.close), ("↵", labels.close)]
    };
    let cancel_btn = modal_footer_esc_rect(chunks[1], &bindings);
    frame.render_widget(
        Paragraph::new(build_help_bar_line(&bindings, theme)),
        chunks[1],
    );

    HelpModalLayout {
        modal: outer,
        max_scroll,
        cancel_btn,
    }
}

fn build_help_lines(sections: &[HelpSection<'_>], theme: &Theme) -> Vec<Line<'static>> {
    const MIN_LHS_WIDTH: usize = 19;
    const MIN_COL_GAP: usize = 2;

    let mut lines = Vec::new();
    for (idx, section) in sections.iter().enumerate() {
        if idx > 0 {
            lines.push(Line::raw(""));
        }
        lines.push(Line::from(Span::styled(
            section.heading.to_owned(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )));
        for (lhs, rhs) in &section.rows {
            let pad = MIN_LHS_WIDTH
                .saturating_sub(Span::raw(lhs.as_str()).width())
                .max(MIN_COL_GAP);
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{lhs}{}", " ".repeat(pad)),
                    Style::default()
                        .fg(theme.accent_secondary)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(rhs.clone(), Style::default().fg(theme.text)),
            ]));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::{Terminal, backend::TestBackend};

    use super::{
        HelpModalLabels, HelpModalOutcome, HelpSection, handle_help_modal_key, render_help_modal,
        scroll_help_modal,
    };
    use crate::{
        Theme, ThemePreset,
        keymap::{CommonKeymap, KeymapPreset},
    };

    const fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn close_keys_return_close() {
        let mut nav = CommonKeymap::from_preset(KeymapPreset::Default).nav;
        for code in [KeyCode::Esc, KeyCode::Enter, KeyCode::Char('q')] {
            assert_eq!(
                handle_help_modal_key(&mut nav, 4, 10, key(code)),
                HelpModalOutcome::Close
            );
        }
    }

    #[test]
    fn line_and_page_scroll_clamp_to_bounds() {
        let mut nav = CommonKeymap::from_preset(KeymapPreset::Default).nav;
        assert_eq!(
            handle_help_modal_key(&mut nav, 0, 10, key(KeyCode::Up)),
            HelpModalOutcome::Scroll(0)
        );
        assert_eq!(
            handle_help_modal_key(&mut nav, 3, 10, key(KeyCode::Char('k'))),
            HelpModalOutcome::Scroll(2)
        );
        assert_eq!(
            handle_help_modal_key(&mut nav, 9, 10, key(KeyCode::Down)),
            HelpModalOutcome::Scroll(10)
        );
        assert_eq!(
            handle_help_modal_key(&mut nav, 10, 10, key(KeyCode::Char('j'))),
            HelpModalOutcome::Scroll(10)
        );
        assert_eq!(
            handle_help_modal_key(&mut nav, 4, 10, key(KeyCode::PageUp)),
            HelpModalOutcome::Scroll(0)
        );
        assert_eq!(
            handle_help_modal_key(&mut nav, 7, 10, key(KeyCode::PageDown)),
            HelpModalOutcome::Scroll(10)
        );
        assert_eq!(
            handle_help_modal_key(&mut nav, 4, 10, key(KeyCode::Char('x'))),
            HelpModalOutcome::Unhandled
        );
    }

    #[test]
    fn wheel_scroll_steps_by_three_and_clamps() {
        assert_eq!(scroll_help_modal(2, 10, true), 0);
        assert_eq!(scroll_help_modal(5, 10, true), 2);
        assert_eq!(scroll_help_modal(5, 10, false), 8);
        assert_eq!(scroll_help_modal(9, 10, false), 10);
        assert_eq!(scroll_help_modal(u16::MAX, 10, false), 10);
    }

    #[test]
    fn handle_help_modal_key_supports_vim_chords_and_half_page() {
        let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
        assert_eq!(
            handle_help_modal_key(
                &mut vim.nav,
                5,
                20,
                KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL)
            ),
            HelpModalOutcome::Scroll(8)
        );
        assert_eq!(
            handle_help_modal_key(
                &mut vim.nav,
                5,
                20,
                KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)
            ),
            HelpModalOutcome::Scroll(2)
        );
        assert_eq!(
            handle_help_modal_key(&mut vim.nav, 5, 20, key(KeyCode::Char('g'))),
            HelpModalOutcome::Unhandled
        );
        assert_eq!(
            handle_help_modal_key(&mut vim.nav, 5, 20, key(KeyCode::Char('g'))),
            HelpModalOutcome::Scroll(0)
        );
        assert_eq!(
            handle_help_modal_key(&mut vim.nav, 5, 20, key(KeyCode::Char('G'))),
            HelpModalOutcome::Scroll(20)
        );
    }

    #[test]
    fn render_help_modal_separates_wide_lhs_and_rhs_by_at_least_two_spaces()
    -> Result<(), std::convert::Infallible> {
        let wide_keys_lhs = "↵/t · F2/Delete/r/Ctrl+Shift+C/b/g";
        let wide_keys_rhs = "Message actions";
        let wide_cmd_lhs = "/keymap [preset|edit|reload]";
        let wide_cmd_rhs = "Switch keymap preset";
        let sections = [
            HelpSection {
                heading: "KEYBINDINGS",
                rows: vec![(wide_keys_lhs.to_owned(), wide_keys_rhs.to_owned())],
            },
            HelpSection {
                heading: "SLASH COMMANDS",
                rows: vec![
                    (wide_cmd_lhs.to_owned(), wide_cmd_rhs.to_owned()),
                    ("/help".to_owned(), "Show help".to_owned()),
                ],
            },
        ];
        let labels = HelpModalLabels {
            title: "Help",
            scroll: "scroll",
            close: "close",
        };
        let theme = Theme::from_preset(ThemePreset::default());
        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
        let _frame = terminal.draw(|frame| {
            let _ = render_help_modal(frame, frame.area(), (&sections, 0), &labels, &theme);
        })?;
        let buf = terminal.backend().buffer();
        let rows: Vec<String> = (0..buf.area.height)
            .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect())
            .collect();
        assert!(
            rows.iter()
                .any(|row| row.contains(&format!("{wide_keys_lhs}  {wide_keys_rhs}"))),
            "expected >= 2 spaces between wide keybinding lhs and rhs, got:\n{}",
            rows.join("\n")
        );
        assert!(
            rows.iter()
                .any(|row| row.contains(&format!("{wide_cmd_lhs}  {wide_cmd_rhs}"))),
            "expected >= 2 spaces between wide slash command lhs and rhs, got:\n{}",
            rows.join("\n")
        );
        assert!(
            rows.iter()
                .any(|row| row.contains("/help              Show help")),
            "expected short lhs padded to 19 cells, got:\n{}",
            rows.join("\n")
        );
        Ok(())
    }
}
