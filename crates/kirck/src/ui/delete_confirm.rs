//! Centered Charm-styled confirmation modal for deleting an own post (`d`).

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph, Wrap},
};
use rust_i18n::t;

use super::{overlays::centered_rect, sidebar::truncate_to_width};
use crate::{
    state::{AppState, DeleteConfirmState},
    ui::build_help_bar_line,
};

/// Renders the delete-post confirmation modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    confirm: &DeleteConfirmState,
) {
    let theme = &state.theme;
    let modal = centered_rect(area, 56, 9);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    state.layout.set(regions);
    frame.render_widget(Clear, modal);

    let title = format!(" {} ", t!("delete_confirm.title"));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(theme.error))
        .padding(Padding::new(2, 2, 1, 0))
        .title(Span::styled(
            title,
            Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);
    render_modal_body(frame, inner, &state.theme, confirm);
}

fn render_modal_body(
    frame: &mut Frame<'_>,
    inner: Rect,
    theme: &crate::theme::Theme,
    confirm: &DeleteConfirmState,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // prompt
            Constraint::Length(1), // spacing
            Constraint::Min(1),    // preview
            Constraint::Length(1), // spacing
            Constraint::Length(1), // footer hint
        ])
        .split(inner);

    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            t!("delete_confirm.prompt").into_owned(),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ))),
        chunks[0],
    );

    let max_preview = usize::from(chunks[2].width).saturating_sub(4);
    let snippet = truncate_to_width(&confirm.preview, max_preview);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("▎ ", Style::default().fg(theme.error)),
            Span::styled(snippet, Style::default().fg(theme.text_muted)),
        ]))
        .wrap(Wrap { trim: false }),
        chunks[2],
    );

    let footer = build_help_bar_line(
        &[
            ("↵", &t!("delete_confirm.confirm")),
            ("Esc", &t!("switcher.cancel")),
        ],
        theme,
    );
    frame.render_widget(Paragraph::new(footer), chunks[4]);
}
