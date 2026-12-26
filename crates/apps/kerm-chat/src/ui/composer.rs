//! Chat composer input, inline ghost completions, transient status slot, and toast banners.

use kerm_tui::Theme;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::sidebar::truncate_to_width;
use crate::{
    command::SlashCompletion,
    format::sanitize_terminal_text,
    state::{AppState, CompletionVisibility, Overlay},
};

/// Renders the fixed transient slot (editing / attachments / typing), slash completion strip,
/// and floating error/info toast banner above the composer.
pub(super) fn render_transient_overlays(
    frame: &mut Frame<'_>,
    stream_area: Rect,
    slot_area: Rect,
    state: &AppState,
    completions: &[SlashCompletion],
) {
    render_transient_slot(frame, slot_area, state);

    let overlay_bottom = kerm_tui::render_completion_slot(
        frame,
        slot_area,
        &state.composer,
        completions,
        &state.theme,
    );
    if overlay_bottom < slot_area.y {
        prune_occluded_hyperlinks(
            state,
            Rect::new(
                slot_area.x,
                overlay_bottom,
                slot_area.width,
                slot_area.y - overlay_bottom,
            ),
        );
    }

    render_banner_if_present(frame, stream_area, slot_area, overlay_bottom, state);
}

fn render_transient_slot(frame: &mut Frame<'_>, slot_area: Rect, state: &AppState) {
    if state.editing_post.is_some_and(|e| !e.in_thread) {
        render_editing_line(frame, slot_area, &state.theme);
    } else if let Some(entry) = state
        .editing_scheduled
        .as_ref()
        .filter(|e| e.root_id.is_none())
    {
        render_editing_scheduled_line(
            frame,
            slot_area,
            entry.scheduled_at,
            state.composer_priority,
            &state.theme,
        );
    } else if !state.pending_attachments.is_empty() {
        render_attachments_line(
            frame,
            slot_area,
            &state.pending_attachments,
            state.composer_priority,
            &state.theme,
        );
    } else if state.is_active_channel_deactivated_dm() {
        render_deactivated_dm_line(frame, slot_area, &state.theme);
    } else if !state.composer_priority.is_standard() {
        super::priority_picker::render_composer_priority_line(frame, slot_area, state);
    } else if let Some(activity) = crate::i18n::format_activity_indicator(
        state.recording_indicator().as_ref(),
        state.typing_indicator().as_ref(),
    ) {
        render_typing_line(frame, slot_area, &activity, &state.theme);
    }
}

/// Renders the floating error/info toast banner above `slot_area` when no modal overlay is open.
pub(super) fn render_banner_if_present(
    frame: &mut Frame<'_>,
    stream_area: Rect,
    slot_area: Rect,
    overlay_bottom: u16,
    state: &AppState,
) {
    if state.overlay == Overlay::None {
        super::overlays::paint_banner_toast(frame, (stream_area, slot_area, overlay_bottom), state);
    }
}

pub(super) fn prune_occluded_hyperlinks(state: &AppState, occluder: Rect) {
    state.hyperlink_regions.borrow_mut().retain(|r| {
        r.row < occluder.y
            || r.row >= occluder.bottom()
            || r.col >= occluder.right()
            || r.col.saturating_add(r.width) <= occluder.x
    });
}

fn accent_bold(theme: &Theme) -> Style {
    Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD)
}

/// Renders the editing mode indicator in the transient slot.
pub(super) fn render_editing_line(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let line = Line::from(vec![
        Span::styled("  ✎ ", accent_bold(theme)),
        Span::styled(
            t!("messages.editing_banner").into_owned(),
            Style::default().fg(theme.accent_secondary),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

/// Renders the editing mode indicator for a scheduled post in the transient slot.
pub(super) fn render_editing_scheduled_line(
    frame: &mut Frame<'_>,
    area: Rect,
    scheduled_at: u64,
    priority: kerm_chat_core::messages::ComposerPriority,
    theme: &Theme,
) {
    let mut spans = super::priority_picker::composer_priority_prefix_spans(priority, theme);
    let prefix_w: usize = spans.iter().map(Span::width).sum();
    let when = crate::format::format_scheduled_timestamp(scheduled_at);
    let full = t!("scheduled.editing_banner", when = when.as_str()).into_owned();
    let label = if prefix_w + Line::from(full.as_str()).width() + 4 <= usize::from(area.width) {
        full
    } else {
        t!("scheduled.editing_banner_compact").into_owned()
    };
    spans.extend([
        Span::styled("  ◷ ", accent_bold(theme)),
        Span::styled(label, Style::default().fg(theme.accent_secondary)),
    ]);
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// Renders the pending attachments summary chip in the transient slot.
pub(super) fn render_attachments_line(
    frame: &mut Frame<'_>,
    area: Rect,
    attachments: &[kerm_chat_core::attachments::PendingAttachment],
    priority: kerm_chat_core::messages::ComposerPriority,
    theme: &Theme,
) {
    let total_size: u64 = attachments.iter().map(|a| a.size).sum();
    let size_label = crate::i18n::format_byte_size(total_size);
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
    let mut spans = super::priority_picker::composer_priority_prefix_spans(priority, theme);
    let prefix_w: usize = spans.iter().map(Span::width).sum();
    let hint = t!("attach.remove_hint").into_owned();
    let hint_w = Span::raw(&hint).width();
    let max_summary = usize::from(area.width).saturating_sub(prefix_w + hint_w + 8);
    let trimmed = truncate_to_width(&summary, max_summary);
    spans.extend([
        Span::styled(
            "  📎 ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(trimmed, Style::default().fg(theme.accent_secondary)),
        Span::styled(format!("  {hint}"), Style::default().fg(theme.text_muted)),
    ]);
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

pub(super) fn render_deactivated_dm_line(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let text = t!("composer.deactivated_dm_banner").into_owned();
    let max_w = usize::from(area.width).saturating_sub(4);
    let trimmed = truncate_to_width(&text, max_w);
    let line = Line::from(vec![
        Span::styled(
            "  ⊘ ",
            Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(trimmed, Style::default().fg(theme.text_muted)),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

pub(super) fn render_typing_line(frame: &mut Frame<'_>, area: Rect, activity: &str, theme: &Theme) {
    let sanitized = sanitize_terminal_text(activity);
    let trimmed = truncate_to_width(&sanitized, usize::from(area.width).saturating_sub(2));
    let line = Line::from(Span::styled(
        format!("  {trimmed}"),
        Style::default().fg(theme.text_muted),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

/// Computes active slash-command or inline `@mention`/`:emoji:` completions for the current frame.
pub(super) fn active_completions(state: &AppState) -> Vec<SlashCompletion> {
    if state.is_previewing_channel()
        || !state.is_composer_focused()
        || state.completion_visibility != CompletionVisibility::Visible
    {
        return Vec::new();
    }
    state.completions_for(false)
}

/// Renders the open channel message composer with inline ghost completion.
pub(super) fn render_composer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    completions: &[SlashCompletion],
) {
    let focused = state.is_composer_focused();
    let textarea_area =
        kerm_tui::render_open_composer(frame, area, focused, &state.composer, &state.theme);
    kerm_tui::render_ghost_text(
        frame,
        textarea_area,
        &state.composer,
        completions,
        &state.theme,
    );
}

/// Renders the composer's top horizontal divider rule with an optional right-aligned post length
/// counter when the composer text enters the warning or exceeded zone.
pub(super) fn render_composer_divider(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    in_thread: bool,
    focused: bool,
) {
    let badge = composer_length_badge(state, in_thread, area.width);
    let label = badge.as_ref().map(|(text, style)| (text.as_str(), *style));
    kerm_tui::render_horizontal_divider_with_right_label(frame, area, &state.theme, focused, label);
}

fn composer_length_badge(
    state: &AppState,
    in_thread: bool,
    available_width: u16,
) -> Option<(String, Style)> {
    let raw = if in_thread {
        state.thread.as_deref()?.composer.lines().join("\n")
    } else {
        state.composer.lines().join("\n")
    };
    let counted = composer_counted_text(&raw, state.is_editing_in(in_thread))?;
    let status = kerm_chat_core::check_post_length(counted, state.max_post_size);
    format_length_badge(status, available_width, &state.theme)
}

fn composer_counted_text(raw: &str, is_editing: bool) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !is_editing && trimmed.starts_with('/') {
        return trimmed
            .strip_prefix('/')
            .filter(|rest| rest.starts_with('/'));
    }
    Some(trimmed)
}

fn pick_fitting_badge(full: &str, compact: &str, available_width: u16) -> String {
    let padded = format!(" {full} ");
    if Span::raw(&padded).width() + 6 <= usize::from(available_width) {
        padded
    } else {
        format!(" {compact} ")
    }
}

fn format_length_badge(
    status: kerm_chat_core::PostLengthStatus,
    available_width: u16,
    theme: &Theme,
) -> Option<(String, Style)> {
    use kerm_chat_core::PostLengthStatus::{Exceeded, Ok, Warning};
    match status {
        Ok => None,
        Warning {
            current,
            max,
            remaining,
        } => {
            let full = t!(
                "composer.length_warning",
                current = current,
                max = max,
                remaining = remaining
            );
            let compact = t!(
                "composer.length_warning_compact",
                current = current,
                max = max
            );
            let text = pick_fitting_badge(&full, &compact, available_width);
            Some((text, Style::default().fg(theme.status_away)))
        }
        Exceeded {
            current,
            max,
            over_by,
        } => {
            let full = t!(
                "composer.length_exceeded",
                current = current,
                max = max,
                over_by = over_by
            );
            let compact = t!("composer.length_exceeded_compact", over_by = over_by);
            let text = pick_fitting_badge(&full, &compact, available_width);
            let style = Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD);
            Some((text, style))
        }
    }
}
