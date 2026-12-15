//! Left sidebar for `kerm-meet`: brand pill header and live participants.

use kerm_meet_rt::{MediaFlags, Participant};
use kerm_tui::{
    Theme, render_brand_header, render_horizontal_divider, sanitize_terminal_text,
    truncate_to_width,
};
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

    render_sidebar_header(frame, sections[0], state);
    render_participants(frame, sections[1], state);
}

fn render_sidebar_header(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let brand = t!("app.brand");
    let focused = state.room_focus == RoomFocus::Controls;
    if !state.launch.from_chat {
        let subtitle = state.room_display_title("…");
        render_brand_header(frame, area, (&brand, &subtitle), focused, &state.theme);
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);
    let theme = &state.theme;
    let pill = Span::styled(format!(" {brand} "), theme.pill_style());
    let badge = t!("status.from_chat");
    let budget = usize::from(rows[0].width).saturating_sub(2 + pill.width() + 2 + 1);
    let trimmed = truncate_to_width(&badge, budget);

    let line = Line::from(vec![
        Span::raw("  "),
        pill,
        Span::styled(
            format!("  {trimmed}"),
            Style::default()
                .fg(theme.accent_secondary)
                .add_modifier(Modifier::BOLD),
        ),
    ]);
    frame.render_widget(Paragraph::new(line), rows[0]);
    render_horizontal_divider(frame, rows[1], theme, focused);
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
    let visible_rows = usize::from(regions.participants_list.height);
    let max_scroll = state.participants.len().saturating_sub(visible_rows);
    let offset = state.participants_scroll.min(max_scroll);
    regions.participants_max_scroll = max_scroll;
    regions.participants_scroll_offset = offset;
    state.layout.set(regions);

    let mut lines = vec![
        Line::raw(""),
        participants_header_line(state.participants.len(), offset, max_scroll, width, theme),
    ];

    let local_media = state.effective_local_media();
    let end = offset
        .saturating_add(visible_rows)
        .min(state.participants.len());
    for p in &state.participants[offset..end] {
        let media = if p.is_self { local_media } else { p.media };
        let indicators = ParticipantIndicators {
            media,
            level: participant_level(state, p, media),
            is_dominant: state.dominant_speaker.as_deref() == Some(p.endpoint_id.as_str())
                && (!p.is_self || !media.audio_muted),
            is_pinned: match &state.pinned_video_source {
                Some(VideoStageSource::LocalPreview) => p.is_self,
                Some(VideoStageSource::Remote(ep)) => !p.is_self && ep == &p.endpoint_id,
                None => false,
            },
        };
        lines.push(format_participant_row(p, &indicators, width, theme));
    }

    frame.render_widget(Paragraph::new(lines), area);
}

fn participants_header_line(
    count: usize,
    offset: usize,
    max_scroll: usize,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let cue = match (offset > 0, offset < max_scroll) {
        (true, true) => " ↑↓",
        (true, false) => " ↑",
        (false, true) => " ↓",
        (false, false) => "",
    };
    let muted = Style::default().fg(theme.text_muted);
    let prefix_w = 4; // "  ▾ "
    let cue_w = Span::raw(cue).width();
    let label_budget = width.saturating_sub(prefix_w + cue_w);
    let label = truncate_to_width(
        &format!("{} ({count})", t!("room.participants")),
        label_budget,
    );
    let mut spans = vec![
        Span::raw("  "),
        Span::styled("▾ ", muted),
        Span::styled(label, muted.add_modifier(Modifier::BOLD)),
    ];
    if !cue.is_empty() && width >= prefix_w + cue_w {
        spans.push(Span::styled(cue, muted));
    }
    Line::from(spans)
}

struct ParticipantIndicators {
    media: MediaFlags,
    level: f32,
    is_dominant: bool,
    is_pinned: bool,
}

fn participant_level(state: &AppState, p: &Participant, media: MediaFlags) -> f32 {
    if media.audio_muted {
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
    indicators: &ParticipantIndicators,
    max_width: usize,
    theme: &Theme,
) -> Line<'static> {
    let (dot, dot_color) = if indicators.is_dominant {
        ("★", theme.accent)
    } else if indicators.media.audio_muted {
        ("○", theme.status_offline)
    } else {
        ("●", theme.status_online)
    };
    let vu = vu_meter_glyphs(indicators.level);
    let badges = participant_badges(p, indicators.media, indicators.is_pinned);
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

fn participant_badges(p: &Participant, media: MediaFlags, is_pinned: bool) -> String {
    let mut badges = String::new();
    if is_pinned {
        badges.push('[');
        badges.push_str(&t!("room.pin_tag"));
        badges.push(']');
    } else if !media.video_muted {
        badges.push_str("[V]");
    }
    if media.raised_hand {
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
