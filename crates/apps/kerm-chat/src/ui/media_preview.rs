//! Centered in-TUI media preview modal (`v` on a selected message).

use kerm_tui::{
    ModalFrameSpec, render_halfblocks_centered, render_markdown, render_modal_frame_with_padding,
    shorten_url_display,
};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Padding, Paragraph, Wrap},
};
use rust_i18n::t;

use super::{render_modal_footer, sidebar::truncate_to_width, spinner_glyph};
use crate::{
    format::{sanitize_multiline_text, sanitize_terminal_text},
    state::{AppState, MediaPreviewContent, MediaPreviewState},
};

/// Renders the centered media preview modal (images, animated GIFs, `OpenGraph` thumbnails, and text).
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    preview: &MediaPreviewState,
) {
    let max_w = area.width.saturating_sub(4).clamp(40, 96);
    let max_h = area.height.saturating_sub(2).clamp(14, 34);
    let icon = if matches!(preview.content, MediaPreviewContent::Text { .. }) {
        "📄"
    } else {
        "🖼️"
    };
    let clean_title = sanitize_terminal_text(&preview.title);
    let counter = if preview.gallery.len() > 1 {
        format!(" ({}/{})", preview.gallery_index + 1, preview.gallery.len())
    } else {
        String::new()
    };
    let title_w = usize::from(area.width.min(max_w))
        .saturating_sub(8)
        .saturating_sub(counter.len());
    let title = format!(
        "{icon} {}{counter}",
        truncate_to_width(&clean_title, title_w)
    );
    let modal = render_modal_frame_with_padding(
        frame,
        area,
        ModalFrameSpec {
            size: (max_w, max_h),
            padding: Padding::new(1, 1, 0, 0),
            title: &title,
            border_style: None,
        },
        &state.theme,
    );
    let mut regions = state.layout.get();
    regions.overlay_modal = modal.outer;
    state.layout.set(regions);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(4),    // media / text body
            Constraint::Length(1), // metadata / dimensions subtitle
            Constraint::Length(1), // footer shortcuts
        ])
        .split(modal.inner);

    render_body(frame, chunks[0], state, preview);
    render_subtitle(frame, chunks[1], state, preview);
    render_footer(frame, chunks[2], state, preview);
}

fn render_body(frame: &mut Frame<'_>, area: Rect, state: &AppState, preview: &MediaPreviewState) {
    match &preview.content {
        MediaPreviewContent::Loading => render_loading_body(frame, area, state),
        MediaPreviewContent::Image {
            frames, frame_idx, ..
        } => {
            let mut regions = state.layout.get();
            regions.preview_image_area = area;
            state.layout.set(regions);
            if !state.graphics_protocol.is_hd()
                && let Some(img) = frames.get(*frame_idx).or_else(|| frames.first())
            {
                render_halfblocks_centered(frame, area, &img.frame);
            }
        }
        MediaPreviewContent::Text { .. } => render_text_body(frame, area, state, &preview.content),
        MediaPreviewContent::Error(msg) => {
            let line = Line::from(Span::styled(
                sanitize_terminal_text(msg),
                Style::default().fg(state.theme.error),
            ));
            frame.render_widget(
                Paragraph::new(line)
                    .wrap(Wrap { trim: false })
                    .alignment(Alignment::Center),
                area,
            );
        }
    }
}

fn render_loading_body(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let spinner = spinner_glyph(state.spinner_frame);
    let line = Line::from(vec![
        Span::styled(
            format!("{spinner} "),
            Style::default().fg(state.theme.accent),
        ),
        Span::styled(
            t!("media.preview_loading").into_owned(),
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

fn render_text_body(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    content: &MediaPreviewContent,
) {
    let MediaPreviewContent::Text {
        raw,
        scroll,
        is_markdown,
    } = content
    else {
        return;
    };
    let safe = sanitize_multiline_text(raw);
    let para = if *is_markdown {
        Paragraph::new(render_markdown(&safe, &state.theme))
    } else {
        Paragraph::new(safe)
    }
    .style(Style::default().fg(state.theme.text))
    .wrap(Wrap { trim: false });
    let max_scroll = u16::try_from(para.line_count(area.width))
        .unwrap_or(u16::MAX)
        .saturating_sub(area.height);
    let mut regions = state.layout.get();
    regions.overlay_max_scroll = max_scroll;
    state.layout.set(regions);
    let clamped = (*scroll).min(max_scroll);
    frame.render_widget(para.scroll((clamped, 0)), area);
}

fn render_subtitle(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    preview: &MediaPreviewState,
) {
    let mut parts = Vec::new();
    if let MediaPreviewContent::Image {
        frames,
        frame_idx,
        width,
        height,
    } = &preview.content
    {
        parts.push(format!("{width}×{height}"));
        if state.graphics_protocol.is_hd() {
            parts.push(state.graphics_protocol.display_label().to_owned());
        }
        if frames.len() > 1 {
            parts.push(
                t!(
                    "media.preview_frame",
                    current = frame_idx + 1,
                    total = frames.len()
                )
                .into_owned(),
            );
        }
    }
    let total_width = usize::from(area.width);
    if !preview.subtitle.is_empty() {
        let prefix_width = if parts.is_empty() {
            0
        } else {
            Span::raw(parts.join(" · ")).width() + 3
        };
        let subtitle =
            format_subtitle_part(&preview.subtitle, total_width.saturating_sub(prefix_width));
        if !subtitle.is_empty() {
            parts.push(subtitle);
        }
    }
    let text = truncate_to_width(&parts.join(" · "), total_width);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            text,
            Style::default().fg(state.theme.text_muted),
        ))),
        area,
    );
}

fn format_subtitle_part(raw: &str, budget: usize) -> String {
    let clean = sanitize_terminal_text(raw);
    if is_http_url(&clean) {
        shorten_url_display(&clean, budget)
    } else {
        clean
    }
}

fn is_http_url(text: &str) -> bool {
    text.get(..8)
        .is_some_and(|head| head.eq_ignore_ascii_case("https://"))
        || text
            .get(..7)
            .is_some_and(|head| head.eq_ignore_ascii_case("http://"))
}

fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState, preview: &MediaPreviewState) {
    let entries = [
        (preview.gallery.len() > 1, "←/→", t!("help.gallery_nav")),
        (
            matches!(preview.content, MediaPreviewContent::Text { .. }),
            "↑/↓",
            t!("help.scroll"),
        ),
        (
            preview.open_file.is_some() || preview.open_url.is_some(),
            "o",
            t!("help.open"),
        ),
        (preview.open_file.is_some(), "s", t!("help.save")),
        (true, "Esc", t!("help_modal.close")),
    ];
    let pairs: Vec<(&str, &str)> = entries
        .iter()
        .filter(|(show, _, _)| *show)
        .map(|(_, key, label)| (*key, label.as_ref()))
        .collect();
    render_modal_footer(frame, area, &pairs, state);
}
