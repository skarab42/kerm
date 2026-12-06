//! Top-level open Charm-inspired Ratatui layout and rendering entry point.

mod messages;
mod onboarding;
mod overlays;
mod sidebar;
mod status_picker;
#[cfg(test)]
mod tests;
mod theme_picker;

use kchat_realtime::ConnectionState;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use crate::{
    command::SlashCompletion,
    format::sanitize_terminal_text,
    state::{AppState, Banner, BannerKind, FocusPane, LayoutRegions, Overlay, Screen},
    theme::Theme,
};

/// Renders the entire `kirck` TUI frame from [`AppState`].
pub(crate) fn draw(frame: &mut Frame<'_>, state: &AppState) {
    state.layout.set(LayoutRegions::default());
    if let Screen::Onboarding(onboarding_state) = &state.screen {
        onboarding::render(frame, frame.area(), onboarding_state, &state.theme);
        return;
    }

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(10),
            Constraint::Length(1), // thin divider above footer
            Constraint::Length(1), // status strip
            Constraint::Length(1), // breathing space
            Constraint::Length(1), // Charm help bar
        ])
        .split(frame.area());

    let sidebar_width = if frame.area().width < 70 {
        (frame.area().width / 3).clamp(16, 28)
    } else {
        28
    };
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(sidebar_width),
            Constraint::Length(1),
            Constraint::Min(24),
        ])
        .split(root[0]);

    let mut regions = state.layout.get();
    regions.sidebar = columns[0];
    state.layout.set(regions);

    sidebar::render(frame, columns[0], state);
    render_vertical_divider(
        frame,
        columns[1],
        &state.theme,
        state.focus == FocusPane::Sidebar,
    );
    render_chat_column(frame, columns[2], state);
    render_horizontal_divider(frame, root[1], &state.theme, false);
    render_status_strip(frame, root[2], state);
    render_help_bar(frame, root[4], state);
    overlays::render(frame, frame.area(), state);
}

fn render_chat_column(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let banner_toast = state
        .banner
        .as_ref()
        .map(|banner| build_banner_toast(banner, &state.theme));
    let toast_height = banner_toast.as_ref().map_or(0, |toast| {
        u16::try_from(toast.line_count(area.width))
            .unwrap_or(2)
            .clamp(1, 3)
    });
    let completions = if state.focus == FocusPane::Composer && state.overlay == Overlay::None {
        state.slash_completions()
    } else {
        Vec::new()
    };
    let completion_height = u16::from(!completions.is_empty());
    let typing_text = state.typing_banner().map(|s| sanitize_terminal_text(&s));
    let typing_height = u16::from(typing_text.is_some());
    let composer_lines = u16::try_from(state.composer.lines().len().clamp(1, 4)).unwrap_or(1);
    let composer_height = composer_lines.saturating_add(1);

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),                 // channel header + thin rule
            Constraint::Min(6),                    // author-grouped message stream
            Constraint::Length(toast_height),      // dismissible info/error toast
            Constraint::Length(completion_height), // inline slash autocomplete strip
            Constraint::Length(typing_height),     // subtle typing indicator
            Constraint::Length(1),                 // thin rule above composer
            Constraint::Length(composer_height),   // open Charm composer
        ])
        .split(area);

    record_chat_regions(state, sections[0].union(sections[1]), sections[6]);
    messages::render_header(frame, sections[0], state);
    messages::render_stream(frame, sections[1], state);
    if let Some(toast) = banner_toast {
        frame.render_widget(toast, sections[2]);
    }
    if !completions.is_empty() {
        render_completion_strip(frame, sections[3], state, &completions);
    }
    if let Some(typing) = typing_text {
        render_typing_line(frame, sections[4], &typing, &state.theme);
    }
    let composer_focused = state.focus == FocusPane::Composer;
    render_horizontal_divider(frame, sections[5], &state.theme, composer_focused);
    render_composer(frame, sections[6], state);
}

fn render_typing_line(frame: &mut Frame<'_>, area: Rect, typing: &str, theme: &Theme) {
    let line = Line::from(Span::styled(
        format!("  {typing}"),
        Style::default().fg(theme.text_muted),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

fn record_chat_regions(state: &AppState, messages: Rect, composer: Rect) {
    let mut regions = state.layout.get();
    regions.messages = messages;
    regions.composer = composer;
    state.layout.set(regions);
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

fn render_composer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(2), Constraint::Min(10)])
        .split(area);
    frame.render_widget(&state.composer, cols[1]);
}

fn render_vertical_divider(frame: &mut Frame<'_>, area: Rect, theme: &Theme, focused: bool) {
    let (ch, color) = if focused {
        ("┃", theme.accent)
    } else {
        ("│", theme.divider)
    };
    let lines: Vec<Line<'static>> = (0..area.height)
        .map(|_| Line::from(Span::styled(ch, Style::default().fg(color))))
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_horizontal_divider(frame: &mut Frame<'_>, area: Rect, theme: &Theme, focused: bool) {
    let (ch, color) = if focused {
        ("━", theme.accent)
    } else {
        ("─", theme.divider)
    };
    let rule = ch.repeat(usize::from(area.width));
    let line = Line::from(Span::styled(rule, Style::default().fg(color)));
    frame.render_widget(Paragraph::new(line), area);
}

fn render_status_strip(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let workspace = state.active_server().map_or_else(
        || t!("app.name").into_owned(),
        |s| sanitize_terminal_text(&s.display_name),
    );
    let channel = state.active_channel().map_or_else(
        || "—".to_owned(),
        |c| sanitize_terminal_text(&c.display_target()),
    );
    let count = t!("status.messages_count", count = state.posts.len()).into_owned();
    let (dot, dot_color) = connection_dot(&state.connection_state, &state.theme);

    let mut spans = vec![
        Span::styled(format!("  {dot} "), Style::default().fg(dot_color)),
        Span::styled(
            format!("{workspace} / {channel}"),
            Style::default().fg(state.theme.text),
        ),
        Span::styled(
            format!("  •  {count}"),
            Style::default().fg(state.theme.text_muted),
        ),
    ];
    if let Some(me) = state.me.as_ref() {
        let my_status = state.statuses.get(&me.id);
        let (me_dot, me_color) = presence_dot(my_status, &state.theme);
        let name = sanitize_terminal_text(me.display_label());
        spans.push(Span::styled(
            "  •  ",
            Style::default().fg(state.theme.text_muted),
        ));
        spans.push(Span::styled(
            format!("{me_dot} "),
            Style::default().fg(me_color),
        ));
        spans.push(Span::styled(
            name,
            Style::default().fg(state.theme.text_muted),
        ));
    }
    if let Some(conn_text) = connection_label(&state.connection_state) {
        spans.push(Span::styled(
            format!("  •  {conn_text}"),
            Style::default().fg(dot_color),
        ));
    }

    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// Returns the status dot glyph and theme color for a user's [`PresenceState`].
pub(crate) const fn presence_dot(
    status: Option<&kchat_api::models::user::PresenceState>,
    theme: &Theme,
) -> (&'static str, ratatui::style::Color) {
    use kchat_api::models::user::PresenceState;
    match status {
        Some(PresenceState::Online) => ("●", theme.status_online),
        Some(PresenceState::Away) => ("◐", theme.status_away),
        Some(PresenceState::Dnd) => ("●", theme.status_dnd),
        Some(PresenceState::Offline | PresenceState::Other(_)) | None => {
            ("○", theme.status_offline)
        }
    }
}

const fn connection_dot(
    state: &ConnectionState,
    theme: &Theme,
) -> (&'static str, ratatui::style::Color) {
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

fn render_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let entries = help_bar_entries(state.focus);
    let refs: Vec<(&str, &str)> = entries.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let line = build_help_bar_line(&refs, &state.theme);
    frame.render_widget(Paragraph::new(line), area);
}

fn help_bar_entries(focus: FocusPane) -> Vec<(&'static str, String)> {
    let mut items = pane_help_entries(focus);
    items.push(("Ctrl+K", t!("help.quick_switcher").into_owned()));
    items.push(("Tab", t!("help.focus").into_owned()));
    items.push(("Ctrl+C", t!("help.quit").into_owned()));
    items
}

fn pane_help_entries(focus: FocusPane) -> Vec<(&'static str, String)> {
    match focus {
        FocusPane::Composer => vec![
            ("↵", t!("help.send").into_owned()),
            ("Shift+↵", t!("help.newline").into_owned()),
        ],
        FocusPane::Sidebar => vec![
            ("↑/↓", t!("help.nav").into_owned()),
            ("↵", t!("help.open").into_owned()),
        ],
        FocusPane::Messages => vec![
            ("↑/↓", t!("help.scroll").into_owned()),
            ("Alt+↑/↓", t!("help.switch").into_owned()),
        ],
    }
}

/// Builds a consistent Charm-style help bar line with bracketed high-contrast keycap badges.
pub(crate) fn build_help_bar_line(bindings: &[(&str, &str)], theme: &Theme) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];

    for (idx, (key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            spans.push(Span::raw("  "));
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
