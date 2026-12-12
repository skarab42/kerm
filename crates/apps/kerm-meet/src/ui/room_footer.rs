//! Room footer chrome matching `kerm-chat/src/ui/footer.rs` priority-aware status strip & help bar.

use kerm_meet_media::AudioDeviceStatus;
use kerm_meet_rt::ConnectionState;
use kerm_tui::{
    build_responsive_help_bar, sanitize_terminal_text, spinner_glyph, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::state::{AppState, RoomFocus};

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

const HELP_DROP_PRIORITY: &[&str] = &["a", "w", "h", "Shift+↵", "Tab", "l"];

pub(super) fn render_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let pairs: &[(&str, &str)] = match state.room_focus {
        RoomFocus::Controls => &[
            ("m", "room.help_mic"),
            ("v", "room.help_cam"),
            ("h", "room.help_hand"),
            ("w", "room.help_video"),
            ("a", "room.help_audio"),
            ("Tab", "room.help_chat"),
            ("l", "room.help_leave"),
            ("?", "room.help_help"),
            ("Ctrl+C", "room.help_quit"),
        ],
        RoomFocus::Chat => &[
            ("↵", "room.help_send"),
            ("Shift+↵", "room.help_newline"),
            ("Tab", "room.help_controls"),
            ("/?", "room.help_help"),
            ("Ctrl+C", "room.help_quit"),
        ],
    };
    let resolved: Vec<(&str, String)> = pairs
        .iter()
        .map(|&(k, i18n_key)| (k, t!(i18n_key).into_owned()))
        .collect();
    let bindings: Vec<(&str, &str)> = resolved.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let line = build_responsive_help_bar(&bindings, area.width, HELP_DROP_PRIORITY, &state.theme);
    frame.render_widget(Paragraph::new(line), area);
}
