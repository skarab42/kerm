//! Centered Charm-style lobby card (mirrors `kerm-chat/src/ui/onboarding.rs` geometry & aesthetics).

use kerm_tui::{
    InputBoxProps, build_help_bar_line, centered_rect, render_input_box as render_shared_input_box,
    sanitize_terminal_text, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph, Wrap},
};
use rust_i18n::t;

use crate::state::{AppState, LobbyField};

/// Renders the centered Charm lobby screen into `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(14), Constraint::Length(1)])
        .split(area);

    let card_area = centered_rect(vertical[0], 78, 20);
    render_card(frame, card_area, state);

    let join = t!("lobby.help_join");
    let next = t!("lobby.help_next");
    let random = t!("lobby.help_random");
    let theme = t!("lobby.help_theme");
    let quit = t!("lobby.help_quit");
    let help = build_help_bar_line(
        &[
            ("↵", &join),
            ("Tab", &next),
            ("Ctrl+N", &random),
            ("Ctrl+T", &theme),
            ("Ctrl+C", &quit),
        ],
        &state.theme,
    );
    frame.render_widget(Paragraph::new(help), vertical[1]);
}

fn render_card(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let outer = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme.border_style(true))
        .title(Span::styled(
            format!(" {} ", t!("app.brand")),
            theme.title_style(true),
        ));
    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .horizontal_margin(2)
        .vertical_margin(1)
        .constraints([
            Constraint::Length(2), // title + subtitle
            Constraint::Length(1), // breathing space
            Constraint::Length(3), // room input
            Constraint::Length(3), // display name input
            Constraint::Length(1), // breathing space
            Constraint::Min(3),    // recent rooms
            Constraint::Length(1), // inline error feedback slot
        ])
        .split(inner);

    render_intro(frame, chunks[0], state);
    render_input_box(frame, chunks[2], LobbyField::Room, state);
    render_input_box(frame, chunks[3], LobbyField::Nick, state);
    render_recent_rooms(frame, chunks[5], state);
    if let Some(err) = &state.banner {
        let safe = sanitize_terminal_text(err);
        let line = Line::from(vec![
            Span::styled(
                "! ",
                Style::default()
                    .fg(theme.error)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(safe, Style::default().fg(theme.error)),
        ]);
        frame.render_widget(Paragraph::new(line), chunks[6]);
    }
}

fn render_intro(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let lines = vec![
        Line::from(Span::styled(
            t!("lobby.title").into_owned(),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            t!("lobby.subtitle").into_owned(),
            Style::default().fg(theme.text_muted),
        )),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

fn render_input_box(frame: &mut Frame<'_>, area: Rect, field: LobbyField, state: &AppState) {
    let (label, value, placeholder) = match field {
        LobbyField::Room => (
            t!("lobby.room_label"),
            state.room_input.as_str(),
            Some(t!("lobby.room_placeholder")),
        ),
        LobbyField::Nick => (t!("lobby.nick_label"), state.nick_input.as_str(), None),
        LobbyField::Recent => return,
    };
    let props = InputBoxProps {
        label: &label,
        value,
        placeholder: placeholder.as_deref().unwrap_or(""),
        focused: state.lobby_field == field,
        masked: false,
    };
    render_shared_input_box(frame, area, &props, &state.theme);
}

fn render_recent_rooms(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let focused = state.lobby_field == LobbyField::Recent;
    let mut lines = vec![Line::from(Span::styled(
        t!("lobby.recent_title").into_owned(),
        Style::default()
            .fg(if focused {
                theme.accent
            } else {
                theme.text_muted
            })
            .add_modifier(Modifier::BOLD),
    ))];

    let max_rows = usize::from(area.height.saturating_sub(1));
    let scroll_offset =
        recent_scroll_offset(state.recent_selected, state.recent_rooms.len(), max_rows);

    let mut regions = state.layout.get();
    regions.lobby_recent = Rect::new(
        area.x,
        area.y.saturating_add(1),
        area.width,
        area.height.saturating_sub(1),
    );
    regions.lobby_recent_offset = scroll_offset;
    state.layout.set(regions);

    if state.recent_rooms.is_empty() {
        lines.push(Line::from(Span::styled(
            t!("lobby.recent_empty").into_owned(),
            Style::default().fg(theme.text_muted),
        )));
    } else {
        let budget = usize::from(area.width).saturating_sub(3);
        for (idx, room) in state
            .recent_rooms
            .iter()
            .enumerate()
            .skip(scroll_offset)
            .take(max_rows)
        {
            let selected = focused && idx == state.recent_selected;
            let prefix = if selected { "▎ " } else { "  " };
            let label = truncate_to_width(&sanitize_terminal_text(room), budget);
            let style = if selected {
                theme.selection_style().add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            };
            lines.push(Line::from(Span::styled(format!("{prefix}{label}"), style)));
        }
    }

    frame.render_widget(Paragraph::new(lines), area);
}

fn recent_scroll_offset(selected: usize, total: usize, max_rows: usize) -> usize {
    if max_rows == 0 || selected < max_rows {
        0
    } else {
        selected
            .saturating_sub(max_rows.saturating_sub(1))
            .min(total.saturating_sub(max_rows))
    }
}
