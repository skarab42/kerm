//! Centered `/status` presence modal picker.

use kerm_chat_api::models::user::PresenceState;
use kerm_tui::{Theme, modal_cancel_key, modal_confirm_key, render_modal_frame};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::{
    format::presence_label,
    keymap::ChatModalAction,
    state::{AppState, StatusPickerState},
    ui::{
        help_bar::{
            ModalNavMode, push_footer_key, render_nav_confirm_cancel_footer,
            render_owned_modal_footer,
        },
        presence_dot,
    },
};

/// Renders the `/status` presence picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: StatusPickerState,
) {
    let modal_height = u16::try_from(PresenceState::STANDARD.len().saturating_add(8)).unwrap_or(12);
    let title = t!("status_picker.title");
    let modal = render_modal_frame(frame, area, (52, modal_height), &title, &state.theme);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4), // status list
            Constraint::Length(1), // breathing space
            Constraint::Length(1), // active custom status or tip
            Constraint::Length(1), // breathing space
            Constraint::Length(1), // footer hint
        ])
        .split(modal.inner);
    super::overlays::record_modal_list_regions(state, modal.outer, chunks[0]);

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
                usize::from(area.width).saturating_sub(2),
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
        let common = &state.keymap.common;
        let mut items = Vec::with_capacity(3);
        push_footer_key(&mut items, modal_confirm_key(common), apply);
        push_footer_key(
            &mut items,
            state
                .keymap
                .modals
                .primary_key(ChatModalAction::ClearCustomStatus),
            t!("status_picker.clear_custom"),
        );
        push_footer_key(&mut items, modal_cancel_key(common), cancel);
        render_owned_modal_footer(frame, area, &items, state);
    } else {
        let nav = t!("help.nav");
        render_nav_confirm_cancel_footer(
            frame,
            area,
            state,
            ModalNavMode::Vertical,
            (&nav, &apply, &cancel),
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
