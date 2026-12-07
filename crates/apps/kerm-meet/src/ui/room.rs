//! Live room screen: Charm 2-column layout (Participants sidebar + Stage + Room Chat + Footer).

use kerm_meet_rt::ConnectionState;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::state::{AppState, RoomFocus};

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let [body, rule, status_bar, help_bar] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);

    let sidebar_w = (area.width / 3).clamp(24, 32);
    let [sidebar, divider, main] = Layout::horizontal([
        Constraint::Length(sidebar_w),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(body);

    draw_sidebar(frame, sidebar, state);
    draw_vertical_divider(frame, divider, state);
    draw_main(frame, main, state);
    draw_horizontal_rule(frame, rule, state.theme.divider, '─');
    draw_status_strip(frame, status_bar, state);
    draw_help_bar(frame, help_bar, state);
}

fn draw_sidebar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let room_name = state.active_room.as_deref().unwrap_or("-");
    let mut lines = vec![
        Line::from(vec![
            Span::raw(" "),
            Span::styled(format!(" {} ", t!("app.brand")), theme.pill_style()),
            Span::raw(" "),
            Span::styled(
                room_name,
                Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::default(),
        Line::from(Span::styled(
            format!(
                " {} ({})",
                t!("room.participants"),
                state.participants.len()
            ),
            theme.title_style(state.room_focus == RoomFocus::Controls),
        )),
    ];

    for p in &state.participants {
        lines.push(format_participant_line(p, theme));
    }

    frame.render_widget(Paragraph::new(lines), area);
}

fn format_participant_line<'a>(p: &kerm_meet_rt::Participant, theme: &kerm_tui::Theme) -> Line<'a> {
    let mic = if p.media.audio_muted { "🔇" } else { "🎤" };
    let cam = if p.media.video_muted { "·" } else { "📷" };
    let hand = if p.media.raised_hand { " ✋" } else { "" };
    let you = if p.is_self {
        format!(" {}", t!("room.you_tag"))
    } else {
        String::new()
    };
    let role = if p.role.as_deref() == Some("moderator") {
        format!(" [{}]", t!("room.mod_tag"))
    } else {
        String::new()
    };
    Line::from(vec![
        Span::raw(format!(" {mic}{cam} ")),
        Span::styled(
            p.nick.clone(),
            Style::default().fg(theme.nick_color(&p.nick)),
        ),
        Span::styled(you, Style::default().fg(theme.text_muted)),
        Span::styled(role, Style::default().fg(theme.accent_secondary)),
        Span::raw(hand),
    ])
}

fn draw_main(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let [stage_area, mid_rule, chat_area, composer_rule, composer] = Layout::vertical([
        Constraint::Length(6),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);

    draw_stage(frame, stage_area, state);
    draw_horizontal_rule(frame, mid_rule, state.theme.divider, '─');
    draw_chat(frame, chat_area, state);

    let chat_focused = state.room_focus == RoomFocus::Chat;
    let (rule_color, rule_ch) = if chat_focused {
        (state.theme.border_active, '━')
    } else {
        (state.theme.divider, '─')
    };
    draw_horizontal_rule(frame, composer_rule, rule_color, rule_ch);
    draw_composer(frame, composer, state, chat_focused);
}

fn draw_stage(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let stage_status = state.jingle_offer.as_ref().map_or_else(
        || t!("room.stage_waiting").into_owned(),
        |offer| {
            let codecs = offer
                .contents
                .iter()
                .flat_map(|c| c.codecs.iter().cloned())
                .collect::<Vec<_>>()
                .join(", ");
            t!("room.stage_jingle_ready", sid = offer.sid, codecs = codecs).into_owned()
        },
    );

    let mut lines = vec![
        Line::from(Span::styled(
            format!(" {}", t!("room.stage_title")),
            theme.title_style(state.room_focus == RoomFocus::Controls),
        )),
        Line::default(),
        Line::from(Span::styled(
            format!(" {stage_status}"),
            Style::default().fg(theme.accent_secondary),
        )),
    ];
    if let Some(banner) = &state.banner {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            format!(" {banner}"),
            Style::default().fg(theme.error),
        )));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_chat(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let mut lines = vec![Line::from(Span::styled(
        format!(" {}", t!("room.chat_title")),
        theme.title_style(state.room_focus == RoomFocus::Chat),
    ))];

    if state.messages.is_empty() {
        lines.push(Line::from(Span::styled(
            format!(" {}", t!("room.chat_empty")),
            Style::default().fg(theme.text_muted),
        )));
    } else {
        let visible = usize::from(area.height.saturating_sub(1));
        let start = state.messages.len().saturating_sub(visible);
        for msg in &state.messages[start..] {
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" ▎ {} ", msg.sender_nick),
                    Style::default()
                        .fg(theme.nick_color(&msg.sender_nick))
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(msg.body.clone(), Style::default().fg(theme.text)),
            ]));
        }
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_composer(frame: &mut Frame<'_>, area: Rect, state: &AppState, focused: bool) {
    let theme = &state.theme;
    let line = if state.chat_input.is_empty() && !focused {
        Span::styled(
            format!(" {}", t!("room.chat_placeholder")),
            Style::default().fg(theme.text_muted),
        )
    } else if focused {
        Span::styled(
            format!(" {}▎", state.chat_input),
            Style::default().fg(theme.text),
        )
    } else {
        Span::styled(
            format!(" {}", state.chat_input),
            Style::default().fg(theme.text),
        )
    };
    frame.render_widget(Paragraph::new(Line::from(line)), area);
}

fn draw_vertical_divider(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let focused = state.room_focus == RoomFocus::Controls;
    let (glyph, color) = if focused {
        ("┃", state.theme.border_active)
    } else {
        ("│", state.theme.divider)
    };
    let lines: Vec<Line<'_>> = (0..area.height)
        .map(|_| Line::from(Span::styled(glyph, Style::default().fg(color))))
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_horizontal_rule(frame: &mut Frame<'_>, area: Rect, color: ratatui::style::Color, ch: char) {
    let rule: String = std::iter::repeat_n(ch, usize::from(area.width)).collect();
    frame.render_widget(Paragraph::new(rule).style(Style::default().fg(color)), area);
}

fn draw_status_strip(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let (conn_glyph, conn_label, conn_color) = connection_badge(state);
    let mic = if state.local_media.audio_muted {
        t!("status.mic_muted")
    } else {
        t!("status.mic_live")
    };
    let cam = if state.local_media.video_muted {
        t!("status.cam_off")
    } else {
        t!("status.cam_on")
    };
    let sep = Span::styled("  •  ", Style::default().fg(theme.divider));
    let mut spans = vec![
        Span::styled(
            format!(" {conn_glyph} {conn_label}"),
            Style::default().fg(conn_color),
        ),
        sep.clone(),
        Span::styled(mic.into_owned(), Style::default().fg(theme.text)),
        sep.clone(),
        Span::styled(cam.into_owned(), Style::default().fg(theme.text)),
    ];
    if state.local_media.raised_hand {
        spans.push(sep);
        spans.push(Span::styled(
            format!("✋ {}", t!("status.hand_up")),
            Style::default().fg(theme.accent),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn connection_badge(state: &AppState) -> (&'static str, String, ratatui::style::Color) {
    match state.connection {
        ConnectionState::Connected => (
            "●",
            t!("status.connected").into_owned(),
            state.theme.status_online,
        ),
        ConnectionState::Connecting => (
            SPINNER[state.spinner_frame % SPINNER.len()],
            t!("status.connecting").into_owned(),
            state.theme.status_away,
        ),
        ConnectionState::Disconnected => (
            "○",
            t!("status.disconnected").into_owned(),
            state.theme.status_offline,
        ),
    }
}

fn draw_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let text = match state.room_focus {
        RoomFocus::Controls => t!("room.help_controls"),
        RoomFocus::Chat => t!("room.help_chat"),
    };
    frame.render_widget(
        Paragraph::new(format!(" {text}")).style(Style::default().fg(state.theme.text_muted)),
        area,
    );
}
