//! Top-level open Charm-inspired Ratatui layout and rendering entry point.

mod messages;
mod onboarding;
mod sidebar;

use kchat_realtime::ConnectionState;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::{
    state::{AppState, FocusPane, Screen},
    theme::Theme,
};

/// Renders the entire `kirck` TUI frame from [`AppState`].
pub(crate) fn draw(frame: &mut Frame<'_>, state: &AppState) {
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

    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(28),
            Constraint::Length(1),
            Constraint::Min(32),
        ])
        .split(root[0]);

    sidebar::render(frame, columns[0], state);
    render_vertical_divider(frame, columns[1], &state.theme);
    render_chat_column(frame, columns[2], state);
    render_horizontal_divider(frame, root[1], &state.theme);
    render_status_strip(frame, root[2], state);
    render_help_bar(frame, root[4], state);
}

fn render_chat_column(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let toast_height = if state.error_banner.is_some() { 2 } else { 0 };
    let typing_text = state.typing_banner();
    let typing_height = u16::from(typing_text.is_some());
    let composer_lines = u16::try_from(state.composer.lines().len().clamp(1, 4)).unwrap_or(1);
    let composer_height = composer_lines.saturating_add(1);

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),               // channel header + thin rule
            Constraint::Min(6),                  // author-grouped message stream
            Constraint::Length(toast_height),    // dismissible error toast
            Constraint::Length(typing_height),   // subtle typing indicator
            Constraint::Length(1),               // thin rule above composer
            Constraint::Length(composer_height), // open Charm composer
        ])
        .split(area);

    messages::render_header(frame, sections[0], state);
    messages::render_stream(frame, sections[1], state);
    if let Some(err) = &state.error_banner {
        render_error_toast(frame, sections[2], err, &state.theme);
    }
    if let Some(typing) = typing_text {
        let line = Line::from(Span::styled(
            format!("  {typing}"),
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(line), sections[3]);
    }
    render_horizontal_divider(frame, sections[4], &state.theme);
    render_composer(frame, sections[5], state);
}

fn render_error_toast(frame: &mut Frame<'_>, area: Rect, message: &str, theme: &Theme) {
    let dismiss = t!("error.dismiss_hint").into_owned();
    let line = Line::from(vec![
        Span::styled(
            "  ┃ ",
            Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("! {message}  "), Style::default().fg(theme.error)),
        Span::styled(dismiss, Style::default().fg(theme.text_muted)),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn render_composer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let focused = state.focus == FocusPane::Composer;
    let gutter_color = if focused {
        state.theme.accent
    } else {
        state.theme.border_inactive
    };

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(4), Constraint::Min(10)])
        .split(area);

    let gutter_lines: Vec<Line<'static>> = (0..area.height)
        .map(|_| {
            Line::from(Span::styled(
                "  ┃ ",
                Style::default()
                    .fg(gutter_color)
                    .add_modifier(Modifier::BOLD),
            ))
        })
        .collect();
    frame.render_widget(Paragraph::new(gutter_lines), cols[0]);
    frame.render_widget(&state.composer, cols[1]);
}

fn render_vertical_divider(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let lines: Vec<Line<'static>> = (0..area.height)
        .map(|_| Line::from(Span::styled("│", Style::default().fg(theme.divider))))
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_horizontal_divider(frame: &mut Frame<'_>, area: Rect, theme: &Theme) {
    let rule = "─".repeat(usize::from(area.width));
    let line = Line::from(Span::styled(rule, Style::default().fg(theme.divider)));
    frame.render_widget(Paragraph::new(line), area);
}

fn render_status_strip(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let workspace = state
        .active_server()
        .map_or_else(|| t!("app.name").into_owned(), |s| s.display_name.clone());
    let channel = state
        .active_channel()
        .map_or_else(|| "—".to_owned(), |c| format!("#{}", c.label));
    let count = t!("status.messages_count", count = state.posts.len()).into_owned();
    let (dot, dot_color) = connection_dot(&state.connection_state, &state.theme);

    let line = Line::from(vec![
        Span::styled(format!("  {dot} "), Style::default().fg(dot_color)),
        Span::styled(
            format!("{workspace} / {channel}"),
            Style::default().fg(state.theme.text),
        ),
        Span::styled(
            format!("  •  {count}"),
            Style::default().fg(state.theme.text_muted),
        ),
    ]);

    frame.render_widget(Paragraph::new(line), area);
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
        ConnectionState::Disconnected => ("●", theme.error),
    }
}

fn render_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let focus = t!("help.focus");
    let send = t!("help.send");
    let newline = t!("help.newline");
    let switch = t!("help.switch");
    let quit = t!("help.quit");

    let line = build_help_bar_line(
        &[
            ("↵", &send),
            ("Shift+↵", &newline),
            ("Tab", &focus),
            ("Alt+↑/↓", &switch),
            ("Ctrl+C", &quit),
        ],
        &state.theme,
    );
    frame.render_widget(Paragraph::new(line), area);
}

/// Builds a consistent Charm-style help bar line with bracketed high-contrast keycap badges.
pub(crate) fn build_help_bar_line(bindings: &[(&str, &str)], theme: &Theme) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];

    for (idx, (key, action)) in bindings.iter().enumerate() {
        if idx > 0 {
            spans.push(Span::styled("  •  ", Style::default().fg(theme.text_muted)));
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
