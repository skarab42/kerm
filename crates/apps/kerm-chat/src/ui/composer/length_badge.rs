//! Live composer post-length counter badge and divider height helpers.

use kerm_tui::Theme;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::Span,
};
use rust_i18n::t;

use crate::state::AppState;

/// Returns `0` when the composer divider is omitted (surface-enabled input without an active
/// length badge), or `1` when a rule or badge row is needed.
pub(in crate::ui) fn composer_divider_height(
    state: &AppState,
    in_thread: bool,
    previewing: bool,
) -> u16 {
    let has_badge = composer_length_status(state, in_thread)
        .is_some_and(|s| !matches!(s, kerm_chat_core::PostLengthStatus::Ok));
    u16::from(previewing || !state.theme.has_input_surface() || has_badge)
}

/// Renders the composer's top divider rule with an optional right-aligned post length counter.
pub(in crate::ui) fn render_composer_divider(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    in_thread: bool,
    focused: bool,
) {
    let badge = composer_length_status(state, in_thread)
        .and_then(|s| format_length_badge(s, area.width, &state.theme));
    let label = badge.as_ref().map(|(text, style)| (text.as_str(), *style));
    kerm_tui::render_composer_rule(frame, area, &state.theme, focused, label);
}

fn composer_length_status(
    state: &AppState,
    in_thread: bool,
) -> Option<kerm_chat_core::PostLengthStatus> {
    let raw = if in_thread {
        state.thread.as_deref()?.composer.lines().join("\n")
    } else {
        state.composer.lines().join("\n")
    };
    let counted = composer_counted_text(&raw, state.is_editing_in(in_thread))?;
    Some(kerm_chat_core::check_post_length(
        counted,
        state.max_post_size,
    ))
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

pub(in crate::ui) fn format_length_badge(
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
            Some((
                pick_fitting_badge(&full, &compact, available_width),
                Style::default().fg(theme.status_away),
            ))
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
            let style = Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD);
            Some((pick_fitting_badge(&full, &compact, available_width), style))
        }
    }
}
