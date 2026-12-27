//! Live-room layout built on `kerm-tui`'s shared shell, composer, completion, and toast widgets.

use kerm_meet_media::{AudioDeviceStatus, VoiceState};
use kerm_tui::{
    CommonGlobalAction, CompletionVisibility, SlashCompletion, Theme, clear_surface_rect,
    composer_height, render_app_shell, render_banner_toast, render_completion_slot,
    render_composer_rule, render_ghost_text, render_header_rule, render_horizontal_divider,
    render_open_composer, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::state::{AppState, Overlay, TranscriptViewRequest};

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
    render_composer_rule(
        frame,
        areas.comp_div,
        &state.theme,
        state.is_composer_focused(),
        None,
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

/// Minimum display columns for the secondary Jingle status label when a `--from-chat`
/// return hint is also shown on the right of the room header.
const MIN_HEADER_INFO_WIDTH: usize = 8;

struct HeaderTrailing<'a> {
    jingle_info: &'a str,
    scroll_badge: &'a str,
    return_hint: Option<&'a str>,
    remaining: usize,
}

fn render_room_header(frame: &mut Frame<'_>, area: Rect, state: &AppState, effective_scroll: u16) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);
    let theme = &state.theme;

    let left = format!("  {}", state.room_header_label("…"));
    let jingle_info = format_jingle_info(state);
    let scroll_badge = format_scroll_badge(effective_scroll, state.unread_below);
    let total_w = usize::from(rows[0].width);
    let left_w = Span::raw(&left).width();
    let scroll_w = Span::raw(&scroll_badge).width();

    let mut spans = vec![Span::styled(
        left,
        Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
    )];
    let return_hint = select_return_hint(state, total_w.saturating_sub(left_w + scroll_w + 1));
    push_header_middle_and_right(
        &mut spans,
        &HeaderTrailing {
            jingle_info: &jingle_info,
            scroll_badge: &scroll_badge,
            return_hint: return_hint.as_deref(),
            remaining: total_w.saturating_sub(left_w),
        },
        theme,
    );

    clear_surface_rect(frame, area, theme.surface_base);
    frame.render_widget(Paragraph::new(Line::from(spans)), rows[0]);
    render_header_rule(frame, rows[1], theme, false);
}

fn select_return_hint(state: &AppState, avail: usize) -> Option<String> {
    if !state.launch.from_chat {
        return None;
    }
    let key = state
        .keymap
        .common
        .global
        .primary_key(CommonGlobalAction::Quit)
        .unwrap_or_else(|| "Ctrl+C".to_owned());
    let full = t!("room.return_hint", key = key.as_str()).into_owned();
    if avail >= Span::raw(&full).width() + 2 {
        return Some(full);
    }
    let short = t!("room.return_hint_short", key = key.as_str()).into_owned();
    (avail >= Span::raw(&short).width() + 2).then_some(short)
}

fn push_header_middle_and_right(
    spans: &mut Vec<Span<'static>>,
    trailing: &HeaderTrailing<'_>,
    theme: &Theme,
) {
    let scroll_w = Span::raw(trailing.scroll_badge).width();
    let Some(hint) = trailing.return_hint else {
        let trimmed = truncate_to_width(
            trailing.jingle_info,
            trailing.remaining.saturating_sub(scroll_w + 5),
        );
        spans.push(Span::raw("   "));
        spans.push(Span::styled(trimmed, Style::default().fg(theme.text_muted)));
        push_accent_badge(spans, trailing.scroll_badge, theme);
        return;
    };

    let hint_w = Span::raw(hint).width();
    let info_budget = trailing
        .remaining
        .saturating_sub(3 + scroll_w + 2 + hint_w + 1);
    let mut used = 0;
    if info_budget >= MIN_HEADER_INFO_WIDTH {
        let trimmed = truncate_to_width(trailing.jingle_info, info_budget);
        used += 3 + Span::raw(&trimmed).width();
        spans.push(Span::raw("   "));
        spans.push(Span::styled(trimmed, Style::default().fg(theme.text_muted)));
    }
    if !trailing.scroll_badge.is_empty() {
        used += scroll_w;
        push_accent_badge(spans, trailing.scroll_badge, theme);
    }
    let pad = trailing.remaining.saturating_sub(used + hint_w + 1).max(2);
    spans.push(Span::raw(" ".repeat(pad)));
    push_accent_badge(spans, hint, theme);
}

fn push_accent_badge(spans: &mut Vec<Span<'static>>, text: &str, theme: &Theme) {
    if !text.is_empty() {
        let style = Style::default()
            .fg(theme.accent_secondary)
            .add_modifier(Modifier::BOLD);
        spans.push(Span::styled(text.to_owned(), style));
    }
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
        state.transcript_cache.borrow_mut().clear_anchor();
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

    let mut cache = state.transcript_cache.borrow_mut();
    let viewport = cache.prepare_viewport(TranscriptViewRequest {
        messages: &state.messages,
        messages_revision: state.messages_revision,
        first_message_seq: state.first_message_seq,
        theme: &state.theme,
        width: area.width,
        height: area.height,
        scroll_offset: state.chat_scroll_offset,
    });

    let mut regions = state.layout.get();
    regions.chat_max_scroll = viewport.max_scroll;
    state.layout.set(regions);

    let visible = cache.visible_lines(viewport.scroll_y, usize::from(area.height));
    frame.render_widget(Paragraph::new(visible), area);
    viewport.effective_scroll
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
            state.banner_kind,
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
