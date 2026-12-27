//! `Members` tab and inline Add Member sub-mode layout for the Channel Info & Members modal.

use kerm_chat_api::models::user::CurrentUser;
use kerm_chat_core::channel_info::MEMBER_SEARCH_HINT_THRESHOLD;
use kerm_tui::{render_horizontal_divider, truncate_to_width};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use super::members_rows::{render_candidate_row, render_display_row};
use crate::{
    format::sanitize_terminal_text,
    state::{
        AddMemberPickerState, AppState, ChannelInfoModalState, build_members_display_rows,
        selectable_member_row_indices,
    },
};

/// Renders the `Members` tab (or its inline Add Member search sub-mode).
pub(super) fn render_members_tab(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    if let Some(add) = &modal.add_member {
        render_add_member_submode(frame, area, state, modal, add);
        return;
    }
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(area);

    render_filter_bar(frame, chunks[0], state, modal);
    if !state.theme.has_input_surface() {
        render_horizontal_divider(frame, chunks[1], &state.theme, false);
    }
    render_grouped_members(frame, chunks[2], state, modal);
}

fn render_filter_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    let mut regions = state.layout.get();
    regions.channel_info_filter = area;
    state.layout.set(regions);

    let theme = &state.theme;
    kerm_tui::fill_surface(frame, area, theme.surface_input);
    let can_add = state.can_manage_channel_members(modal.channel_id);
    let add_hint = if can_add {
        format!("  {}", t!("channel_info.add_member_hint"))
    } else {
        String::new()
    };
    let add_hint_w = Span::raw(&add_hint).width();
    let total_w = usize::from(area.width);
    let left_budget = total_w.saturating_sub(4 + add_hint_w);

    let mut spans = build_filter_left_spans(modal, left_budget, theme);
    if !add_hint.is_empty() {
        let used: usize = spans.iter().map(Span::width).sum();
        let gap = total_w.saturating_sub(used + add_hint_w);
        if gap > 0 {
            spans.push(Span::raw(" ".repeat(gap)));
        }
        spans.push(Span::styled(
            add_hint,
            Style::default().fg(theme.accent_secondary),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn build_filter_left_spans(
    modal: &ChannelInfoModalState,
    left_budget: usize,
    theme: &kerm_tui::Theme,
) -> Vec<Span<'static>> {
    let (bar_glyph, bar_style) = kerm_tui::input_accent_bar(modal.filter_focused, theme);
    let prompt_style = if modal.filter_focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let mut spans = vec![
        Span::styled(format!("{bar_glyph} "), bar_style),
        Span::styled("❯ ", prompt_style),
    ];
    if modal.filter_query.is_empty() {
        let count = modal.snapshot.as_ref().map_or(0, |snap| {
            usize::try_from(snap.stats.member_count).unwrap_or(usize::MAX)
        });
        let placeholder = if !modal.filter_focused && count >= MEMBER_SEARCH_HINT_THRESHOLD {
            t!("channel_info.filter_placeholder_large")
        } else {
            t!("channel_info.filter_placeholder")
        };
        let truncated = truncate_to_width(&placeholder, left_budget.saturating_sub(1));
        spans.push(Span::styled(
            truncated,
            Style::default().fg(theme.text_muted),
        ));
    } else {
        let safe = sanitize_terminal_text(&modal.filter_query);
        let visible = kerm_tui::tail_to_width(
            &safe,
            left_budget.saturating_sub(usize::from(modal.filter_focused)),
        );
        spans.push(Span::styled(visible, Style::default().fg(theme.text)));
    }
    if modal.filter_focused {
        spans.push(Span::styled("█", Style::default().fg(theme.accent)));
    }
    spans
}

fn render_grouped_members(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    let Some(snapshot) = &modal.snapshot else {
        render_members_status(frame, area, state, modal);
        return;
    };
    let viewer_is_guest = state.me.as_ref().is_some_and(CurrentUser::is_guest);
    let rows = build_members_display_rows(
        snapshot,
        &modal.filter_query,
        state.channel_kind(modal.channel_id),
        viewer_is_guest,
    );
    if rows.is_empty() {
        let msg = if modal.filter_query.trim().is_empty() {
            format!("  {}", t!("channel_info.members_empty"))
        } else {
            format!("  {}", t!("channel_info.members_no_match"))
        };
        let muted = Style::default().fg(state.theme.text_muted);
        frame.render_widget(Paragraph::new(Line::from(Span::styled(msg, muted))), area);
        return;
    }

    let selectable = selectable_member_row_indices(&rows);
    let selected_visual = selectable
        .get(
            modal
                .members_selected
                .min(selectable.len().saturating_sub(1)),
        )
        .copied()
        .unwrap_or(0);
    let (start, end) =
        kerm_tui::list_window(selected_visual, rows.len(), usize::from(area.height).max(1));
    record_list_window(state, area, start, end);

    let width = usize::from(area.width);
    let lines: Vec<Line<'static>> = rows[start..end]
        .iter()
        .enumerate()
        .map(|(offset, row)| {
            let selected = row.is_selectable() && start + offset == selected_visual;
            render_display_row(*row, selected, width, state, modal)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_members_status(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    if let Some(err) = modal.error.as_deref() {
        let line = Line::from(Span::styled(
            format!("  {}", sanitize_terminal_text(err)),
            Style::default().fg(state.theme.error),
        ));
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
        return;
    }
    let msg = format!("  {} {}", state.spinner_glyph(), t!("channel_info.loading"));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            msg,
            Style::default().fg(state.theme.text_muted),
        ))),
        area,
    );
}

fn render_add_member_submode(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
    add: &AddMemberPickerState,
) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(area);

    let placeholder = t!("channel_info.add_member_placeholder");
    super::super::overlays::render_filter_input(
        frame,
        chunks[0],
        &add.query,
        &placeholder,
        &state.theme,
    );
    if !state.theme.has_input_surface() {
        render_horizontal_divider(frame, chunks[1], &state.theme, false);
    }
    render_add_member_candidates(frame, chunks[2], state, modal, add);
}

fn render_add_member_candidates(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
    add: &AddMemberPickerState,
) {
    let muted = Style::default().fg(state.theme.text_muted);
    if add.loading {
        let msg = format!(
            "  {} {}",
            state.spinner_glyph(),
            t!("channel_info.searching_users")
        );
        frame.render_widget(Paragraph::new(Line::from(Span::styled(msg, muted))), area);
        return;
    }
    let existing = modal
        .snapshot
        .as_ref()
        .map_or(&[][..], |snap| snap.members.as_slice());
    let candidates = add.eligible_candidates(existing);
    if candidates.is_empty() {
        let msg = format!("  {}", t!("channel_info.add_member_empty"));
        frame.render_widget(Paragraph::new(Line::from(Span::styled(msg, muted))), area);
        return;
    }
    let clamped = add.selected.min(candidates.len().saturating_sub(1));
    let (start, end) =
        kerm_tui::list_window(clamped, candidates.len(), usize::from(area.height).max(1));
    record_list_window(state, area, start, end);

    let width = usize::from(area.width);
    let lines: Vec<Line<'static>> = candidates[start..end]
        .iter()
        .enumerate()
        .map(|(offset, user)| render_candidate_row(user, start + offset == clamped, width, state))
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn record_list_window(state: &AppState, area: Rect, start: usize, end: usize) {
    let mut regions = state.layout.get();
    regions.overlay_list = Rect {
        height: u16::try_from(end - start)
            .unwrap_or(area.height)
            .min(area.height),
        ..area
    };
    regions.overlay_list_offset = start;
    state.layout.set(regions);
}
