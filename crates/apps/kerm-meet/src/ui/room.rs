//! Frameless Charm live-room layout built on `kerm-tui`'s shared app shell and toast components.

use kerm_tui::{
    BannerKind, format_hhmm, render_app_shell, render_banner_toast, render_horizontal_divider,
    render_open_composer, sanitize_multiline_text, sanitize_terminal_text, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};
use rust_i18n::t;

use crate::state::{AppState, Overlay, RoomFocus};

/// Renders the frameless Charm room view into `area` using the shared `kerm-tui` shell.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let shell = render_app_shell(frame, area, &state.theme);
    let mut regions = state.layout.get();
    regions.sidebar = shell.sidebar;
    state.layout.set(regions);

    super::room_sidebar::render(frame, shell.sidebar, state);
    render_workspace(frame, shell.main, state);
    super::room_footer::render_status_strip(frame, shell.status_strip, state);
    super::room_footer::render_help_bar(frame, shell.help_bar, state);
}

fn render_workspace(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let composer_lines = u16::try_from(state.composer.lines().len().clamp(1, 4)).unwrap_or(1);
    let composer_height = composer_lines.saturating_add(2);

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),               // room header + thin rule
            Constraint::Min(6),                  // author-grouped room chat stream
            Constraint::Length(1),               // fixed transient slot (frameless toast)
            Constraint::Length(1),               // rule above composer
            Constraint::Length(composer_height), // open Charm composer (`  ❯ `)
        ])
        .split(area);

    let mut regions = state.layout.get();
    regions.chat_area = sections[1];
    regions.composer = sections[4];
    state.layout.set(regions);

    render_room_header(frame, sections[0], state);
    render_chat_stream(frame, sections[1], state);
    render_transient_banner(frame, sections[1], sections[2], state);
    render_horizontal_divider(
        frame,
        sections[3],
        &state.theme,
        state.room_focus == RoomFocus::Chat,
    );
    render_composer(frame, sections[4], state);
}

fn render_room_header(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);
    let theme = &state.theme;

    let room_name = state
        .active_room
        .as_deref()
        .map_or_else(|| "…".to_owned(), sanitize_terminal_text);
    let jingle_info = state.jingle_offer.as_ref().map_or_else(
        || t!("room.stage_waiting").into_owned(),
        |offer| {
            let codecs = offer
                .contents
                .iter()
                .flat_map(|c| c.codecs.iter().map(|s| sanitize_terminal_text(s)))
                .collect::<Vec<_>>()
                .join(", ");
            let sid = sanitize_terminal_text(&offer.sid);
            t!("room.stage_jingle_ready", sid = sid, codecs = codecs).into_owned()
        },
    );

    let left = format!("  # {room_name}");
    let left_w = Span::raw(&left).width();
    let info_budget = usize::from(rows[0].width).saturating_sub(left_w + 4);
    let trimmed_info = truncate_to_width(&jingle_info, info_budget);

    let line = Line::from(vec![
        Span::styled(
            left,
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
        Span::raw("   "),
        Span::styled(trimmed_info, Style::default().fg(theme.text_muted)),
    ]);
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(line), rows[0]);
    render_horizontal_divider(frame, rows[1], theme, false);
}

fn render_chat_stream(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    if state.messages.is_empty() {
        let empty = Paragraph::new(vec![
            Line::raw(""),
            Line::from(Span::styled(
                format!("  {}", t!("room.chat_empty")),
                Style::default().fg(theme.text_muted),
            )),
        ]);
        frame.render_widget(empty, area);
        return;
    }

    let mut lines = Vec::new();
    for msg in &state.messages {
        let nick = sanitize_terminal_text(&msg.sender_nick);
        let ts = format_hhmm(msg.timestamp_ms);
        let body = sanitize_multiline_text(&msg.body);
        lines.push(Line::from(vec![
            Span::styled("  ▎ ", Style::default().fg(theme.divider)),
            Span::styled(
                nick.clone(),
                Style::default()
                    .fg(theme.nick_color(&nick))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("  {ts}"), Style::default().fg(theme.text_muted)),
        ]));
        for body_line in body.lines() {
            lines.push(Line::from(vec![
                Span::styled("  ▎ ", Style::default().fg(theme.divider)),
                Span::styled(body_line.to_owned(), Style::default().fg(theme.text)),
            ]));
        }
        lines.push(Line::default());
    }

    let total = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    let max_scroll = total.saturating_sub(area.height);
    let scroll_y = max_scroll.saturating_sub(state.chat_scroll_offset.min(max_scroll));

    let para = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((scroll_y, 0));
    frame.render_widget(para, area);
}

fn render_transient_banner(
    frame: &mut Frame<'_>,
    stream_area: Rect,
    slot_area: Rect,
    state: &AppState,
) {
    let Some(banner) = &state.banner else {
        return;
    };
    if state.overlay != Overlay::None {
        return;
    }
    let dismiss = format!("[{}]", t!("error.dismiss"));
    let bottom = slot_area.y.saturating_add(slot_area.height);
    render_banner_toast(
        frame,
        (stream_area, slot_area, bottom),
        BannerKind::Error,
        (banner, &dismiss),
        &state.theme,
    );
}

fn render_composer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let focused = state.room_focus == RoomFocus::Chat && state.overlay == Overlay::None;
    let _ = render_open_composer(frame, area, focused, &state.composer, &state.theme);
}
