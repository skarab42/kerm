//! Live-room layout built on `kerm-tui`'s shared shell, composer, completion, and toast widgets.

use kerm_meet_media::{AudioDeviceStatus, VoiceState};
use kerm_tui::{
    BannerKind, CompletionVisibility, SlashCompletion, composer_height, format_hhmm,
    render_app_shell, render_banner_toast, render_completion_slot, render_ghost_text,
    render_horizontal_divider, render_open_composer, sanitize_multiline_text,
    sanitize_terminal_text, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};
use rust_i18n::t;

use crate::state::{AppState, Overlay};

/// Maximum gap (5 minutes) for grouping consecutive messages from the same sender.
const AUTHOR_GROUP_WINDOW_MS: i64 = 5 * 60 * 1000;

/// Renders the room view into `area` using the shared `kerm-tui` shell.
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

struct WorkspaceAreas {
    header: Rect,
    video: Option<(Rect, Rect)>,
    chat: Rect,
    slot: Rect,
    comp_div: Rect,
    composer: Rect,
}

fn render_workspace(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let composer_height = composer_height(&state.composer);
    let active_video = state.active_video_source();

    let areas = split_workspace(area, composer_height, active_video.is_some());

    let mut regions = state.layout.get();
    regions.chat_area = areas.chat;
    regions.composer = areas.composer;
    state.layout.set(regions);

    if let (Some(source), Some((stage_area, div_area))) = (active_video.as_ref(), areas.video) {
        super::room_video::render(frame, stage_area, state, source);
        render_horizontal_divider(frame, div_area, &state.theme, false);
    }
    let effective_scroll = render_chat_stream(frame, areas.chat, state);
    render_room_header(frame, areas.header, state, effective_scroll);
    render_transient_overlays(frame, areas.chat, areas.slot, state);
    render_horizontal_divider(
        frame,
        areas.comp_div,
        &state.theme,
        state.is_composer_focused(),
    );
    render_composer(frame, areas.composer, state);
}

fn split_workspace(area: Rect, composer_height: u16, has_video: bool) -> WorkspaceAreas {
    // Fixed non-video, non-chat rows = 2 (header) + 1 (video rule) + 1 (slot) + 1 (comp rule) + composer,
    // plus at least 4 rows reserved for the chat stream. Collapse video when terminal is too short.
    let avail_video = area.height.saturating_sub(composer_height + 9);
    if has_video && avail_video >= 5 {
        let video_h = avail_video.min(18);
        let s = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(2),               // room header + thin rule
                Constraint::Length(video_h),         // video stage
                Constraint::Length(1),               // thin rule below video
                Constraint::Min(4),                  // author-grouped room chat stream
                Constraint::Length(1),               // fixed transient slot
                Constraint::Length(1),               // rule above composer
                Constraint::Length(composer_height), // open composer
            ])
            .split(area);
        WorkspaceAreas {
            header: s[0],
            video: Some((s[1], s[2])),
            chat: s[3],
            slot: s[4],
            comp_div: s[5],
            composer: s[6],
        }
    } else {
        let s = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(2),
                Constraint::Min(6),
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Length(composer_height),
            ])
            .split(area);
        WorkspaceAreas {
            header: s[0],
            video: None,
            chat: s[1],
            slot: s[2],
            comp_div: s[3],
            composer: s[4],
        }
    }
}

fn render_room_header(frame: &mut Frame<'_>, area: Rect, state: &AppState, effective_scroll: u16) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);
    let theme = &state.theme;

    let room_name = state
        .active_room
        .as_deref()
        .map_or_else(|| "…".to_owned(), sanitize_terminal_text);
    let jingle_info = format_jingle_info(state);
    let scroll_badge = format_scroll_badge(effective_scroll, state.unread_below);

    let left = format!("  # {room_name}");
    let reserved = Span::raw(&left).width() + Span::raw(&scroll_badge).width() + 5;
    let trimmed_info = truncate_to_width(
        &jingle_info,
        usize::from(rows[0].width).saturating_sub(reserved),
    );

    let mut spans = vec![
        Span::styled(
            left,
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
        Span::raw("   "),
        Span::styled(trimmed_info, Style::default().fg(theme.text_muted)),
    ];
    if !scroll_badge.is_empty() {
        spans.push(Span::styled(
            scroll_badge,
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        ));
    }
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(Line::from(spans)), rows[0]);
    render_horizontal_divider(frame, rows[1], theme, false);
}

fn format_jingle_info(state: &AppState) -> String {
    match (&state.voice_state, &state.audio_status) {
        (_, Some(AudioDeviceStatus::Unavailable { .. })) => {
            t!("room.stage_unavailable").into_owned()
        }
        (VoiceState::Connected { relayed: true }, Some(AudioDeviceStatus::ListenOnly { .. })) => {
            t!("room.stage_listen_only_relayed").into_owned()
        }
        (VoiceState::Connected { relayed: false }, Some(AudioDeviceStatus::ListenOnly { .. })) => {
            t!("room.stage_listen_only").into_owned()
        }
        (VoiceState::Connected { relayed: true }, _) => t!("room.stage_live_relayed").into_owned(),
        (VoiceState::Connected { relayed: false }, _) => t!("room.stage_live").into_owned(),
        (VoiceState::Connecting, _) => t!("room.stage_connecting").into_owned(),
        (VoiceState::Idle | VoiceState::Disconnected, _) => t!("room.stage_waiting").into_owned(),
    }
}

fn format_scroll_badge(effective_scroll: u16, unread_below: usize) -> String {
    if effective_scroll == 0 {
        String::new()
    } else if unread_below > 0 {
        format!("  ↓ {unread_below}")
    } else {
        "  ↓".to_owned()
    }
}

fn render_chat_stream(frame: &mut Frame<'_>, area: Rect, state: &AppState) -> u16 {
    if state.messages.is_empty() {
        let mut regions = state.layout.get();
        regions.chat_max_scroll = 0;
        state.layout.set(regions);

        let empty = Paragraph::new(vec![
            Line::raw(""),
            Line::from(Span::styled(
                format!("  {}", t!("room.chat_empty")),
                Style::default().fg(state.theme.text_muted),
            )),
        ]);
        frame.render_widget(empty, area);
        return 0;
    }

    let lines = build_grouped_chat_lines(state);
    let para = Paragraph::new(lines).wrap(Wrap { trim: false });
    let total = u16::try_from(para.line_count(area.width)).unwrap_or(u16::MAX);
    let max_scroll = total.saturating_sub(area.height);

    let mut regions = state.layout.get();
    regions.chat_max_scroll = max_scroll;
    state.layout.set(regions);

    let effective_scroll = state.chat_scroll_offset.min(max_scroll);
    let scroll_y = max_scroll.saturating_sub(effective_scroll);
    frame.render_widget(para.scroll((scroll_y, 0)), area);
    effective_scroll
}

fn build_grouped_chat_lines(state: &AppState) -> Vec<Line<'static>> {
    let theme = &state.theme;
    let mut lines = Vec::new();
    let mut prev_sender: Option<(&str, i64)> = None;

    for msg in &state.messages {
        let grouped = prev_sender.is_some_and(|(id, ts)| {
            id == msg.sender_id && msg.timestamp_ms.saturating_sub(ts) <= AUTHOR_GROUP_WINDOW_MS
        });
        if !grouped {
            if prev_sender.is_some() {
                lines.push(Line::default());
            }
            let nick = sanitize_terminal_text(&msg.sender_nick);
            let ts = format_hhmm(msg.timestamp_ms);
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
        }
        let body = sanitize_multiline_text(&msg.body);
        for body_line in body.lines() {
            lines.push(Line::from(vec![
                Span::styled("  ▎ ", Style::default().fg(theme.divider)),
                Span::styled(body_line.to_owned(), Style::default().fg(theme.text)),
            ]));
        }
        prev_sender = Some((msg.sender_id.as_str(), msg.timestamp_ms));
    }
    lines
}

fn render_transient_overlays(
    frame: &mut Frame<'_>,
    stream_area: Rect,
    slot_area: Rect,
    state: &AppState,
) {
    let completions = active_completions(state);
    let overlay_bottom = render_completion_slot(
        frame,
        slot_area,
        &state.composer,
        &completions,
        &state.theme,
    );

    if let Some(banner) = &state.banner
        && state.overlay == Overlay::None
    {
        let dismiss = format!("[{}]", t!("error.dismiss"));
        render_banner_toast(
            frame,
            (stream_area, slot_area, overlay_bottom),
            BannerKind::Error,
            (banner, &dismiss),
            &state.theme,
        );
    }
}

fn active_completions(state: &AppState) -> Vec<SlashCompletion> {
    if state.is_composer_focused() && state.completion_visibility == CompletionVisibility::Visible {
        state.slash_completions()
    } else {
        Vec::new()
    }
}

fn render_composer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let textarea_area = render_open_composer(
        frame,
        area,
        state.is_composer_focused(),
        &state.composer,
        &state.theme,
    );
    let completions = active_completions(state);
    render_ghost_text(
        frame,
        textarea_area,
        &state.composer,
        &completions,
        &state.theme,
    );
}
