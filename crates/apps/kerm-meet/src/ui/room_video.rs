//! Remote video stage (Halfblocks + HD canvas slot + waiting spinner).

use kerm_tui::{
    GraphicsProtocol, RgbaFrame, render_frame_halfblocks, sanitize_terminal_text, spinner_glyph,
    truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};
use rust_i18n::t;

use crate::state::{AppState, LOCAL_PREVIEW_ENDPOINT};

/// Renders the video stage for `endpoint_id` inside `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState, endpoint_id: &str) {
    if area.width == 0 || area.height < 2 {
        return;
    }
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1)])
        .split(area);

    render_stage_bar(frame, rows[0], state, endpoint_id);
    render_stage_canvas(frame, rows[1], state, endpoint_id);
}

fn render_stage_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState, endpoint_id: &str) {
    let theme = &state.theme;
    let is_local = endpoint_id == LOCAL_PREVIEW_ENDPOINT;
    let is_dominant = !is_local && state.dominant_speaker.as_deref() == Some(endpoint_id);
    let is_pinned = state.pinned_video_endpoint.as_deref() == Some(endpoint_id);

    let (glyph, glyph_color) = if is_dominant {
        ("★", theme.accent)
    } else {
        ("●", theme.status_online)
    };
    let clean_nick = resolve_stage_nick(state, endpoint_id, is_local);
    let mode_tag = if is_pinned {
        format!(" [{}]", t!("room.video_pinned"))
    } else if is_local {
        format!(" [{}]", t!("room.video_preview"))
    } else {
        format!(" [{}]", t!("room.video_auto"))
    };
    let meta = format_video_meta(state, endpoint_id);

    let meta_w = Span::raw(&meta).width();
    let tag_w = Span::raw(&mode_tag).width();
    let left_budget = usize::from(area.width).saturating_sub(4 + tag_w + meta_w + 4);
    let trimmed_nick = truncate_to_width(&clean_nick, left_budget);
    let used = 4 + Span::raw(&trimmed_nick).width() + tag_w + meta_w + 2;
    let pad = usize::from(area.width).saturating_sub(used).max(1);

    let spans = vec![
        Span::raw("  "),
        Span::styled(format!("{glyph} "), Style::default().fg(glyph_color)),
        Span::styled(
            trimmed_nick,
            Style::default()
                .fg(theme.nick_color(&clean_nick))
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(mode_tag, Style::default().fg(theme.accent_secondary)),
        Span::raw(" ".repeat(pad)),
        Span::styled(meta, Style::default().fg(theme.text_muted)),
        Span::raw("  "),
    ];
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn resolve_stage_nick(state: &AppState, endpoint_id: &str, is_local: bool) -> String {
    if is_local {
        let base = state
            .participants
            .iter()
            .find(|p| p.is_self)
            .map_or(state.nick_input.as_str(), |p| p.nick.as_str());
        return format!("{} {}", sanitize_terminal_text(base), t!("room.you_tag"));
    }
    let nick = state
        .participants
        .iter()
        .find(|p| p.endpoint_id == endpoint_id)
        .map_or(endpoint_id, |p| p.nick.as_str());
    sanitize_terminal_text(nick)
}

fn format_video_meta(state: &AppState, endpoint_id: &str) -> String {
    let Some(img) = state.active_video_frame(endpoint_id) else {
        return String::new();
    };
    let proto = match state.graphics_protocol {
        GraphicsProtocol::Kitty => "HD · Kitty",
        GraphicsProtocol::Sixel => "HD · Sixel",
        GraphicsProtocol::Halfblocks => "Halfblocks",
    };
    format!("{}×{} · {proto}", img.width, img.height)
}

fn render_stage_canvas(frame: &mut Frame<'_>, area: Rect, state: &AppState, endpoint_id: &str) {
    let mut regions = state.layout.get();
    regions.video_stage_area = area;
    state.layout.set(regions);

    frame.render_widget(Clear, area);
    if let Some(img) = state.active_video_frame(endpoint_id) {
        if !state.graphics_protocol.is_hd() {
            render_halfblocks_centered(frame, area, img);
        }
        return;
    }

    let spinner = spinner_glyph(state.spinner_frame);
    let wait_label = if endpoint_id == LOCAL_PREVIEW_ENDPOINT {
        t!("room.cam_starting")
    } else {
        t!("room.video_waiting")
    };
    let line = Line::from(vec![
        Span::styled(
            format!("{spinner} "),
            Style::default().fg(state.theme.accent),
        ),
        Span::styled(
            wait_label.into_owned(),
            Style::default().fg(state.theme.text_muted),
        ),
    ]);
    let row = Rect::new(
        area.x,
        area.y.saturating_add(area.height / 2),
        area.width,
        1,
    );
    frame.render_widget(Paragraph::new(line).alignment(Alignment::Center), row);
}

fn render_halfblocks_centered(frame: &mut Frame<'_>, area: Rect, img: &RgbaFrame) {
    let lines = render_frame_halfblocks(img, area.width, area.height);
    let pad_top = area
        .height
        .saturating_sub(u16::try_from(lines.len()).unwrap_or(0))
        / 2;
    let draw_area = Rect::new(
        area.x,
        area.y.saturating_add(pad_top),
        area.width,
        area.height.saturating_sub(pad_top),
    );
    frame.render_widget(Paragraph::new(lines), draw_area);
}
