//! Top-level open Charm-inspired Ratatui layout and rendering entry point.

mod messages;
mod onboarding;
mod sidebar;

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::{
    state::{AppState, Screen},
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
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),            // channel header + thin rule
            Constraint::Min(6),               // author-grouped message stream
            Constraint::Length(toast_height), // dismissible error toast
            Constraint::Length(1),            // thin rule above composer
            Constraint::Length(2),            // open Charm composer
        ])
        .split(area);

    messages::render_header(frame, sections[0], state);
    messages::render_stream(frame, sections[1], state);
    if let Some(err) = &state.error_banner {
        render_error_toast(frame, sections[2], err, &state.theme);
    }
    render_horizontal_divider(frame, sections[3], &state.theme);
    render_composer_placeholder(frame, sections[4], state);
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

fn render_composer_placeholder(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let line = Line::from(vec![
        Span::styled(
            "  ┃ ",
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            t!("composer.readonly_hint").into_owned(),
            Style::default().fg(state.theme.text_muted),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), area);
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

    let line = Line::from(vec![
        Span::raw(" "),
        Span::styled(
            format!(" {} ", t!("status.readonly")),
            state.theme.pill_style(),
        ),
        Span::styled(
            format!("  {workspace} / {channel}"),
            Style::default().fg(state.theme.text),
        ),
        Span::styled(
            format!("  •  {count}"),
            Style::default().fg(state.theme.text_muted),
        ),
    ]);

    frame.render_widget(Paragraph::new(line), area);
}

fn render_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let focus = t!("help.focus");
    let nav = t!("help.nav");
    let open = t!("help.open");
    let scroll = t!("help.scroll");
    let switch = t!("help.switch");
    let quit = t!("help.quit");

    let line = build_help_bar_line(
        &[
            ("Tab", &focus),
            ("↑/↓", &nav),
            ("↵", &open),
            ("PgUp/PgDn", &scroll),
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
