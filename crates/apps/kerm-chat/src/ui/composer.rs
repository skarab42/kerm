//! Chat composer input, inline ghost completions, transient status slot, and toast banners.

use kerm_tui::Theme;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};
use rust_i18n::t;

use super::sidebar::truncate_to_width;
use crate::{
    command::{SlashCompletion, ghost_suffix},
    format::sanitize_terminal_text,
    state::{AppState, Banner, BannerKind, CompletionVisibility, FocusPane, Overlay},
};

/// Renders the fixed transient slot (editing / attachments / typing), slash completion strip,
/// and floating error/info toast banner above the composer.
pub(super) fn render_transient_overlays(
    frame: &mut Frame<'_>,
    stream_area: Rect,
    slot_area: Rect,
    state: &AppState,
) {
    if state.editing_post.is_some_and(|e| !e.in_thread) {
        render_editing_line(frame, slot_area, &state.theme);
    } else if !state.pending_attachments.is_empty() {
        render_attachments_line(frame, slot_area, &state.pending_attachments, &state.theme);
    } else if let Some(typing) = state.typing_banner().map(|s| sanitize_terminal_text(&s)) {
        render_typing_line(frame, slot_area, &typing, &state.theme);
    }

    let completions = active_completions(state);
    let overlay_bottom = if completions.is_empty() {
        slot_area.y.saturating_add(slot_area.height)
    } else {
        let strip_area = Rect::new(slot_area.x, slot_area.y, slot_area.width, 1);
        frame.render_widget(Clear, strip_area);
        render_completion_strip(frame, strip_area, state, &completions);
        strip_area.y
    };

    if let Some(banner) = &state.banner {
        let toast = build_banner_toast(banner, &state.theme);
        let max_h = stream_area.height.saturating_add(slot_area.height).min(3);
        let toast_h = u16::try_from(toast.line_count(slot_area.width))
            .unwrap_or(2)
            .clamp(1, max_h);
        let top_y = overlay_bottom.saturating_sub(toast_h).max(stream_area.y);
        let toast_area = Rect::new(slot_area.x, top_y, slot_area.width, toast_h);
        frame.render_widget(Clear, toast_area);
        frame.render_widget(toast, toast_area);
    }
}

/// Renders the editing mode indicator in the transient slot.
pub(super) fn render_editing_line(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let line = Line::from(vec![
        Span::styled(
            "  ✎ ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            t!("messages.editing_banner").into_owned(),
            Style::default().fg(theme.accent_secondary),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

/// Renders the pending attachments summary chip in the transient slot.
pub(super) fn render_attachments_line(
    frame: &mut Frame<'_>,
    area: Rect,
    attachments: &[crate::attachments::PendingAttachment],
    theme: &Theme,
) {
    let total_size: u64 = attachments.iter().map(|a| a.size).sum();
    let size_label = crate::attachments::format_byte_size(total_size);
    let summary = if attachments.len() == 1 {
        let name = sanitize_terminal_text(&attachments[0].filename);
        t!(
            "attach.chip_single",
            name = name.as_str(),
            size = size_label.as_str()
        )
        .into_owned()
    } else {
        t!(
            "attach.chip_multi",
            count = attachments.len(),
            size = size_label.as_str()
        )
        .into_owned()
    };
    let hint = t!("attach.remove_hint").into_owned();
    let hint_w = Span::raw(&hint).width();
    let max_summary = usize::from(area.width).saturating_sub(hint_w + 8);
    let trimmed = truncate_to_width(&summary, max_summary);
    let line = Line::from(vec![
        Span::styled(
            "  📎 ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(trimmed, Style::default().fg(theme.accent_secondary)),
        Span::styled(format!("  {hint}"), Style::default().fg(theme.text_muted)),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn render_typing_line(frame: &mut Frame<'_>, area: Rect, typing: &str, theme: &Theme) {
    let line = Line::from(Span::styled(
        format!("  {typing}"),
        Style::default().fg(theme.text_muted),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

fn render_completion_strip(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    completions: &[SlashCompletion],
) {
    let current = state.composer.lines().first().map_or("", String::as_str);
    let mut spans = vec![Span::styled(
        "  [Tab] ",
        Style::default()
            .fg(state.theme.accent_secondary)
            .add_modifier(Modifier::BOLD),
    )];

    for (idx, item) in completions.iter().take(8).enumerate() {
        if idx > 0 {
            spans.push(Span::raw("  "));
        }
        let is_active = item.insert == current
            || (idx == 0 && !completions.iter().any(|c| c.insert == current));
        let style = if is_active {
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(state.theme.text_muted)
        };
        spans.push(Span::styled(sanitize_terminal_text(&item.label), style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn build_banner_toast(banner: &Banner, theme: &Theme) -> Paragraph<'static> {
    let safe = sanitize_terminal_text(&banner.text);
    let dismiss = t!("error.dismiss_hint").into_owned();
    let (color, prefix) = match banner.kind {
        BannerKind::Error => (theme.error, "!"),
        BannerKind::Info => (theme.accent_secondary, "•"),
    };
    let line = Line::from(vec![
        Span::styled(
            "  ┃ ",
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("{prefix} {safe}  "), Style::default().fg(color)),
        Span::styled(dismiss, Style::default().fg(theme.text_muted)),
    ]);
    Paragraph::new(line).wrap(Wrap { trim: false })
}

fn active_completions(state: &AppState) -> Vec<SlashCompletion> {
    if state.focus == FocusPane::Composer
        && state.overlay == Overlay::None
        && state.editing_post.is_none()
        && state.completion_visibility == CompletionVisibility::Visible
    {
        state.slash_completions()
    } else {
        Vec::new()
    }
}

/// Renders the open Charm-style channel message composer with inline ghost completion.
pub(super) fn render_composer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let focused = state.focus == FocusPane::Composer && state.overlay == Overlay::None;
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
        state.theme.accent
    } else {
        state.theme.text_muted
    };
    let prompt = Line::from(Span::styled(
        "  ❯ ",
        Style::default()
            .fg(prompt_color)
            .add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(Paragraph::new(prompt), cols[0]);
    frame.render_widget(&state.composer, cols[1]);
    render_composer_ghost_text(frame, cols[1], state);
}

fn render_composer_ghost_text(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    if state.composer.lines().len() != 1 {
        return;
    }
    let line = state.composer.lines()[0].as_str();
    let col = state.composer.cursor().1;
    if col < line.chars().count() {
        return;
    }
    let completions = active_completions(state);
    let Some(suffix) = ghost_suffix(line, &completions) else {
        return;
    };
    let offset = u16::try_from(Span::raw(line).width().saturating_add(1)).unwrap_or(u16::MAX);
    if offset >= area.width {
        return;
    }
    let ghost_area = Rect::new(
        area.x.saturating_add(offset),
        area.y,
        area.width.saturating_sub(offset),
        1,
    );
    let trimmed = truncate_to_width(&suffix, usize::from(ghost_area.width));
    let span = Span::styled(
        trimmed,
        Style::default()
            .fg(state.theme.text_muted)
            .add_modifier(Modifier::DIM),
    );
    frame.render_widget(Paragraph::new(Line::from(span)), ghost_area);
}
