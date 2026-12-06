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
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use crate::{
    format::sanitize_terminal_text,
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
    let error_toast = state
        .error_banner
        .as_deref()
        .map(|err| build_error_toast(err, &state.theme));
    let toast_height = error_toast.as_ref().map_or(0, |toast| {
        u16::try_from(toast.line_count(area.width))
            .unwrap_or(2)
            .clamp(1, 3)
    });
    let typing_text = state.typing_banner().map(|s| sanitize_terminal_text(&s));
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
    if let Some(toast) = error_toast {
        frame.render_widget(toast, sections[2]);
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

fn build_error_toast(message: &str, theme: &Theme) -> Paragraph<'static> {
    let safe = sanitize_terminal_text(message);
    let dismiss = t!("error.dismiss_hint").into_owned();
    let line = Line::from(vec![
        Span::styled(
            "  ┃ ",
            Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("! {safe}  "), Style::default().fg(theme.error)),
        Span::styled(dismiss, Style::default().fg(theme.text_muted)),
    ]);
    Paragraph::new(line).wrap(Wrap { trim: false })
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
    let workspace = state.active_server().map_or_else(
        || t!("app.name").into_owned(),
        |s| sanitize_terminal_text(&s.display_name),
    );
    let channel = state.active_channel().map_or_else(
        || "—".to_owned(),
        |c| format!("#{}", sanitize_terminal_text(&c.label)),
    );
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
    let switch = t!("help.switch");
    let quit = t!("help.quit");

    let line = match state.focus {
        FocusPane::Composer => {
            let send = t!("help.send");
            let newline = t!("help.newline");
            build_help_bar_line(
                &[
                    ("↵", &send),
                    ("Shift+↵", &newline),
                    ("Tab", &focus),
                    ("Alt+↑/↓", &switch),
                    ("Ctrl+C", &quit),
                ],
                &state.theme,
            )
        }
        FocusPane::Sidebar => {
            let nav = t!("help.nav");
            let open = t!("help.open");
            build_help_bar_line(
                &[
                    ("↑/↓", &nav),
                    ("↵", &open),
                    ("Tab", &focus),
                    ("Alt+↑/↓", &switch),
                    ("Ctrl+C", &quit),
                ],
                &state.theme,
            )
        }
        FocusPane::Messages => {
            let scroll = t!("help.scroll");
            build_help_bar_line(
                &[
                    ("↑/↓", &scroll),
                    ("Tab", &focus),
                    ("Alt+↑/↓", &switch),
                    ("Ctrl+C", &quit),
                ],
                &state.theme,
            )
        }
    };
    frame.render_widget(Paragraph::new(line), area);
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

#[cfg(test)]
mod tests {
    use kchat_api::models::{channel::Channel, post::Post};
    use ratatui::{Terminal, backend::TestBackend};
    use uuid::Uuid;

    use super::draw;
    use crate::{
        state::{AppState, FocusPane, LoadStatus},
        theme::{Theme, ThemePreset},
    };

    fn render_to_string(
        state: &AppState,
        width: u16,
        height: u16,
    ) -> Result<String, std::convert::Infallible> {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend)?;
        terminal.draw(|frame| draw(frame, state))?;
        Ok((0..height)
            .map(|y| {
                (0..width)
                    .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n"))
    }

    fn make_post(
        id: u128,
        channel_id: Uuid,
        message: &str,
        create_at: u64,
    ) -> Result<Post, serde_json::Error> {
        let json = serde_json::json!({
            "id": Uuid::from_u128(id),
            "channel_id": channel_id,
            "user_id": Uuid::from_u128(99),
            "message": message,
            "create_at": create_at,
        });
        serde_json::from_value(json)
    }

    #[test]
    fn wrapped_messages_keep_newest_tail_visible_and_strip_ansi_escapes()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut state = AppState::new(Theme::from_preset(ThemePreset::Charm));
        let ch: Channel = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"general\u001b[2J","name":"general"}"#,
        )?;
        let ch_id = ch.id;
        state.channels = vec![ch];
        state.active_channel_id = Some(ch_id);
        state.load_status = LoadStatus::Ready;
        state.rebuild_sidebar();

        let long_body = "word ".repeat(45);
        state.posts = vec![
            make_post(1, ch_id, &long_body, 1_765_026_000_000)?,
            make_post(2, ch_id, &long_body, 1_765_026_010_000)?,
            make_post(3, ch_id, &long_body, 1_765_026_020_000)?,
            make_post(
                4,
                ch_id,
                &format!("\x1b]52;c;ZGF0YQ==\x07{long_body}FINAL_TAIL_MARKER"),
                1_765_026_030_000,
            )?,
        ];
        state.posts_revision = 2;

        let out = render_to_string(&state, 80, 24)?;
        assert!(out.contains("FINAL_TAIL_MARKER"));
        assert!(!out.contains('\x1b'));
        assert!(!out.contains('\x07'));
        assert!(state.last_max_scroll.get() > 0);
        Ok(())
    }

    #[test]
    fn error_toast_wraps_and_help_bar_is_pane_aware_on_80x24()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut state = AppState::new(Theme::from_preset(ThemePreset::Charm));
        state.load_status = LoadStatus::Ready;
        state.error_banner =
            Some("Network error: unable to reach kchat.infomaniak.com.".to_owned());
        state.focus = FocusPane::Sidebar;

        let out = render_to_string(&state, 80, 24)?;
        assert!(out.contains("kchat.infomaniak.com"));
        assert!(out.contains("[Esc]"));
        assert!(out.contains("[Ctrl+C]"));
        assert!(out.contains("[↑/↓]"));
        assert!(!out.contains("[Shift+↵]"));
        Ok(())
    }
}
