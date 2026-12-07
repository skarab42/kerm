//! Footer chrome: priority-aware status strip and responsive Charm-style help bar.

use kchat_realtime::ConnectionState;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::{presence_dot, sidebar::truncate_to_width};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, FocusPane},
    theme::Theme,
};

/// Renders the bottom status strip with priority-based truncation so connection state
/// and own presence remain visible on 80-column terminals.
pub(super) fn render_status_strip(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let max_width = usize::from(area.width);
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
    let channel = state.active_channel().map_or_else(
        || "—".to_owned(),
        |c| sanitize_terminal_text(&c.display_target()),
    );
    let target = truncate_to_width(&format!("{workspace} / {channel}"), target_budget);

    let mut spans = vec![
        prefix,
        Span::styled(target, Style::default().fg(state.theme.text)),
    ];
    spans.extend(suffix_spans);
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn collect_status_suffix_spans(
    state: &AppState,
    dot_color: Color,
    max_width: usize,
) -> Vec<Span<'static>> {
    // Keep at least 14 cells for `  ● ws / #ch`.
    let min_left = 14;
    let budget = max_width.saturating_sub(min_left);

    let conn_spans = connection_label(&state.connection_state).map_or_default(|text| {
        vec![Span::styled(
            format!("  •  {text}"),
            Style::default().fg(dot_color),
        )]
    });
    let me_spans = build_me_presence_spans(state);
    let count_spans = vec![Span::styled(
        format!(
            "  •  {}",
            t!("status.messages_count", count = state.posts.len())
        ),
        Style::default().fg(state.theme.text_muted),
    )];

    // Priority order: connection state > own presence > message count.
    let conn_w = spans_width(&conn_spans);
    let me_w = spans_width(&me_spans);
    let count_w = spans_width(&count_spans);

    let include_me = !me_spans.is_empty() && conn_w + me_w <= budget;
    let include_count = conn_w + usize::from(include_me) * me_w + count_w <= budget;

    let mut out = Vec::new();
    if include_count {
        out.extend(count_spans);
    }
    if include_me {
        out.extend(me_spans);
    }
    out.extend(conn_spans);
    out
}

fn build_me_presence_spans(state: &AppState) -> Vec<Span<'static>> {
    let Some(me) = state.me.as_ref() else {
        return Vec::new();
    };
    let my_status = state.statuses.get(&me.id);
    let (me_dot, me_color) = presence_dot(my_status, &state.theme);
    let name = sanitize_terminal_text(me.display_label());
    vec![
        Span::styled("  •  ", Style::default().fg(state.theme.text_muted)),
        Span::styled(format!("{me_dot} "), Style::default().fg(me_color)),
        Span::styled(name, Style::default().fg(state.theme.text_muted)),
    ]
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

/// Renders the bottom Charm-style help bar, adapting spacing and optional items to `area.width`.
pub(super) fn render_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let entries = help_bar_entries(state.focus);
    let max_width = usize::from(area.width);
    let line = build_responsive_help_bar(&entries, max_width, &state.theme);
    frame.render_widget(Paragraph::new(line), area);
}

fn help_bar_entries(focus: FocusPane) -> Vec<(&'static str, String)> {
    let mut items = pane_help_entries(focus);
    items.push(("Ctrl+K", t!("help.quick_switcher").into_owned()));
    items.push(("Tab", t!("help.focus").into_owned()));
    items.push(("/?", t!("help.help_cmd").into_owned()));
    items.push(("Ctrl+C", t!("help.quit").into_owned()));
    items
}

fn pane_help_entries(focus: FocusPane) -> Vec<(&'static str, String)> {
    let pairs: &[(&'static str, &'static str)] = match focus {
        FocusPane::Composer => &[("↵", "help.send"), ("Shift+↵", "help.newline")],
        FocusPane::Sidebar => &[("↑/↓", "help.nav"), ("↵", "help.open")],
        FocusPane::Messages => &[
            ("↑/↓", "help.scroll"),
            ("↵", "help.thread"),
            ("Alt+↑/↓", "help.switch"),
        ],
        FocusPane::ThreadMessages => &[
            ("↑/↓", "help.scroll"),
            ("↵", "help.reply"),
            ("Esc", "help.close"),
        ],
        FocusPane::ThreadComposer => &[
            ("↵", "help.reply"),
            ("Shift+↵", "help.newline"),
            ("Esc", "help.close"),
        ],
    };
    pairs
        .iter()
        .map(|&(key, i18n_key)| (key, t!(i18n_key).into_owned()))
        .collect()
}

fn build_responsive_help_bar(
    entries: &[(&str, String)],
    max_width: usize,
    theme: &Theme,
) -> Line<'static> {
    let refs: Vec<(&str, &str)> = entries.iter().map(|(k, v)| (*k, v.as_str())).collect();
    if help_bar_width(&refs, 2) <= max_width {
        return build_help_bar_with_gap(&refs, "  ", theme);
    }
    if help_bar_width(&refs, 1) <= max_width {
        return build_help_bar_with_gap(&refs, " ", theme);
    }
    // Drop optional lower-priority `Tab` cue first on tight 80-column widths.
    let compact: Vec<(&str, &str)> = refs.into_iter().filter(|(key, _)| *key != "Tab").collect();
    build_help_bar_with_gap(&compact, " ", theme)
}

fn help_bar_width(bindings: &[(&str, &str)], gap: usize) -> usize {
    let mut total = 1; // leading space
    for (idx, (key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            total += gap;
        }
        total += Span::raw(*key).width() + 3 + Span::raw(*action).width(); // `[key] action`
    }
    total
}

/// Builds a consistent Charm-style help bar line with bracketed high-contrast keycap badges.
pub(crate) fn build_help_bar_line(bindings: &[(&str, &str)], theme: &Theme) -> Line<'static> {
    build_help_bar_with_gap(bindings, "  ", theme)
}

fn build_help_bar_with_gap(bindings: &[(&str, &str)], gap: &str, theme: &Theme) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];

    for (idx, (key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw(gap.to_owned()));
        }
        spans.push(Span::styled(
            format!("[{key}]"),
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(
            format!(" {action}"),
            Style::default().fg(theme.text_muted),
        ));
    }

    Line::from(spans)
}
