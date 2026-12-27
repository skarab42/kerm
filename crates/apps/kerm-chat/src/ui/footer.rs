//! Footer chrome: priority-aware status strip and custom status formatting.

use kerm_chat_rt::ConnectionState;
use kerm_tui::{Theme, format_inline_text, resolve_shortcode_glyph};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{presence_dot, sidebar::truncate_to_width};
use crate::{format::sanitize_terminal_text, state::AppState};

/// Renders the bottom status strip: compact (`  ● <user> · <status>`) when aligned under the
/// sidebar (`area.width <= 32`), or priority-truncated full-width strip in transparent/`NO_COLOR`.
pub(super) fn render_status_strip(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let max_width = usize::from(area.width);
    if max_width <= 32 {
        render_compact_status_strip(frame, area, state, max_width);
        return;
    }

    let (dot, dot_color) = connection_dot(&state.connection_state, &state.theme);
    let prefix = Span::styled(format!("  {dot} "), Style::default().fg(dot_color));

    let suffix_spans = collect_status_suffix_spans(state, dot_color, max_width);
    let suffix_width: usize = suffix_spans.iter().map(Span::width).sum();
    let target_budget = max_width
        .saturating_sub(prefix.width())
        .saturating_sub(suffix_width);

    let workspace = state.active_server().map_or_else(
        || t!("app.name").into_owned(),
        |s| sanitize_terminal_text(&s.display_name),
    );
    let channel = state
        .active_channel_display_target()
        .map_or_else(|| "—".to_owned(), |target| sanitize_terminal_text(&target));
    let target = truncate_to_width(&format!("{workspace} / {channel}"), target_budget);

    let mut spans = vec![
        prefix,
        Span::styled(target, Style::default().fg(state.theme.text)),
    ];
    spans.extend(suffix_spans);
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_compact_status_strip(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    max_width: usize,
) {
    let theme = &state.theme;
    let (glyph, color, label, label_style, is_alert) = compact_status_entry(state);
    let prefix = Span::styled(format!("  {glyph} "), Style::default().fg(color));
    let budget = max_width.saturating_sub(prefix.width());

    let mut spans = vec![prefix];
    if let Some(ver) = state.available_update_version.as_deref() {
        let badge = kerm_tui::format_update_badge(ver);
        let sep = " · ";
        let badge_w = Span::raw(sep).width() + Span::raw(&badge).width();
        if (!is_alert && budget > badge_w + 2) || Span::raw(&label).width() + badge_w <= budget {
            let trimmed = truncate_to_width(&label, budget.saturating_sub(badge_w));
            spans.push(Span::styled(trimmed, label_style));
            spans.push(Span::styled(sep, Style::default().fg(theme.text_muted)));
            spans.push(Span::styled(badge, Style::default().fg(theme.accent)));
            frame.render_widget(Paragraph::new(Line::from(spans)), area);
            return;
        }
    }
    spans.push(Span::styled(truncate_to_width(&label, budget), label_style));
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn compact_status_entry(state: &AppState) -> (&'static str, Color, String, Style, bool) {
    let theme = &state.theme;
    let (dot, dot_color) = connection_dot(&state.connection_state, theme);
    let muted = Style::default().fg(theme.text_muted);

    if let Some(seq) = state.keymap.pending_prefix() {
        let style = Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD);
        return (
            dot,
            dot_color,
            t!("status.pending_keys", seq = seq.as_str()).into_owned(),
            style,
            true,
        );
    }
    if !state.mouse_capture.is_enabled() {
        return (
            dot,
            dot_color,
            t!("status.mouse_off").into_owned(),
            Style::default().fg(theme.accent_secondary),
            true,
        );
    }
    if let Some(conn) = connection_label(&state.connection_state) {
        return (dot, dot_color, conn, Style::default().fg(dot_color), true);
    }
    if let Some(me) = state.me.as_ref() {
        let (me_dot, me_color) = presence_dot(state.statuses.get(&me.id), theme);
        let name = sanitize_terminal_text(me.display_label());
        let text = state
            .my_custom_status
            .as_ref()
            .map(|c| format_custom_status_preview(c, 12))
            .filter(|s| !s.is_empty())
            .map_or_else(|| name.clone(), |status| format!("{name} · {status}"));
        return (me_dot, me_color, text, muted, false);
    }
    let workspace = state.active_server().map_or_else(
        || t!("app.name").into_owned(),
        |s| sanitize_terminal_text(&s.display_name),
    );
    (dot, dot_color, workspace, muted, false)
}

fn collect_status_suffix_spans(
    state: &AppState,
    dot_color: Color,
    max_width: usize,
) -> Vec<Span<'static>> {
    // Keep at least 14 cells for `  ● ws / #ch`.
    let budget = max_width.saturating_sub(14);
    let pending_spans = build_pending_keys_spans(state);
    let conn_spans = connection_label(&state.connection_state).map_or_default(|text| {
        vec![Span::styled(
            format!("  •  {text}"),
            Style::default().fg(dot_color),
        )]
    });
    let mouse_spans = build_mouse_off_spans(state);
    let me_spans = build_me_presence_spans(state);
    let count_spans = vec![Span::styled(
        format!(
            "  •  {}",
            t!(
                "status.messages_count",
                count = state.stream.buffer.posts.len()
            )
        ),
        Style::default().fg(state.theme.text_muted),
    )];
    let update_spans = build_update_badge_spans(state);

    // Priority order: pending chord > connection state > mouse: off > own presence > message count > update badge.
    let base_w = spans_width(&pending_spans) + spans_width(&conn_spans);
    let mouse_w = spans_width(&mouse_spans);
    let me_w = spans_width(&me_spans);
    let count_w = spans_width(&count_spans);
    let update_w = spans_width(&update_spans);

    let include_mouse = !mouse_spans.is_empty() && base_w + mouse_w <= budget;
    let used_after_mouse = base_w + usize::from(include_mouse) * mouse_w;
    let include_me = !me_spans.is_empty() && used_after_mouse + me_w <= budget;
    let used_after_me = used_after_mouse + usize::from(include_me) * me_w;
    let include_count = used_after_me + count_w <= budget;
    let used_after_count = used_after_me + usize::from(include_count) * count_w;
    let include_update = !update_spans.is_empty() && used_after_count + update_w <= budget;

    let mut out = Vec::new();
    if include_count {
        out.extend(count_spans);
    }
    if include_me {
        out.extend(me_spans);
    }
    if include_update {
        out.extend(update_spans);
    }
    if include_mouse {
        out.extend(mouse_spans);
    }
    out.extend(conn_spans);
    out.extend(pending_spans);
    out
}

fn build_mouse_off_spans(state: &AppState) -> Vec<Span<'static>> {
    if state.mouse_capture.is_enabled() {
        Vec::new()
    } else {
        vec![Span::styled(
            format!("  •  {}", t!("status.mouse_off")),
            Style::default().fg(state.theme.accent_secondary),
        )]
    }
}

fn build_update_badge_spans(state: &AppState) -> Vec<Span<'static>> {
    state
        .available_update_version
        .as_deref()
        .map_or_default(|ver| {
            vec![
                Span::styled("  •  ", Style::default().fg(state.theme.text_muted)),
                Span::styled(
                    kerm_tui::format_update_badge(ver),
                    Style::default().fg(state.theme.accent),
                ),
            ]
        })
}

fn build_pending_keys_spans(state: &AppState) -> Vec<Span<'static>> {
    state.keymap.pending_prefix().map_or_default(|seq| {
        vec![Span::styled(
            format!("  •  {}", t!("status.pending_keys", seq = seq.as_str())),
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        )]
    })
}

fn build_me_presence_spans(state: &AppState) -> Vec<Span<'static>> {
    let Some(me) = state.me.as_ref() else {
        return Vec::new();
    };
    let my_status = state.statuses.get(&me.id);
    let (me_dot, me_color) = presence_dot(my_status, &state.theme);
    let name = sanitize_terminal_text(me.display_label());
    let mut spans = vec![
        Span::styled("  •  ", Style::default().fg(state.theme.text_muted)),
        Span::styled(format!("{me_dot} "), Style::default().fg(me_color)),
        Span::styled(name, Style::default().fg(state.theme.text_muted)),
    ];
    if let Some(custom) = &state.my_custom_status {
        let formatted = format_custom_status_preview(custom, 18);
        if !formatted.is_empty() {
            spans.push(Span::styled(
                format!("  {formatted}"),
                Style::default().fg(state.theme.accent_secondary),
            ));
        }
    }
    spans
}

pub(crate) fn format_custom_status_preview(
    custom: &kerm_chat_api::models::user::CustomStatus,
    max_width: usize,
) -> String {
    let trimmed_emoji = custom.emoji.trim();
    let glyph = if trimmed_emoji.is_empty() {
        String::new()
    } else {
        resolve_shortcode_glyph(trimmed_emoji)
    };
    let clean_text = format_inline_text(custom.text.trim());
    let text_budget = if glyph.is_empty() {
        max_width
    } else {
        max_width.saturating_sub(Span::raw(&glyph).width() + 1)
    };
    let short_text = truncate_to_width(&clean_text, text_budget);
    match (glyph.is_empty(), short_text.is_empty()) {
        (true, true) => String::new(),
        (false, true) => truncate_to_width(&glyph, max_width),
        (true, false) => short_text,
        (false, false) => format!("{glyph} {short_text}"),
    }
}

fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(Span::width).sum()
}

const fn connection_dot(state: &ConnectionState, theme: &Theme) -> (&'static str, Color) {
    match state {
        ConnectionState::Connected => ("●", theme.status_online),
        ConnectionState::Connecting | ConnectionState::Reconnecting { .. } => {
            ("◐", theme.status_away)
        }
        ConnectionState::Disconnected => ("○", theme.error),
    }
}

fn connection_label(state: &ConnectionState) -> Option<String> {
    match state {
        ConnectionState::Connected => None,
        ConnectionState::Connecting => Some(t!("status.connecting").into_owned()),
        ConnectionState::Reconnecting {
            attempt,
            delay_secs,
        } => Some(t!("status.reconnecting", attempt = attempt, delay = delay_secs).into_owned()),
        ConnectionState::Disconnected => Some(t!("status.disconnected").into_owned()),
    }
}
