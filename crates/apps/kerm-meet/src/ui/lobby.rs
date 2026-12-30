//! Centered lobby screen (mirrors `kerm-chat/src/ui/onboarding.rs` geometry & layout).

use kerm_tui::{
    BrandIcon, CommonGlobalAction, InputBoxProps, build_help_bar_line, centered_rect,
    modal_confirm_key, modal_filterable_confirm_key, render_brand_card_header,
    render_input_box as render_shared_input_box, sanitize_terminal_text, split_brand_card,
    truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use crate::{
    keymap::{MeetGlobalAction, MeetLobbyAction},
    state::{AppState, LobbyField},
};

/// Renders the centered lobby screen into `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    kerm_tui::fill_surface(frame, area, state.theme.surface_base);
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(14), Constraint::Length(1)])
        .split(area);

    let recent_rows = u16::try_from(state.recent_rooms.len().clamp(1, 4)).unwrap_or(1) + 1;
    let error_rows = u16::from(state.banner.is_some()) * 3;
    let stage_height = 12 + recent_rows + error_rows;
    let stage_area = centered_rect(vertical[0], 82, stage_height);
    render_card(frame, stage_area, state);
    render_lobby_help_bar(frame, vertical[1], state);
}

fn render_lobby_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let km = &state.keymap;
    let join_key = if state.lobby_field == LobbyField::Recent {
        modal_confirm_key(&km.common)
    } else {
        modal_filterable_confirm_key(&km.common)
    };
    let entries: Vec<(String, String)> = [
        (join_key, "lobby.help_join"),
        (
            km.common.global.primary_key(CommonGlobalAction::FocusNext),
            "lobby.help_next",
        ),
        (
            km.lobby.primary_key(MeetLobbyAction::RandomRoom),
            "lobby.help_random",
        ),
        (
            km.global.primary_key(MeetGlobalAction::OpenThemePicker),
            "lobby.help_theme",
        ),
        (
            km.common.global.primary_key(CommonGlobalAction::Quit),
            "lobby.help_quit",
        ),
    ]
    .into_iter()
    .filter_map(|(key, i18n)| key.map(|k| (k, t!(i18n).into_owned())))
    .collect();
    let pairs: Vec<(&str, &str)> = entries
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let help = build_help_bar_line(&pairs, &state.theme);
    frame.render_widget(Paragraph::new(help), area);
}

fn render_card(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let form_area = split_brand_card(frame, area, BrandIcon::Meet, theme);
    let has_error = state.banner.is_some();

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),                    // brand pill + title + subtle rule
            Constraint::Length(1),                    // breathing space
            Constraint::Length(1),                    // subtitle
            Constraint::Length(1),                    // breathing space
            Constraint::Length(3),                    // room input
            Constraint::Length(3),                    // display name input
            Constraint::Length(1),                    // breathing space
            Constraint::Min(2),                       // recent rooms
            Constraint::Length(u16::from(has_error)), // breathing space before error
            Constraint::Length(if has_error { 2 } else { 0 }), // wrapped inline error feedback slot
        ])
        .split(form_area);

    let brand = t!("app.brand");
    let title = t!("lobby.title");
    render_brand_card_header(frame, chunks[0], &brand, &title, theme);
    render_subtitle(frame, chunks[2], state);
    render_input_box(frame, chunks[4], LobbyField::Room, state);
    render_input_box(frame, chunks[5], LobbyField::Nick, state);
    render_recent_rooms(frame, chunks[7], state);
    if let Some(banner) = &state.banner {
        let safe = sanitize_terminal_text(banner);
        let (glyph, color) = match state.banner_kind {
            kerm_tui::BannerKind::Info => ("• ", theme.accent_secondary),
            kerm_tui::BannerKind::Error => ("! ", theme.error),
        };
        let line = Line::from(vec![
            Span::styled(
                glyph,
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(safe, Style::default().fg(color)),
        ]);
        frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), chunks[9]);
    }
}

fn render_subtitle(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let line = Line::from(Span::styled(
        t!("lobby.subtitle").into_owned(),
        Style::default().fg(state.theme.text_muted),
    ));
    frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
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
    let (scroll_offset, _) =
        kerm_tui::list_window(state.recent_selected, state.recent_rooms.len(), max_rows);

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
        let empty = state
            .keymap
            .lobby
            .primary_key(MeetLobbyAction::RandomRoom)
            .map_or_else(
                || t!("lobby.recent_empty_no_key").into_owned(),
                |key| t!("lobby.recent_empty", key = key.as_str()).into_owned(),
            );
        lines.push(Line::from(Span::styled(
            empty,
            Style::default().fg(theme.text_muted),
        )));
    } else {
        append_recent_room_rows(
            &mut lines,
            state,
            focused,
            (scroll_offset, max_rows),
            area.width,
        );
    }

    frame.render_widget(Paragraph::new(lines), area);
}

fn append_recent_room_rows(
    lines: &mut Vec<Line<'static>>,
    state: &AppState,
    focused: bool,
    (scroll_offset, max_rows): (usize, usize),
    width: u16,
) {
    let theme = &state.theme;
    let budget = usize::from(width).saturating_sub(3);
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
