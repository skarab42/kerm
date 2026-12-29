//! Chat composer input, inline ghost completions, transient status slot, and toast banners.

mod length_badge;
mod preview;

use kerm_tui::{CommonGlobalAction, Theme};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

pub(super) use self::{
    length_badge::{composer_divider_height, format_length_badge, render_composer_divider},
    preview::{ComposerPreview, prepare_composer_preview},
};
use super::sidebar::truncate_to_width;
use crate::{
    command::SlashCompletion,
    format::sanitize_terminal_text,
    keymap::{ChatComposerAction, ChatKeymap},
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
        let h = slot_area.y - overlay_bottom;
        prune_occluded_hyperlinks(
            state,
            Rect::new(slot_area.x, overlay_bottom, slot_area.width, h),
        );
    }
    render_banner_if_present(frame, stream_area, slot_area, overlay_bottom, state);
}

fn render_transient_slot(frame: &mut Frame<'_>, slot_area: Rect, state: &AppState) {
    if state.editing_post.is_some_and(|e| !e.in_thread) {
        render_editing_line(frame, slot_area, state);
    } else if let Some(entry) = state
        .editing_scheduled
        .as_ref()
        .filter(|e| e.root_id.is_none())
    {
        render_editing_scheduled_line(
            frame,
            slot_area,
            state,
            entry.scheduled_at,
            state.composer_priority,
        );
    } else if !state.pending_attachments.is_empty() {
        render_attachments_line(
            frame,
            slot_area,
            state,
            &state.pending_attachments,
            state.composer_priority,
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

fn format_save_cancel_hint(keymap: &ChatKeymap, compact: bool) -> String {
    let mut parts = Vec::with_capacity(2);
    if let Some(key) = keymap.composer.primary_key(ChatComposerAction::Send) {
        let i18n = if compact {
            "scheduled.action_save_compact"
        } else {
            "messages.action_save"
        };
        parts.push(t!(i18n, key = key.as_str()).into_owned());
    }
    if let Some(key) = keymap
        .common
        .global
        .primary_key(CommonGlobalAction::Dismiss)
    {
        parts.push(t!("messages.action_cancel", key = key.as_str()).into_owned());
    }
    parts.join("  ")
}

/// Renders the editing mode indicator in the transient slot.
pub(super) fn render_editing_line(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let prefix = t!("messages.editing_banner");
    let actions = format_save_cancel_hint(&state.keymap, false);
    let label = if actions.is_empty() {
        prefix.into_owned()
    } else {
        format!("{prefix} — {actions}")
    };
    let line = Line::from(vec![
        Span::styled("  ✎ ", accent_bold(theme)),
        Span::styled(label, Style::default().fg(theme.accent_secondary)),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

/// Renders the editing mode indicator for a scheduled post in the transient slot.
pub(super) fn render_editing_scheduled_line(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    scheduled_at: u64,
    priority: kerm_chat_core::messages::ComposerPriority,
) {
    let theme = &state.theme;
    let mut spans = super::priority_picker::composer_priority_prefix_spans(priority, theme);
    let prefix_w: usize = spans.iter().map(Span::width).sum();
    let when = crate::format::format_scheduled_timestamp(scheduled_at);
    let prefix = t!("scheduled.editing_banner", when = when.as_str());
    let actions = format_save_cancel_hint(&state.keymap, true);
    let full = if actions.is_empty() {
        prefix.into_owned()
    } else {
        format!("{prefix} · {actions}")
    };
    let label = if prefix_w + Line::from(full.as_str()).width() + 4 <= usize::from(area.width)
        || actions.is_empty()
    {
        full
    } else {
        actions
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
    state: &AppState,
    attachments: &[kerm_chat_core::attachments::PendingAttachment],
    priority: kerm_chat_core::messages::ComposerPriority,
) {
    let theme = &state.theme;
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
    let hint = state
        .keymap
        .common
        .global
        .primary_key(CommonGlobalAction::Dismiss)
        .map(|key| t!("attach.remove_hint", key = key.as_str()).into_owned());
    let hint_w = hint.as_deref().map_or(0, |h| Span::raw(h).width() + 2);
    let max_summary = usize::from(area.width).saturating_sub(prefix_w + hint_w + 6);
    let trimmed = truncate_to_width(&summary, max_summary);
    spans.extend([
        Span::styled(
            "  📎 ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(trimmed, Style::default().fg(theme.accent_secondary)),
    ]);
    if let Some(hint) = hint {
        spans.push(Span::styled(
            format!("  {hint}"),
            Style::default().fg(theme.text_muted),
        ));
    }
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
