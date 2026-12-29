//! Centered Acknowledgements Detail modal (`A` on a post or `a` on own ack-requested post).

use kerm_chat_api::models::post::PostAcknowledgement;
use kerm_chat_core::messages::{AckActionState, resolve_ack_action};
use kerm_tui::{modal_cancel_key, modal_nav_ud_key, render_modal_frame, truncate_to_width};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::help_bar::{push_footer_key, render_owned_modal_footer};
use crate::{
    format::{format_scheduled_timestamp, sanitize_terminal_text},
    keymap::ChatModalAction,
    state::{AckDetailsModalState, AppState},
};

/// Preferred outer dimensions of the Acknowledgements Detail modal (clamped to viewport).
const ACK_MODAL_SIZE: (u16, u16) = (56, 16);

/// Renders the centered Acknowledgements Detail modal overlay over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: AckDetailsModalState,
) {
    let acks = state.sorted_acknowledgements_for_post(modal.post_id);
    let title = t!("ack_modal.title", count = acks.len()).into_owned();
    let frame_areas = render_modal_frame(frame, area, ACK_MODAL_SIZE, &title, &state.theme);
    super::overlays::record_overlay_modal(state, frame_areas.outer);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(frame_areas.inner);

    render_ack_list(frame, chunks[0], state, &acks, modal.selected);
    render_ack_footer(frame, chunks[1], state, modal.post_id);
}

fn render_ack_list(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    acks: &[PostAcknowledgement],
    selected: usize,
) {
    if acks.is_empty() {
        let empty = Line::from(Span::styled(
            t!("ack_modal.empty").into_owned(),
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(vec![Line::raw(""), empty]), area);
        return;
    }

    let visible_rows = usize::from(area.height).max(1);
    let clamped = selected.min(acks.len().saturating_sub(1));
    let (start, end) = kerm_tui::list_window(clamped, acks.len(), visible_rows);
    let width = usize::from(area.width);

    let lines: Vec<Line<'static>> = acks[start..end]
        .iter()
        .enumerate()
        .map(|(offset, ack)| build_ack_row(ack, start + offset == clamped, width, state))
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn build_ack_row(
    ack: &PostAcknowledgement,
    selected: bool,
    width: usize,
    state: &AppState,
) -> Line<'static> {
    let user_label = resolve_acknowledger_label(ack.user_id, state);
    let timestamp = format_scheduled_timestamp(ack.acknowledged_at);
    let ts_width = Span::raw(&timestamp).width();
    // Reserve 2 cells for left gutter + 2 cells gap before timestamp.
    let name_budget = width.saturating_sub(ts_width + 4).max(6);
    let name = truncate_to_width(&user_label, name_budget);
    let name_width = Span::raw(&name).width();
    let pad_len = width.saturating_sub(2 + name_width + ts_width).max(1);

    let gutter = if selected { "▎ " } else { "  " };
    let (gutter_style, name_style, ts_style) = if selected {
        let sel = state.theme.selection_style();
        (
            sel.fg(state.theme.accent),
            sel.add_modifier(Modifier::BOLD),
            sel.fg(state.theme.text_muted),
        )
    } else {
        (
            Style::default().fg(state.theme.status_online),
            Style::default().fg(state.theme.text),
            Style::default().fg(state.theme.text_muted),
        )
    };
    let pad_style = if selected {
        state.theme.selection_style()
    } else {
        Style::default()
    };

    Line::from(vec![
        Span::styled(gutter, gutter_style),
        Span::styled(name, name_style),
        Span::styled(" ".repeat(pad_len), pad_style),
        Span::styled(timestamp, ts_style),
    ])
}

fn resolve_acknowledger_label(user_id: uuid::Uuid, state: &AppState) -> String {
    if let Some(me) = state.me.as_ref()
        && me.id == user_id
    {
        return sanitize_terminal_text(me.display_label());
    }
    state.users.get(&user_id).map_or_else(
        || t!("messages.unknown_author").into_owned(),
        |user| sanitize_terminal_text(user.display_label()),
    )
}

fn render_ack_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState, post_id: uuid::Uuid) {
    let ack_hint = state
        .me
        .as_ref()
        .zip(state.find_post_by_id(post_id))
        .and_then(|(me, post)| {
            match resolve_ack_action(post, me.id, crate::format::current_unix_ms()) {
                AckActionState::CanAck => Some(t!("ack_modal.footer_ack").into_owned()),
                AckActionState::CanUnack { .. } => Some(t!("ack_modal.footer_unack").into_owned()),
                AckActionState::NotRequested
                | AckActionState::OwnPost
                | AckActionState::LockedAfterWindow { .. } => None,
            }
        });
    let common = &state.keymap.common;
    let mut footer = Vec::with_capacity(3);
    if let Some(label) = ack_hint {
        push_footer_key(
            &mut footer,
            state.keymap.modals.primary_key(ChatModalAction::AckToggle),
            label,
        );
    }
    push_footer_key(
        &mut footer,
        modal_nav_ud_key(common),
        t!("ack_modal.footer_navigate"),
    );
    push_footer_key(
        &mut footer,
        modal_cancel_key(common),
        t!("help_modal.close"),
    );
    render_owned_modal_footer(frame, area, &footer, state);
}
