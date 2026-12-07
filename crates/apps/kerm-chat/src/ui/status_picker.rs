//! Centered Charm-styled `/status` presence modal picker.

use kerm_chat_api::models::user::PresenceState;
use kerm_tui::Theme;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph},
};
use rust_i18n::t;

use super::overlays::centered_rect;
use crate::{
    state::{AppState, StatusPickerState},
    ui::{presence_dot, render_modal_footer},
};

/// Renders the `/status` presence picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: StatusPickerState,
) {
    let modal_height = u16::try_from(PresenceState::STANDARD.len().saturating_add(8)).unwrap_or(12);
    let modal = centered_rect(area, 52, modal_height);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    state.layout.set(regions);
    frame.render_widget(Clear, modal);

    let title = format!(" {} ", t!("status_picker.title"));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(state.theme.border_style(true))
        .padding(Padding::new(2, 2, 1, 0))
        .title(Span::styled(title, state.theme.title_style(true)));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4), // status list
            Constraint::Length(1), // breathing space
            Constraint::Length(1), // active custom status or tip
            Constraint::Length(1), // breathing space
            Constraint::Length(1), // footer hint
        ])
        .split(inner);

    let mut regions = state.layout.get();
    regions.status_list = chunks[0];
    state.layout.set(regions);

    let current = state.me.as_ref().and_then(|me| state.statuses.get(&me.id));
    let lines: Vec<Line<'static>> = PresenceState::STANDARD
        .iter()
        .enumerate()
        .map(|(idx, status)| {
            status_row_line(
                status,
                idx == picker.selected,
                current == Some(status),
                &state.theme,
            )
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), chunks[0]);
    render_custom_status_row(frame, chunks[2], state);
    render_status_footer(frame, chunks[4], state);
}

fn render_custom_status_row(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let line = state.my_custom_status.as_ref().map_or_else(
        || {
            Line::from(Span::styled(
                format!("  {}", t!("status_picker.hint_custom")),
                Style::default().fg(state.theme.text_muted),
            ))
        },
        |custom| {
            let preview = super::footer::format_custom_status_preview(
                custom,
                usize::from(area.width).saturating_sub(4),
            );
            Line::from(Span::styled(
                format!("  {preview}"),
                Style::default().fg(state.theme.accent_secondary),
            ))
        },
    );
    frame.render_widget(Paragraph::new(line), area);
}

fn render_status_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let apply = t!("theme_picker.apply");
    let cancel = t!("switcher.cancel");
    if state.my_custom_status.is_some() {
        let clear = t!("status_picker.clear_custom");
        render_modal_footer(
            frame,
            area,
            &[("↵", &apply), ("x", &clear), ("Esc", &cancel)],
            state,
        );
    } else {
        let nav = t!("help.nav");
        render_modal_footer(
            frame,
            area,
            &[("↑/↓", &nav), ("↵", &apply), ("Esc", &cancel)],
            state,
        );
    }
}

fn status_row_line(
    status: &PresenceState,
    selected: bool,
    is_current: bool,
    theme: &Theme,
) -> Line<'static> {
    let (dot, dot_color) = presence_dot(Some(status), theme);
    let marker = if selected { "▸ " } else { "  " };
    let label = presence_label(status);
    let name_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };

    let mut spans = vec![
        Span::styled(marker.to_owned(), name_style),
        Span::styled(format!("{dot} "), Style::default().fg(dot_color)),
        Span::styled(label, name_style),
    ];
    if is_current {
        spans.push(Span::styled(
            format!("  ({})", t!("theme_picker.current")),
            Style::default().fg(theme.text_muted),
        ));
    }
    Line::from(spans)
}

fn presence_label(status: &PresenceState) -> String {
    match status {
        PresenceState::Online => t!("status.presence_online").into_owned(),
        PresenceState::Away => t!("status.presence_away").into_owned(),
        PresenceState::Dnd => t!("status.presence_dnd").into_owned(),
        PresenceState::Offline => t!("status.presence_offline").into_owned(),
        PresenceState::Other(raw) => raw.clone(),
    }
}
