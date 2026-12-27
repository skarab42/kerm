//! Room footer chrome matching `kerm-chat/src/ui/footer.rs` priority-aware status strip & help bar.

mod help_bar;
#[cfg(test)]
mod tests;

use kerm_meet_media::AudioDeviceStatus;
use kerm_meet_rt::ConnectionState;
use kerm_tui::truncate_to_width;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

pub(super) use self::help_bar::render_help_bar;
use crate::state::AppState;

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
    if max_width <= 32 {
        return build_compact_status_strip_line(state, max_width);
    }

    let theme = &state.theme;
    let (dot, dot_color) = connection_dot(state);
    let prefix = Span::styled(format!("  {dot} "), Style::default().fg(dot_color));
    let prefix_w = prefix.width();

    let room_full = state.room_header_label("—");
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

fn build_compact_status_strip_line(state: &AppState, max_width: usize) -> Line<'static> {
    let theme = &state.theme;
    let (dot, dot_color) = connection_dot(state);
    let prefix = Span::styled(format!("  {dot} "), Style::default().fg(dot_color));
    let budget = max_width.saturating_sub(prefix.width());

    if let Some((text, style)) = compact_status_alert(state, dot_color) {
        return Line::from(vec![
            prefix,
            Span::styled(truncate_to_width(&text, budget), style),
        ]);
    }

    let media = state.effective_local_media();
    let (mic_text, mic_color) = format_mic_status(state, media.audio_muted);
    let sep = " · ";
    if let Some(ver) = state.available_update_version.as_deref() {
        let badge = kerm_tui::format_update_badge(ver);
        let badge_w = Span::raw(sep).width() + Span::raw(&badge).width();
        if budget > badge_w + 2 {
            let trimmed = truncate_to_width(&mic_text, budget.saturating_sub(badge_w));
            return Line::from(vec![
                prefix,
                Span::styled(trimmed, Style::default().fg(mic_color)),
                Span::styled(sep, Style::default().fg(theme.text_muted)),
                Span::styled(badge, Style::default().fg(theme.accent)),
            ]);
        }
    }
    let (cam_text, cam_color) = format_camera_status(state, media.video_muted);
    let combined_w =
        Span::raw(&mic_text).width() + Span::raw(sep).width() + Span::raw(&cam_text).width();
    if combined_w <= budget {
        return Line::from(vec![
            prefix,
            Span::styled(mic_text, Style::default().fg(mic_color)),
            Span::styled(sep, Style::default().fg(theme.text_muted)),
            Span::styled(cam_text, Style::default().fg(cam_color)),
        ]);
    }
    Line::from(vec![
        prefix,
        Span::styled(
            truncate_to_width(&mic_text, budget),
            Style::default().fg(mic_color),
        ),
    ])
}

fn compact_status_alert(state: &AppState, dot_color: Color) -> Option<(String, Style)> {
    if let Some(seq) = state.keymap.pending_prefix() {
        return Some((
            t!("status.pending_keys", seq = seq.as_str()).into_owned(),
            Style::default()
                .fg(state.theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
    }
    connection_label(state.connection).map(|conn| (conn, Style::default().fg(dot_color)))
}

fn suffix_badge(sep: &Span<'static>, text: String, style: Style, priority: u8) -> SuffixSegment {
    SuffixSegment {
        priority,
        spans: vec![sep.clone(), Span::styled(text, style)],
    }
}

fn push_optional_status_badges(
    segments: &mut Vec<SuffixSegment>,
    state: &AppState,
    sep: &Span<'static>,
) {
    let theme = &state.theme;
    if !state.video_enabled {
        segments.push(suffix_badge(
            sep,
            t!("room.video_paused").into_owned(),
            Style::default().fg(theme.text_muted),
            5,
        ));
    }
    if state.launch.from_chat {
        segments.push(suffix_badge(
            sep,
            t!("status.from_chat").into_owned(),
            Style::default().fg(theme.accent_secondary),
            5,
        ));
    }
    if let Some(ver) = state.available_update_version.as_deref() {
        segments.push(suffix_badge(
            sep,
            kerm_tui::format_update_badge(ver),
            Style::default().fg(theme.accent),
            6,
        ));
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
    push_optional_status_badges(&mut segments, state, &sep);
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
        ConnectionState::Connecting => (state.spinner_glyph(), state.theme.status_away),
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
