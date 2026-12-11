//! Remote video stage (Halfblocks + HD canvas slot + waiting spinner).

use kerm_tui::{
    render_halfblocks_centered, sanitize_terminal_text, spinner_glyph, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};
use rust_i18n::t;

use crate::state::{AppState, VideoStageSource};

/// Renders the video stage for `source` inside `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    source: &VideoStageSource,
) {
    if area.width == 0 || area.height < 2 {
        return;
    }
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1)])
        .split(area);

    render_stage_bar(frame, rows[0], state, source);
    render_stage_canvas(frame, rows[1], state, source);
}

fn render_stage_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    source: &VideoStageSource,
) {
    let theme = &state.theme;
    let is_dominant = match source {
        VideoStageSource::LocalPreview => false,
        VideoStageSource::Remote(ep) => state.dominant_speaker.as_deref() == Some(ep.as_str()),
    };
    let is_pinned = state.pinned_video_source.as_ref() == Some(source);

    let (glyph, glyph_color) = if is_dominant {
        ("★", theme.accent)
    } else {
        ("●", theme.status_online)
    };
    let stage_nick = resolve_stage_nick(state, source);
    let mode_tag = if is_pinned {
        format!(" [{}]", t!("room.video_pinned"))
    } else {
        match source {
            VideoStageSource::LocalPreview => format!(" [{}]", t!("room.video_preview")),
            VideoStageSource::Remote(_) => format!(" [{}]", t!("room.video_auto")),
        }
    };
    let meta = format_video_meta(state, source);

    let meta_w = Span::raw(&meta).width();
    let tag_w = Span::raw(&mode_tag).width();
    let left_budget = usize::from(area.width).saturating_sub(4 + tag_w + meta_w + 4);
    let trimmed_nick = truncate_to_width(&stage_nick.display, left_budget);
    let used = 4 + Span::raw(&trimmed_nick).width() + tag_w + meta_w + 2;
    let pad = usize::from(area.width).saturating_sub(used).max(1);

    let spans = vec![
        Span::raw("  "),
        Span::styled(format!("{glyph} "), Style::default().fg(glyph_color)),
        Span::styled(
            trimmed_nick,
            Style::default()
                .fg(theme.nick_color(&stage_nick.color_key))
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

struct StageNick {
    color_key: String,
    display: String,
}

fn resolve_stage_nick(state: &AppState, source: &VideoStageSource) -> StageNick {
    match source {
        VideoStageSource::LocalPreview => {
            let base = state
                .participants
                .iter()
                .find(|p| p.is_self)
                .map_or(state.nick_input.as_str(), |p| p.nick.as_str());
            let color_key = sanitize_terminal_text(base);
            let display = format!("{color_key} {}", t!("room.you_tag"));
            StageNick { color_key, display }
        }
        VideoStageSource::Remote(endpoint_id) => {
            let nick = state
                .participants
                .iter()
                .find(|p| p.endpoint_id == *endpoint_id)
                .map_or(endpoint_id.as_str(), |p| p.nick.as_str());
            let color_key = sanitize_terminal_text(nick);
            let display = color_key.clone();
            StageNick { color_key, display }
        }
    }
}

fn format_video_meta(state: &AppState, source: &VideoStageSource) -> String {
    let Some(img) = state.active_video_frame(source) else {
        return String::new();
    };
    let proto = state.graphics_protocol.display_label();
    format!("{}×{} · {proto}", img.width, img.height)
}

fn render_stage_canvas(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    source: &VideoStageSource,
) {
    let mut regions = state.layout.get();
    regions.video_stage_area = area;
    state.layout.set(regions);

    frame.render_widget(Clear, area);
    if let Some(img) = state.active_video_frame(source) {
        if !state.graphics_protocol.is_hd() {
            render_halfblocks_centered(frame, area, img);
        }
        return;
    }

    let spinner = spinner_glyph(state.spinner_frame);
    let wait_label = match source {
        VideoStageSource::LocalPreview => t!("room.cam_starting"),
        VideoStageSource::Remote(_) => t!("room.video_waiting"),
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

#[cfg(test)]
mod tests {
    use kerm_meet_rt::{MediaFlags, Participant};
    use kerm_tui::ThemePreset;
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};

    use super::render;
    use crate::{
        i18n::TestLocaleGuard,
        state::{AppState, VideoStageSource},
    };

    #[test]
    fn local_preview_hashes_bare_nick_across_locales() {
        let bare_nick = "Alice";
        let mut state = AppState::new(ThemePreset::Charm, bare_nick.to_owned(), Vec::new());
        state.upsert_participant(Participant {
            endpoint_id: "me".to_owned(),
            nick: format!("\x1b[31m{bare_nick}\x1b[0m"),
            media: MediaFlags {
                audio_muted: true,
                video_muted: false,
                raised_hand: false,
            },
            role: None,
            is_self: true,
        });
        let expected_fg = state.theme.nick_color(bare_nick);

        for (locale, expected_tag) in [("en", "(you)"), ("fr", "(vous)")] {
            let _guard = TestLocaleGuard::set(locale);
            let expected_display = format!("{bare_nick} {expected_tag}");
            assert_ne!(
                expected_fg,
                state.theme.nick_color(&expected_display),
                "test nick must discriminate bare vs tagged color in locale={locale}"
            );
            let backend = TestBackend::new(80, 10);
            let mut terminal = Terminal::new(backend).unwrap_or_else(|_| unreachable!());
            let _ = terminal.draw(|f| {
                render(
                    f,
                    Rect::new(0, 0, 80, 10),
                    &state,
                    &VideoStageSource::LocalPreview,
                );
            });
            let buf = terminal.backend().buffer();
            let row0: String = (0..80).map(|x| buf[(x, 0)].symbol()).collect();
            assert!(
                row0.contains(&expected_display),
                "locale={locale} row0={row0:?}"
            );

            // Stage bar starts with `"  ● "` (4 cells) followed by the nick span.
            let nick_start = 4u16;
            let nick_len = u16::try_from(expected_display.len()).unwrap_or(0);
            for x in nick_start..(nick_start + nick_len) {
                assert_eq!(
                    buf[(x, 0)].fg,
                    expected_fg,
                    "locale={locale} cell x={x} ({:?}) should use bare nick color",
                    buf[(x, 0)].symbol()
                );
            }
        }
    }
}
