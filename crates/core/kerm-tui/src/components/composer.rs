//! Open Charm-style multi-line composer (`  ❯ ` + `ratatui-textarea`) shared across `kerm` TUIs.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use ratatui_textarea::TextArea;

use crate::Theme;

/// Renders the open Charm composer (`1`-row top/bottom breathing room, 4-col `  ❯ ` prompt,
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
