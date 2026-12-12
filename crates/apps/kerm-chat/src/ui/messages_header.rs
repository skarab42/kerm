//! Channel header rendering with topic truncation and scroll-position badge.

use kerm_chat_api::models::channel::ChannelType;
use kerm_tui::{Theme, format_inline_text, render_horizontal_divider};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};
use rust_i18n::t;

use super::sidebar::truncate_to_width;
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelEntry, FocusPane, Overlay, channel_kind_glyph},
};

/// Renders the clean channel header + thin bottom rule into `area`.
pub(super) fn render_header(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);
    let focused = state.focus == FocusPane::Messages && state.overlay == Overlay::None;
    let header_line = build_header_line(state, focused, usize::from(rows[0].width));
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(header_line), rows[0]);
    render_horizontal_divider(frame, rows[1], &state.theme, focused);
}

fn build_header_line(state: &AppState, focused: bool, width: usize) -> Line<'static> {
    let title_color = if focused {
        state.theme.accent
    } else {
        state.theme.text
    };
    let title_style = Style::default()
        .fg(title_color)
        .add_modifier(Modifier::BOLD);

    let Some(entry) = state.active_channel() else {
        return Line::from(Span::styled(
            format!("  {}", t!("messages.title")),
            title_style,
        ));
    };

    let scroll_badge = build_scroll_badge(state);
    let badge_w = scroll_badge.as_ref().map_or(0, |s| s.width() + 3);

    let mut spans = build_channel_title_spans(entry, title_style, &state.theme);
    let left_w: usize = spans.iter().map(Span::width).sum();

    if let Some(topic) = extract_channel_topic(entry) {
        let topic_budget = width.saturating_sub(left_w + badge_w + 3);
        if topic_budget >= 4 {
            let trimmed = truncate_to_width(&topic, topic_budget);
            spans.push(Span::styled(
                format!("   {trimmed}"),
                Style::default().fg(state.theme.text_muted),
            ));
        }
    }

    if let Some(badge) = scroll_badge {
        let used: usize = spans.iter().map(Span::width).sum();
        if used + 2 + badge.width() < width {
            let gap = width.saturating_sub(used + badge.width() + 1);
            spans.push(Span::raw(" ".repeat(gap)));
            spans.push(badge);
        }
    }
    Line::from(spans)
}

fn build_scroll_badge(state: &AppState) -> Option<Span<'static>> {
    let scroll = state.stream.scroll_from_bottom.get();
    let text = if scroll > 0 {
        t!("messages.scroll_badge", lines = scroll).into_owned()
    } else if state.is_detached_from_live_tail() {
        t!("messages.detached_badge").into_owned()
    } else {
        return None;
    };
    Some(Span::styled(
        text,
        Style::default()
            .fg(state.theme.accent_secondary)
            .add_modifier(Modifier::BOLD),
    ))
}

fn build_channel_title_spans(
    entry: &ChannelEntry,
    title_style: Style,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let label = sanitize_terminal_text(&entry.label);
    let glyph = channel_kind_glyph(entry.channel.kind);
    let mut spans = vec![Span::raw("  ")];
    if entry.channel.kind == ChannelType::Direct {
        let (dot, dot_color) = crate::ui::presence_dot(entry.peer_status.as_ref(), theme);
        spans.push(Span::styled(
            format!("{dot} "),
            Style::default().fg(dot_color),
        ));
    }
    spans.push(Span::styled(format!("{glyph} {label}"), title_style));
    spans
}

fn extract_channel_topic(entry: &ChannelEntry) -> Option<String> {
    entry
        .channel
        .header
        .as_deref()
        .or(entry.channel.purpose.as_deref())
        .map(format_inline_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}
