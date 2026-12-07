//! Pre-call Charm lobby screen for joining/creating a room or picking a recent room.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};
use rust_i18n::t;

use crate::state::{AppState, LobbyField};

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let [_, center_row, footer] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(17),
        Constraint::Length(2),
    ])
    .areas(area);

    let card_width = area.width.min(68);
    let [_, card, _] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(card_width),
        Constraint::Fill(1),
    ])
    .areas(center_row);

    draw_card(frame, card, state);
    draw_footer(frame, footer, state);
}

fn draw_card(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let [header, _, room_box, nick_box, _, recent, banner] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Length(1),
    ])
    .areas(area);

    let brand_line = Line::from(vec![
        Span::styled(format!(" {} ", t!("app.brand")), theme.pill_style()),
        Span::raw("  "),
        Span::styled(
            t!("lobby.title").into_owned(),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
    ]);
    let sub_line = Line::from(Span::styled(
        t!("lobby.subtitle").into_owned(),
        Style::default().fg(theme.text_muted),
    ));
    frame.render_widget(Paragraph::new(vec![brand_line, sub_line]), header);

    draw_input_box(
        frame,
        room_box,
        &t!("lobby.room_label"),
        LobbyField::Room,
        state,
    );
    draw_input_box(
        frame,
        nick_box,
        &t!("lobby.nick_label"),
        LobbyField::Nick,
        state,
    );
    draw_recent_rooms(frame, recent, state);

    if let Some(err) = &state.banner {
        frame.render_widget(
            Paragraph::new(err.as_str()).style(Style::default().fg(theme.error)),
            banner,
        );
    }
}

fn draw_input_box(
    frame: &mut Frame<'_>,
    area: Rect,
    label: &str,
    field: LobbyField,
    state: &AppState,
) {
    let theme = &state.theme;
    let focused = state.lobby_field == field;
    let value = match field {
        LobbyField::Room => state.room_input.as_str(),
        LobbyField::Nick => state.nick_input.as_str(),
        LobbyField::Recent => "",
    };
    let display = if focused {
        format!("{value}▎")
    } else {
        value.to_owned()
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme.border_style(focused))
        .title(Span::styled(
            format!(" {label} "),
            theme.title_style(focused),
        ));
    let widget = Paragraph::new(display)
        .style(Style::default().fg(theme.text))
        .block(block);
    frame.render_widget(widget, area);
}

fn draw_recent_rooms(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let focused = state.lobby_field == LobbyField::Recent;
    let mut lines = vec![Line::from(Span::styled(
        t!("lobby.recent_title").into_owned(),
        theme.title_style(focused),
    ))];

    if state.recent_rooms.is_empty() {
        lines.push(Line::from(Span::styled(
            t!("lobby.recent_empty").into_owned(),
            Style::default().fg(theme.text_muted),
        )));
    } else {
        for (idx, room) in state.recent_rooms.iter().take(5).enumerate() {
            let selected = focused && idx == state.recent_selected;
            let prefix = if selected { "▎ " } else { "  " };
            let style = if selected {
                theme.selection_style()
            } else {
                Style::default().fg(theme.text)
            };
            lines.push(Line::from(Span::styled(format!("{prefix}{room}"), style)));
        }
    }

    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let line = Paragraph::new(format!(" {}", t!("lobby.help")))
        .style(Style::default().fg(state.theme.text_muted));
    frame.render_widget(line, area);
}
