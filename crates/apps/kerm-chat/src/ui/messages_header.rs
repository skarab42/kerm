//! Channel header rendering with topic truncation and scroll-position badge.

use kerm_chat_api::models::channel::{Channel, ChannelType};
use kerm_chat_core::channel_lifecycle::channel_display_name;
use kerm_tui::{CommonGlobalAction, Theme, format_inline_text, prepare_pane_header};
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
    format::sanitize_terminal_text,
    keymap::{ChatComposerAction, ChatMessagesAction},
    state::{AppState, ChannelEntry, FocusPane, Overlay, channel_kind_glyph},
};

/// Renders the aligned channel header into `area` (`surface_input` centered on surface-enabled
/// themes; 2-row header + focus rule in transparent and `NO_COLOR` modes).
pub(super) fn render_header(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let focused = state.focus == FocusPane::Messages && state.overlay == Overlay::None;
    let text_row = prepare_pane_header(
        frame,
        area,
        state.theme.surface_input,
        focused,
        &state.theme,
    );
    let header_line = build_header_line(state, focused, usize::from(text_row.width));
    frame.render_widget(Paragraph::new(header_line), text_row);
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

    let (mut spans, channel) = if let Some(entry) = state.active_channel_entry() {
        (
            build_channel_title_spans(state, entry, title_style, &state.theme),
            &entry.channel,
        )
    } else if let Some(preview) = state.preview_channel.as_ref() {
        (
            build_preview_title_spans(preview, title_style, &state.theme),
            preview,
        )
    } else {
        return Line::from(Span::styled(
            format!("  {}", t!("messages.title")),
            title_style,
        ));
    };

    let scroll_badge = build_scroll_badge(state);
    let badge_w = scroll_badge.as_ref().map_or(0, |s| s.width() + 3);
    let left_w: usize = spans.iter().map(Span::width).sum();

    if let Some(topic) = extract_channel_topic(channel) {
        let topic_budget = width.saturating_sub(left_w + badge_w + 5);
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
            let right_margin = 1 + usize::from(used + 2 + badge.width() + 2 <= width);
            let gap = width.saturating_sub(used + badge.width() + right_margin);
            spans.push(Span::raw(" ".repeat(gap)));
            spans.push(badge);
        }
    }
    Line::from(spans)
}

fn build_preview_title_spans(
    channel: &Channel,
    title_style: Style,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let label = sanitize_terminal_text(channel_display_name(channel));
    let glyph = channel_kind_glyph(channel.kind);
    let badge = format!(" {} ", t!("preview.header_badge"));
    vec![
        Span::raw("  "),
        Span::styled(format!("{glyph} {label}"), title_style),
        Span::raw("  "),
        Span::styled(badge, theme.badge_style(theme.accent_secondary)),
    ]
}

/// Formats the stream scroll-position badge using the active `JumpBottom` binding (or omitting
/// the key suffix when unbound).
pub(super) fn format_scroll_badge(state: &AppState, scroll: u16) -> String {
    state
        .keymap
        .messages
        .primary_key(ChatMessagesAction::JumpBottom)
        .map_or_else(
            || t!("messages.scroll_badge_no_key", lines = scroll).into_owned(),
            |key| t!("messages.scroll_badge", lines = scroll, key = key.as_str()).into_owned(),
        )
}

fn build_scroll_badge(state: &AppState) -> Option<Span<'static>> {
    let scroll = state.stream.scroll_from_bottom.get();
    let text = if scroll > 0 {
        format_scroll_badge(state, scroll)
    } else if state.is_detached_from_live_tail() {
        state
            .keymap
            .messages
            .primary_key(ChatMessagesAction::JumpBottom)
            .map_or_else(
                || t!("messages.detached_badge_no_key").into_owned(),
                |key| t!("messages.detached_badge", key = key.as_str()).into_owned(),
            )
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
    state: &AppState,
    entry: &ChannelEntry,
    title_style: Style,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let label = state.format_channel_label(entry);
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

fn extract_channel_topic(channel: &Channel) -> Option<String> {
    channel
        .header
        .as_deref()
        .or(channel.purpose.as_deref())
        .map(format_inline_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// Renders the frameless left-accent (`┃`) Join banner replacing the composer in Public Channel
/// Preview Mode.
pub(super) fn render_preview_banner(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    focused: bool,
) {
    let Some(channel) = state.preview_channel.as_ref() else {
        return;
    };
    let theme = &state.theme;
    let accent_color = if focused {
        theme.accent
    } else {
        theme.border_inactive
    };
    let bar = Span::styled(
        " ┃ ",
        Style::default()
            .fg(accent_color)
            .add_modifier(Modifier::BOLD),
    );
    let safe_name = sanitize_terminal_text(channel_display_name(channel));
    let budget = usize::from(area.width).saturating_sub(4);

    let line1_text = if state.joining_channel_id == Some(channel.id) {
        let spinner = state.spinner_glyph();
        format!(
            "{spinner} {}",
            t!("preview.joining_banner", name = safe_name.as_str())
        )
    } else {
        t!("preview.banner_title", name = safe_name.as_str()).into_owned()
    };
    let line1 = Line::from(vec![
        bar.clone(),
        Span::styled(
            truncate_to_width(&line1_text, budget),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
    ]);

    let hint = build_preview_action_hint(state);
    let line2 = Line::from(vec![
        bar,
        Span::styled(
            truncate_to_width(&hint, budget),
            Style::default().fg(theme.accent_secondary),
        ),
    ]);

    frame.render_widget(Paragraph::new(vec![line1, line2]), area);
}

fn build_preview_action_hint(state: &AppState) -> String {
    let mut parts = Vec::with_capacity(2);
    if let Some(key) = state.keymap.composer.primary_key(ChatComposerAction::Send) {
        parts.push(t!("preview.banner_action_join", key = key.as_str()).into_owned());
    }
    if let Some(key) = state
        .keymap
        .common
        .global
        .primary_key(CommonGlobalAction::Dismiss)
    {
        parts.push(t!("preview.banner_action_close", key = key.as_str()).into_owned());
    }
    parts.join("   ")
}
