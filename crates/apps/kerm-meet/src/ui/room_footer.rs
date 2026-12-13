//! Room footer chrome matching `kerm-chat/src/ui/footer.rs` priority-aware status strip & help bar.

#[cfg(test)]
mod tests;

use kerm_meet_media::AudioDeviceStatus;
use kerm_meet_rt::ConnectionState;
use kerm_tui::{
    CommonComposerAction, CommonGlobalAction, build_responsive_help_bar, sanitize_terminal_text,
    spinner_glyph, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::{
    keymap::{MeetControlsAction, MeetKeymap},
    state::{AppState, RoomFocus},
};

/// Minimum display columns reserved for `# <room>` before dropping lower-priority suffix badges.
const MIN_ROOM_WIDTH: usize = 10;

/// Priority rank at or below which critical items (pending chord, connection alert)
/// may use space beyond the room reservation on very narrow viewports.
const CRITICAL_PRIORITY: u8 = 1;

struct SuffixSegment {
    priority: u8,
    spans: Vec<Span<'static>>,
}

/// Renders the bottom status strip with priority-based suffix pruning so connection state
/// and pending key chords remain visible on 80-column and narrower terminals.
pub(super) fn render_status_strip(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let line = build_status_strip_line(state, usize::from(area.width));
    frame.render_widget(Paragraph::new(line), area);
}

fn build_status_strip_line(state: &AppState, max_width: usize) -> Line<'static> {
    let theme = &state.theme;
    let (dot, dot_color) = connection_dot(state);
    let prefix = Span::styled(format!("  {dot} "), Style::default().fg(dot_color));
    let prefix_w = prefix.width();

    let room = state
        .active_room
        .as_deref()
        .map_or_else(|| "—".to_owned(), sanitize_terminal_text);
    let room_full = format!("# {room}");
    let min_room_w = Span::raw(&room_full).width().min(MIN_ROOM_WIDTH);

    let segments = collect_suffix_segments(state, dot_color);
    let suffix = select_suffix_spans(
        segments,
        max_width.saturating_sub(prefix_w + min_room_w),
        max_width.saturating_sub(prefix_w),
    );
    let room_budget = max_width
        .saturating_sub(prefix_w)
        .saturating_sub(spans_width(&suffix));
    let target = truncate_to_width(&room_full, room_budget);

    let mut spans = vec![
        prefix,
        Span::styled(target, Style::default().fg(theme.text)),
    ];
    spans.extend(suffix);
    Line::from(spans)
}

fn suffix_badge(sep: &Span<'static>, text: String, style: Style, priority: u8) -> SuffixSegment {
    SuffixSegment {
        priority,
        spans: vec![sep.clone(), Span::styled(text, style)],
    }
}

fn collect_suffix_segments(state: &AppState, dot_color: Color) -> Vec<SuffixSegment> {
    let theme = &state.theme;
    let sep = Span::styled("  •  ", Style::default().fg(theme.text_muted));
    let media = state.effective_local_media();
    let (mic_text, mic_color) = format_mic_status(state, media.audio_muted);
    let (cam_text, cam_color) = format_camera_status(state, media.video_muted);

    // Display order (left-to-right); priority rank (lower = kept longer):
    // 0: pending chord > 1: connection alert > 2: mic > 3: raised hand > 4: camera > 5: video paused.
    let mut segments = vec![
        suffix_badge(&sep, mic_text, Style::default().fg(mic_color), 2),
        suffix_badge(&sep, cam_text, Style::default().fg(cam_color), 4),
    ];
    if media.raised_hand {
        segments.push(suffix_badge(
            &sep,
            t!("status.hand_up").into_owned(),
            Style::default().fg(theme.accent),
            3,
        ));
    }
    if !state.video_enabled {
        segments.push(suffix_badge(
            &sep,
            t!("room.video_paused").into_owned(),
            Style::default().fg(theme.text_muted),
            5,
        ));
    }
    if let Some(ver) = state.available_update_version.as_deref() {
        segments.push(suffix_badge(
            &sep,
            kerm_tui::format_update_badge(ver),
            Style::default().fg(theme.accent),
            6,
        ));
    }
    if let Some(label) = connection_label(state.connection) {
        segments.push(suffix_badge(&sep, label, Style::default().fg(dot_color), 1));
    }
    if let Some(seq) = state.keymap.pending_prefix() {
        segments.push(suffix_badge(
            &sep,
            t!("status.pending_keys", seq = seq.as_str()).into_owned(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
            0,
        ));
    }
    segments
}

fn select_suffix_spans(
    segments: Vec<SuffixSegment>,
    soft_budget: usize,
    hard_budget: usize,
) -> Vec<Span<'static>> {
    let mut order: Vec<usize> = (0..segments.len()).collect();
    order.sort_by_key(|&idx| segments[idx].priority);

    let mut included = vec![false; segments.len()];
    let mut used = 0;
    for idx in order {
        let width = spans_width(&segments[idx].spans);
        let limit = if segments[idx].priority <= CRITICAL_PRIORITY {
            hard_budget
        } else {
            soft_budget
        };
        if used + width <= limit {
            included[idx] = true;
            used += width;
        }
    }

    let mut out = Vec::new();
    for (idx, seg) in segments.into_iter().enumerate() {
        if included[idx] {
            out.extend(seg.spans);
        }
    }
    out
}

fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(Span::width).sum()
}

fn format_camera_status(state: &AppState, muted: bool) -> (String, Color) {
    if muted {
        (t!("status.cam_off").into_owned(), state.theme.text_muted)
    } else {
        (t!("status.cam_on").into_owned(), state.theme.status_online)
    }
}

fn format_mic_status(state: &AppState, muted: bool) -> (String, Color) {
    if state.connection == ConnectionState::Connected {
        match state.audio_status {
            Some(AudioDeviceStatus::Unavailable { .. }) => {
                return (
                    t!("status.audio_unavailable").into_owned(),
                    state.theme.error,
                );
            }
            Some(AudioDeviceStatus::ListenOnly { .. }) => {
                return (
                    t!("status.listen_only").into_owned(),
                    state.theme.status_away,
                );
            }
            Some(AudioDeviceStatus::Ready { .. }) | None => {}
        }
    }
    if muted {
        return (t!("status.mic_muted").into_owned(), state.theme.text_muted);
    }
    let vu = super::room_sidebar::vu_meter_glyphs(state.audio_levels.local_level);
    let label = if vu.is_empty() {
        t!("status.mic_live").into_owned()
    } else {
        format!("{} {vu}", t!("status.mic_live"))
    };
    (label, state.theme.status_online)
}

const fn connection_dot(state: &AppState) -> (&'static str, Color) {
    match state.connection {
        ConnectionState::Connected => ("●", state.theme.status_online),
        ConnectionState::Connecting => {
            (spinner_glyph(state.spinner_frame), state.theme.status_away)
        }
        ConnectionState::Disconnected => ("○", state.theme.error),
    }
}

fn connection_label(conn: ConnectionState) -> Option<String> {
    match conn {
        ConnectionState::Connected => None,
        ConnectionState::Connecting => Some(t!("status.connecting").into_owned()),
        ConnectionState::Disconnected => Some(t!("status.disconnected").into_owned()),
    }
}

pub(super) fn render_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let km = &state.keymap;
    let resolved = match state.room_focus {
        RoomFocus::Controls => controls_help_entries(km),
        RoomFocus::Chat => chat_help_entries(km),
    };
    let drop_keys = drop_priority_keys(km);
    let drop_refs: Vec<&str> = drop_keys.iter().map(String::as_str).collect();
    let bindings: Vec<(&str, &str)> = resolved
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let line = build_responsive_help_bar(&bindings, area.width, &drop_refs, &state.theme);
    frame.render_widget(Paragraph::new(line), area);
}

fn push_key(items: &mut Vec<(String, String)>, key: Option<String>, i18n_key: &str) {
    if let Some(key) = key {
        items.push((key, t!(i18n_key).into_owned()));
    }
}

fn controls_help_entries(km: &MeetKeymap) -> Vec<(String, String)> {
    let mut items = Vec::new();
    push_key(
        &mut items,
        km.controls.primary_key(MeetControlsAction::ToggleMic),
        "room.help_mic",
    );
    push_key(
        &mut items,
        km.controls.primary_key(MeetControlsAction::ToggleCamera),
        "room.help_cam",
    );
    push_key(
        &mut items,
        km.controls.primary_key(MeetControlsAction::ToggleHand),
        "room.help_hand",
    );
    push_key(
        &mut items,
        km.controls
            .primary_key(MeetControlsAction::ToggleVideoStage),
        "room.help_video",
    );
    push_key(
        &mut items,
        km.controls.primary_key(MeetControlsAction::OpenAudioPicker),
        "room.help_audio",
    );
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::FocusNext),
        "room.help_chat",
    );
    push_key(
        &mut items,
        km.controls.primary_key(MeetControlsAction::LeaveRoom),
        "room.help_leave",
    );
    push_key(
        &mut items,
        km.controls.primary_key(MeetControlsAction::OpenHelp),
        "room.help_help",
    );
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::Quit),
        "room.help_quit",
    );
    items
}

fn chat_help_entries(km: &MeetKeymap) -> Vec<(String, String)> {
    let mut items = Vec::new();
    push_key(
        &mut items,
        km.composer.primary_key(CommonComposerAction::Send),
        "room.help_send",
    );
    push_key(
        &mut items,
        km.composer.primary_key(CommonComposerAction::Newline),
        "room.help_newline",
    );
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::FocusNext),
        "room.help_controls",
    );
    items.push(("/?".to_owned(), t!("room.help_help").into_owned()));
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::Quit),
        "room.help_quit",
    );
    items
}

fn drop_priority_keys(km: &MeetKeymap) -> Vec<String> {
    [
        km.controls.primary_key(MeetControlsAction::OpenAudioPicker),
        km.controls
            .primary_key(MeetControlsAction::ToggleVideoStage),
        km.controls.primary_key(MeetControlsAction::ToggleHand),
        km.composer.primary_key(CommonComposerAction::Newline),
        km.common.global.primary_key(CommonGlobalAction::FocusNext),
        km.controls.primary_key(MeetControlsAction::LeaveRoom),
    ]
    .into_iter()
    .flatten()
    .collect()
}
