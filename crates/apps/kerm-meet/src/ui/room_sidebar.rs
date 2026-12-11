//! Left sidebar for `kerm-meet`: brand pill header and live participants.

use kerm_meet_rt::Participant;
use kerm_tui::{Theme, render_brand_header, sanitize_terminal_text, truncate_to_width};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::state::{AppState, RoomFocus, VideoStageSource};

pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(4)])
        .split(area);

    let brand = t!("app.brand");
    let room = state.active_room.as_deref().unwrap_or("…");
    render_brand_header(
        frame,
        sections[0],
        (&brand, room),
        state.room_focus == RoomFocus::Controls,
        &state.theme,
    );
    render_participants(frame, sections[1], state);
}

fn render_participants(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let theme = &state.theme;
    let width = usize::from(area.width);
    let mut regions = state.layout.get();
    regions.participants_list = Rect::new(
        area.x,
        area.y.saturating_add(2),
        area.width,
        area.height.saturating_sub(2),
    );
    state.layout.set(regions);

    let mut lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled("▾ ", Style::default().fg(theme.text_muted)),
            Span::styled(
                format!("{} ({})", t!("room.participants"), state.participants.len()),
                Style::default()
                    .fg(theme.text_muted)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
    ];

    for p in &state.participants {
        let level = participant_level(state, p);
        let is_dominant = state.dominant_speaker.as_deref() == Some(p.endpoint_id.as_str());
        let is_pinned = match &state.pinned_video_source {
            Some(VideoStageSource::LocalPreview) => p.is_self,
            Some(VideoStageSource::Remote(ep)) => !p.is_self && ep == &p.endpoint_id,
            None => false,
        };
        lines.push(format_participant_row(
            p,
            level,
            (is_dominant, is_pinned),
            width,
            theme,
        ));
    }

    frame.render_widget(Paragraph::new(lines), area);
}

fn participant_level(state: &AppState, p: &Participant) -> f32 {
    if p.media.audio_muted {
        return 0.0;
    }
    if p.is_self {
        state.audio_levels.local_level
    } else {
        state
            .audio_levels
            .remote_levels
            .get(&p.endpoint_id)
            .copied()
            .unwrap_or(0.0)
    }
}

fn format_participant_row(
    p: &Participant,
    level: f32,
    flags: (bool, bool),
    max_width: usize,
    theme: &Theme,
) -> Line<'static> {
    let (is_dominant, is_pinned) = flags;
    let (dot, dot_color) = if is_dominant {
        ("★", theme.accent)
    } else if p.media.audio_muted {
        ("○", theme.status_offline)
    } else {
        ("●", theme.status_online)
    };
    let vu = vu_meter_glyphs(level);
    let badges = participant_badges(p, is_pinned);
    let clean_nick = sanitize_terminal_text(&p.nick);
    let suffix = if p.is_self {
        format!(" {}", t!("room.you_tag"))
    } else {
        String::new()
    };
    let prefix_w = 4; // "  ● "
    let vu_w = Span::raw(vu).width();
    let badge_w = Span::raw(badges.as_str()).width();
    let trail_w = vu_w + badge_w + usize::from(vu_w > 0 && badge_w > 0);
    let name_budget = max_width.saturating_sub(prefix_w + trail_w + usize::from(trail_w > 0) + 1);
    let full_name = truncate_to_width(&format!("{clean_nick}{suffix}"), name_budget);
    let name_w = Span::raw(&full_name).width();

    let mut spans = vec![
        Span::raw("  "),
        Span::styled(format!("{dot} "), Style::default().fg(dot_color)),
        Span::styled(
            full_name,
            Style::default().fg(theme.nick_color(&clean_nick)),
        ),
    ];
    if trail_w > 0 {
        let pad = max_width
            .saturating_sub(prefix_w + name_w + trail_w + 1)
            .max(1);
        spans.push(Span::raw(" ".repeat(pad)));
        if !vu.is_empty() {
            spans.push(Span::styled(vu, Style::default().fg(theme.status_online)));
        }
        if !vu.is_empty() && !badges.is_empty() {
            spans.push(Span::raw(" "));
        }
        if !badges.is_empty() {
            spans.push(Span::styled(
                badges,
                Style::default().fg(theme.accent_secondary),
            ));
        }
    }
    Line::from(spans)
}

/// Maps a normalized RMS level (`0.0..=1.0`) into a compact 4-cell Unicode VU meter.
pub(crate) fn vu_meter_glyphs(level: f32) -> &'static str {
    if level >= 0.72 {
        "▁▃▅▇"
    } else if level >= 0.45 {
        "▁▃▅·"
    } else if level >= 0.20 {
        "▁▃··"
    } else if level >= 0.04 {
        "▁···"
    } else {
        ""
    }
}

fn participant_badges(p: &Participant, is_pinned: bool) -> String {
    let mut badges = String::new();
    if is_pinned {
        badges.push('[');
        badges.push_str(&t!("room.pin_tag"));
        badges.push(']');
    } else if !p.media.video_muted {
        badges.push_str("[V]");
    }
    if p.media.raised_hand {
        if !badges.is_empty() {
            badges.push(' ');
        }
        badges.push_str("[!]");
    }
    if p.role.as_deref() == Some("moderator") {
        if !badges.is_empty() {
            badges.push(' ');
        }
        badges.push('[');
        badges.push_str(&t!("room.mod_tag"));
        badges.push(']');
    }
    badges
}
