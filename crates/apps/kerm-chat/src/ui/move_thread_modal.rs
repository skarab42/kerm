//! Centered frameless surface-elevated Move Thread modal (`W`).

use kerm_chat_core::move_thread::filtered_move_thread_targets;
use kerm_tui::{Theme, list_window, render_modal_frame, truncate_to_width};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::overlays::{
    record_overlay_list_window, record_overlay_modal_reset_list, render_filter_input_with_focus,
    render_modal_feedback_row,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelEntry, MoveThreadModalState, channel_kind_glyph},
    ui::help_bar::{ModalNavMode, render_nav_confirm_cancel_footer},
};

/// Renders the centered Move Thread modal overlay.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &MoveThreadModalState,
) {
    let title = t!("move_thread.title").into_owned();
    let size = (
        64.min(area.width.saturating_sub(2)),
        18.min(area.height.saturating_sub(2)),
    );
    let modal_frame = render_modal_frame(frame, area, size, &title, &state.theme);
    record_overlay_modal_reset_list(state, modal_frame.outer);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(3),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(modal_frame.inner);

    render_source_context(frame, rows[0], modal, &state.theme);
    let placeholder = t!("move_thread.search_placeholder");
    render_filter_input_with_focus(
        frame,
        rows[1],
        (&modal.query, &placeholder),
        !modal.submitting,
        &state.theme,
    );
    kerm_tui::render_input_divider(frame, rows[2], &state.theme);
    render_target_list(frame, rows[3], state, modal);
    let submitting = modal
        .submitting
        .then(|| t!("move_thread.submitting").into_owned());
    render_modal_feedback_row(
        frame,
        rows[4],
        state,
        submitting.as_deref(),
        modal.error.as_deref().map(|err| ("⚠ ", err)),
    );
    render_nav_confirm_cancel_footer(
        frame,
        rows[5],
        state,
        ModalNavMode::Filterable,
        (
            &t!("move_thread.footer_select"),
            &t!("move_thread.footer_move"),
            &t!("switcher.cancel"),
        ),
    );
}

fn render_source_context(
    frame: &mut Frame<'_>,
    area: Rect,
    modal: &MoveThreadModalState,
    theme: &Theme,
) {
    let from = t!(
        "move_thread.from_prefix",
        channel = sanitize_terminal_text(&modal.source_channel_label).as_str()
    )
    .into_owned();
    let preview = sanitize_terminal_text(&modal.preview_body);
    let full = if preview.trim().is_empty() {
        from
    } else {
        format!("{from} · \"{preview}\"")
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncate_to_width(&full, usize::from(area.width)),
            Style::default().fg(theme.text_muted),
        ))),
        area,
    );
}

fn render_target_list(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &MoveThreadModalState,
) {
    let targets = filtered_move_thread_targets(
        modal.source_channel_id,
        &state.channel_entries,
        &modal.query,
    );
    if targets.is_empty() {
        let key = if modal.query.trim().is_empty() {
            "move_thread.empty_no_channels"
        } else {
            "move_thread.empty_no_matches"
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("  {}", t!(key)),
                Style::default().fg(state.theme.text_muted),
            ))),
            area,
        );
        return;
    }

    let selected = modal.selected.min(targets.len().saturating_sub(1));
    let (start, end) = list_window(selected, targets.len(), usize::from(area.height));
    record_overlay_list_window(state, area, start);

    let width = usize::from(area.width);
    let lines: Vec<Line<'static>> = targets[start..end]
        .iter()
        .enumerate()
        .map(|(offset, entry)| render_target_row(state, entry, start + offset == selected, width))
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_target_row(
    state: &AppState,
    entry: &ChannelEntry,
    selected: bool,
    width: usize,
) -> Line<'static> {
    let theme = &state.theme;
    let marker = if selected { "▎ " } else { "  " };
    let text_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let marker_style = if selected {
        Style::default()
            .fg(theme.accent)
            .bg(theme.selection_style().bg.unwrap_or_default())
            .add_modifier(Modifier::BOLD)
    } else {
        text_style
    };
    let glyph = channel_kind_glyph(entry.channel.kind);
    let budget = width.saturating_sub(Span::raw(marker).width() + Span::raw(glyph).width() + 1);
    let label = truncate_to_width(
        &sanitize_terminal_text(&state.format_channel_label(entry)),
        budget,
    );
    Line::from(vec![
        Span::styled(marker.to_owned(), marker_style),
        Span::styled(glyph.to_owned(), text_style),
        Span::styled(format!(" {label}"), text_style),
    ])
}
