//! Centered frameless surface-elevated Post Edit History modal (`E`).

mod preview;

use kerm_chat_core::edit_history::PostRevision;
use kerm_tui::{
    CommonModalAction, CommonNavAction, Theme, list_window, modal_cancel_key, modal_confirm_key,
    modal_nav_ud_key, pair_key, render_horizontal_divider, render_modal_frame,
    render_vertical_divider, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use self::preview::render_preview_pane;
use super::{
    help_bar::{push_footer_key, render_owned_modal_footer},
    overlays::{
        record_overlay_list_window, record_overlay_modal_reset_list, render_modal_feedback_row,
    },
};
use crate::{
    action::can_restore_selected_revision,
    format::format_scheduled_timestamp,
    keymap::ChatEditHistoryAction,
    state::{AppState, EditHistoryModalState, EditHistoryPreviewMode},
};

const WIDE_SPLIT_MIN_WIDTH: u16 = 96;

/// Renders the centered Post Edit History modal overlay over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &EditHistoryModalState,
) {
    let title = build_modal_title(modal);
    let size = (
        92.min(area.width.saturating_sub(2)),
        26.min(area.height.saturating_sub(2)),
    );
    let modal_frame = render_modal_frame(frame, area, size, &title, &state.theme);
    record_overlay_modal_reset_list(state, modal_frame.outer);

    let rows = Layout::vertical([
        Constraint::Min(5),    // revisions + preview body
        Constraint::Length(1), // inline confirm / restoring / error row
        Constraint::Length(1), // dynamic keycap footer
    ])
    .split(modal_frame.inner);

    if modal.loading {
        render_loading_body(frame, rows[0], state);
    } else if modal.revisions.is_empty() {
        render_empty_body(frame, rows[0], &state.theme);
    } else {
        render_split_body(frame, rows[0], area.width, state, modal);
    }

    render_feedback_or_confirm_row(frame, rows[1], state, modal);
    render_footer(frame, rows[2], state, modal);
}

fn build_modal_title(modal: &EditHistoryModalState) -> String {
    if modal.loading {
        return t!("edit_history.title").into_owned();
    }
    let mode = match modal.preview_mode {
        EditHistoryPreviewMode::Diff => t!("edit_history.mode_diff"),
        EditHistoryPreviewMode::Full => t!("edit_history.mode_full"),
    };
    t!(
        "edit_history.title_count_mode",
        count = modal.revisions.len(),
        mode = mode.as_ref()
    )
    .into_owned()
}

fn render_loading_body(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let label = format!("  {} {}", state.spinner_glyph(), t!("edit_history.loading"));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            label,
            Style::default().fg(state.theme.text_muted),
        ))),
        area,
    );
}

fn render_empty_body(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!("  {}", t!("edit_history.empty")),
            Style::default().fg(theme.text_muted),
        ))),
        area,
    );
}

fn render_split_body(
    frame: &mut Frame<'_>,
    body: Rect,
    viewport_width: u16,
    state: &AppState,
    modal: &EditHistoryModalState,
) {
    let (list_area, preview_area) = if viewport_width >= WIDE_SPLIT_MIN_WIDTH {
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(34),
                Constraint::Length(1),
                Constraint::Min(20),
            ])
            .split(body);
        render_vertical_divider(frame, chunks[1], &state.theme);
        (chunks[0], chunks[2])
    } else {
        let max_list_h = (body.height / 3).clamp(2, 5);
        let list_h = u16::try_from(modal.revisions.len())
            .unwrap_or(max_list_h)
            .clamp(2, max_list_h);
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(list_h),
                Constraint::Length(1),
                Constraint::Min(3),
            ])
            .split(body);
        render_horizontal_divider(frame, chunks[1], &state.theme, false);
        (chunks[0], chunks[2])
    };

    render_revision_list(frame, list_area, state, modal);
    render_preview_pane(frame, preview_area, state, modal);
}

fn render_revision_list(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &EditHistoryModalState,
) {
    let selected = modal.selected.min(modal.revisions.len().saturating_sub(1));
    let (start, end) = list_window(selected, modal.revisions.len(), usize::from(area.height));
    record_overlay_list_window(state, area, start);

    let width = usize::from(area.width);
    let lines: Vec<Line<'static>> = modal.revisions[start..end]
        .iter()
        .enumerate()
        .map(|(offset, rev)| {
            render_revision_row(rev, start + offset == selected, width, &state.theme)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_revision_row(
    rev: &PostRevision,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▎ " } else { "  " };
    let text_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let muted_style = if selected {
        theme.selection_style()
    } else {
        Style::default().fg(theme.text_muted)
    };
    let marker_style = if selected {
        Style::default()
            .fg(theme.accent)
            .bg(theme.selection_style().bg.unwrap_or_default())
            .add_modifier(Modifier::BOLD)
    } else {
        text_style
    };

    let version_tag = if rev.is_current {
        format!(
            "v{} · {}",
            rev.version_number,
            t!("edit_history.badge_current")
        )
    } else if rev.version_number == 1 {
        format!(
            "v{} · {}",
            rev.version_number,
            t!("edit_history.badge_original")
        )
    } else {
        format!("v{}", rev.version_number)
    };
    let ts = format_scheduled_timestamp(rev.timestamp_ms);
    let budget = width.saturating_sub(2);
    let full = truncate_to_width(&format!("{version_tag}  {ts}"), budget);

    if let Some((left, right)) = full.split_once("  ") {
        Line::from(vec![
            Span::styled(marker.to_owned(), marker_style),
            Span::styled(left.to_owned(), text_style),
            Span::styled(format!("  {right}"), muted_style),
        ])
    } else {
        Line::from(vec![
            Span::styled(marker.to_owned(), marker_style),
            Span::styled(full, text_style),
        ])
    }
}

fn render_feedback_or_confirm_row(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &EditHistoryModalState,
) {
    if modal.restoring {
        let label = t!("edit_history.restoring").into_owned();
        render_modal_feedback_row(frame, area, state, Some(&label), None);
    } else if modal.confirming_restore
        && let Some(rev) = modal.selected_revision()
    {
        render_confirm_restore_row(frame, area, state, rev);
    } else {
        render_modal_feedback_row(
            frame,
            area,
            state,
            None,
            modal.error.as_deref().map(|err| ("⚠ ", err)),
        );
    }
}

fn render_confirm_restore_row(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    rev: &PostRevision,
) {
    let ts = format_scheduled_timestamp(rev.timestamp_ms);
    let prompt = t!(
        "edit_history.confirm_restore",
        version = rev.version_number,
        timestamp = ts.as_str()
    )
    .into_owned();
    let theme = &state.theme;
    let common = &state.keymap.common;
    let yes_key = common
        .modal
        .primary_key(CommonModalAction::ConfirmYes)
        .or_else(|| modal_confirm_key(common))
        .unwrap_or_default();
    let no_key = common
        .modal
        .primary_key(CommonModalAction::ConfirmNo)
        .or_else(|| modal_cancel_key(common))
        .unwrap_or_default();
    let key_style = Style::default()
        .fg(theme.accent_secondary)
        .add_modifier(Modifier::BOLD);
    let muted = Style::default().fg(theme.text_muted);
    let mut spans = vec![Span::styled(
        format!("{prompt}  "),
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    )];
    if !yes_key.is_empty() {
        spans.push(Span::styled(yes_key, key_style));
        spans.push(Span::styled(
            format!(" {}  ", t!("edit_history.confirm_yes")),
            muted,
        ));
    }
    if !no_key.is_empty() {
        spans.push(Span::styled(no_key, key_style));
        spans.push(Span::styled(
            format!(" {}", t!("edit_history.confirm_no")),
            muted,
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &EditHistoryModalState,
) {
    let common = &state.keymap.common;
    let mut items = Vec::new();
    push_footer_key(
        &mut items,
        modal_nav_ud_key(common),
        t!("edit_history.footer_select"),
    );
    if !modal.confirming_restore && can_restore_selected_revision(state, modal) {
        let restore_key = pair_key(
            state
                .keymap
                .edit_history
                .primary_key(ChatEditHistoryAction::Restore),
            modal_confirm_key(common),
        );
        push_footer_key(&mut items, restore_key, t!("edit_history.footer_restore"));
    }
    let mode_label = match modal.preview_mode {
        EditHistoryPreviewMode::Diff => t!("edit_history.footer_mode_full"),
        EditHistoryPreviewMode::Full => t!("edit_history.footer_mode_diff"),
    };
    push_footer_key(
        &mut items,
        state
            .keymap
            .edit_history
            .primary_key(ChatEditHistoryAction::ToggleDiff),
        mode_label,
    );
    if !modal.loading && !modal.revisions.is_empty() {
        let scroll_key = pair_key(
            common.nav.primary_key(CommonNavAction::PageUp),
            common.nav.primary_key(CommonNavAction::PageDown),
        );
        push_footer_key(&mut items, scroll_key, t!("help.scroll"));
    }
    push_footer_key(&mut items, modal_cancel_key(common), t!("help_modal.close"));
    render_owned_modal_footer(frame, area, &items, state);
}
