//! Room footer chrome matching `kerm-chat/src/ui/footer.rs` priority-aware status strip & help bar.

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

/// Renders the bottom status strip (leading connection dot only when connected, matching `kerm-chat`).
pub(super) fn render_status_strip(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let (dot, dot_color) = connection_dot(state);
    let prefix = Span::styled(format!("  {dot} "), Style::default().fg(dot_color));

    let suffix = build_suffix_spans(state, dot_color);
    let suffix_w: usize = suffix.iter().map(Span::width).sum();
    let room_budget = usize::from(area.width)
        .saturating_sub(prefix.width())
        .saturating_sub(suffix_w);

    let room = state
        .active_room
        .as_deref()
        .map_or_else(|| "—".to_owned(), sanitize_terminal_text);
    let target = truncate_to_width(&format!("# {room}"), room_budget);

    let mut spans = vec![
        prefix,
        Span::styled(target, Style::default().fg(theme.text)),
    ];
    spans.extend(suffix);
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn build_suffix_spans(state: &AppState, dot_color: Color) -> Vec<Span<'static>> {
    let theme = &state.theme;
    let sep = Span::styled("  •  ", Style::default().fg(theme.text_muted));
    let media = state.effective_local_media();
    let (mic_text, mic_color) = format_mic_status(state, media.audio_muted);
    let (cam_text, cam_color) = format_camera_status(state, media.video_muted);

    let mut out = vec![
        sep.clone(),
        Span::styled(mic_text, Style::default().fg(mic_color)),
        sep.clone(),
        Span::styled(cam_text, Style::default().fg(cam_color)),
    ];
    if media.raised_hand {
        out.push(sep.clone());
        out.push(Span::styled(
            t!("status.hand_up").into_owned(),
            Style::default().fg(theme.accent),
        ));
    }
    if !state.video_enabled {
        out.push(sep);
        out.push(Span::styled(
            t!("room.video_paused").into_owned(),
            Style::default().fg(theme.text_muted),
        ));
    }
    if let Some(label) = connection_label(state.connection) {
        out.push(Span::styled(
            format!("  •  {label}"),
            Style::default().fg(dot_color),
        ));
    }
    if let Some(seq) = state.keymap.pending_prefix() {
        out.push(Span::styled(
            format!("  •  {}", t!("status.pending_keys", seq = seq.as_str())),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    }
    out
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
