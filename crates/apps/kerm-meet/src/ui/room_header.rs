//! Live-room header bar: room title, Jingle audio state, scroll badge, and `--from-chat` return hint.

use kerm_meet_media::{AudioDeviceStatus, VoiceState};
use kerm_tui::{CommonGlobalAction, Theme, prepare_pane_header, truncate_to_width};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::state::AppState;

/// Minimum display columns for the secondary Jingle status label when a `--from-chat`
/// return hint is also shown on the right of the room header.
const MIN_HEADER_INFO_WIDTH: usize = 8;

struct HeaderTrailing<'a> {
    jingle_info: &'a str,
    scroll_badge: &'a str,
    return_hint: Option<&'a str>,
    remaining: usize,
}

/// Renders the aligned room header (`surface_input` centered on surface-enabled themes;
/// 2-row header + thin rule in transparent and `NO_COLOR` modes).
pub(super) fn render_room_header(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    effective_scroll: u16,
) {
    let theme = &state.theme;
    let text_row = prepare_pane_header(frame, area, theme.surface_input, false, theme);

    let left = format!("  {}", state.room_header_label("…"));
    let jingle_info = format_jingle_info(state);
    let scroll_badge = format_scroll_badge(effective_scroll, state.unread_below);
    let total_w = usize::from(text_row.width);
    let left_w = Span::raw(&left).width();
    let scroll_w = Span::raw(&scroll_badge).width();

    let mut spans = vec![Span::styled(
        left,
        Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
    )];
    let return_hint = select_return_hint(state, total_w.saturating_sub(left_w + scroll_w + 1));
    push_header_middle_and_right(
        &mut spans,
        &HeaderTrailing {
            jingle_info: &jingle_info,
            scroll_badge: &scroll_badge,
            return_hint: return_hint.as_deref(),
            remaining: total_w.saturating_sub(left_w),
        },
        theme,
    );

    frame.render_widget(Paragraph::new(Line::from(spans)), text_row);
}

fn select_return_hint(state: &AppState, avail: usize) -> Option<String> {
    if !state.launch.from_chat {
        return None;
    }
    let (full, short) = state
        .keymap
        .common
        .global
        .primary_key(CommonGlobalAction::Quit)
        .map_or_else(
            || {
                (
                    t!("room.return_hint_no_key").into_owned(),
                    t!("room.from_chat").into_owned(),
                )
            },
            |key| {
                (
                    t!("room.return_hint", key = key.as_str()).into_owned(),
                    t!("room.return_hint_short", key = key.as_str()).into_owned(),
                )
            },
        );
    if avail >= Span::raw(&full).width() + 2 {
        return Some(full);
    }
    (avail >= Span::raw(&short).width() + 2).then_some(short)
}

fn push_header_middle_and_right(
    spans: &mut Vec<Span<'static>>,
    trailing: &HeaderTrailing<'_>,
    theme: &Theme,
) {
    let scroll_w = Span::raw(trailing.scroll_badge).width();
    let Some(hint) = trailing.return_hint else {
        let trimmed = truncate_to_width(
            trailing.jingle_info,
            trailing.remaining.saturating_sub(scroll_w + 5),
        );
        spans.push(Span::raw("   "));
        spans.push(Span::styled(trimmed, Style::default().fg(theme.text_muted)));
        push_accent_badge(spans, trailing.scroll_badge, theme);
        return;
    };

    let hint_w = Span::raw(hint).width();
    let info_budget = trailing
        .remaining
        .saturating_sub(3 + scroll_w + 2 + hint_w + 2);
    let mut used = 0;
    if info_budget >= MIN_HEADER_INFO_WIDTH {
        let trimmed = truncate_to_width(trailing.jingle_info, info_budget);
        used += 3 + Span::raw(&trimmed).width();
        spans.push(Span::raw("   "));
        spans.push(Span::styled(trimmed, Style::default().fg(theme.text_muted)));
    }
    if !trailing.scroll_badge.is_empty() {
        used += scroll_w;
        push_accent_badge(spans, trailing.scroll_badge, theme);
    }
    let right_margin = if used + 2 + hint_w + 2 <= trailing.remaining {
        2
    } else {
        1
    };
    let pad = trailing
        .remaining
        .saturating_sub(used + hint_w + right_margin)
        .max(2);
    spans.push(Span::raw(" ".repeat(pad)));
    push_accent_badge(spans, hint, theme);
}

fn push_accent_badge(spans: &mut Vec<Span<'static>>, text: &str, theme: &Theme) {
    if !text.is_empty() {
        let style = Style::default()
            .fg(theme.accent_secondary)
            .add_modifier(Modifier::BOLD);
        spans.push(Span::styled(text.to_owned(), style));
    }
}

fn format_jingle_info(state: &AppState) -> String {
    match (&state.voice_state, &state.audio_status) {
        (_, Some(AudioDeviceStatus::Unavailable { .. })) => {
            t!("room.stage_unavailable").into_owned()
        }
        (VoiceState::Connected { relayed: true }, Some(AudioDeviceStatus::ListenOnly { .. })) => {
            t!("room.stage_listen_only_relayed").into_owned()
        }
        (VoiceState::Connected { relayed: false }, Some(AudioDeviceStatus::ListenOnly { .. })) => {
            t!("room.stage_listen_only").into_owned()
        }
        (VoiceState::Connected { relayed: true }, _) => t!("room.stage_live_relayed").into_owned(),
        (VoiceState::Connected { relayed: false }, _) => t!("room.stage_live").into_owned(),
        (VoiceState::Connecting, _) => t!("room.stage_connecting").into_owned(),
        (VoiceState::Idle | VoiceState::Disconnected, _) => t!("room.stage_waiting").into_owned(),
    }
}

fn format_scroll_badge(effective_scroll: u16, unread_below: usize) -> String {
    if effective_scroll == 0 {
        String::new()
    } else if unread_below > 0 {
        format!("  ↓ {unread_below}")
    } else {
        "  ↓".to_owned()
    }
}
