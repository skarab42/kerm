//! Centered in-TUI media preview modal (`v` on a selected message).

mod text_body;

use kerm_tui::{
    ModalFrameSpec, render_halfblocks_centered, render_modal_frame_with_padding,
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

use self::text_body::render_text_body;
use super::{render_modal_footer, sidebar::truncate_to_width};
use crate::{
    format::sanitize_terminal_text,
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
        MediaPreviewContent::Text { .. } => render_text_body(frame, area, state, preview),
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
    let label = t!("media.preview_loading");
    kerm_tui::render_centered_spinner(
        frame,
        area,
        kerm_tui::SpinnerFrame::Animated(state.spinner_frame),
        &label,
        &state.theme,
    );
}

fn render_subtitle(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    preview: &MediaPreviewState,
) {
    let mut parts = Vec::new();
    match &preview.content {
        MediaPreviewContent::Image {
            frames,
            frame_idx,
            width,
            height,
        } => {
            parts.push(format!("{width}×{height}"));
            if state.graphics_protocol.is_hd() {
                parts.push(state.graphics_protocol.display_label().to_owned());
            }
            if frames.len() > 1 {
                let current = frame_idx + 1;
                let total = frames.len();
                parts
                    .push(t!("media.preview_frame", current = current, total = total).into_owned());
            }
        }
        MediaPreviewContent::Text {
            truncated: true, ..
        } => parts.push(t!("media.preview_truncated").into_owned()),
        _ => {}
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
    let is_text = matches!(preview.content, MediaPreviewContent::Text { .. });
    let has_hscroll = is_text && state.layout.get().overlay_max_scroll_x > 0;
    let pan_key = if preview.gallery.len() > 1 {
        "Shift+←/→"
    } else {
        "←/→"
    };
    let entries = [
        (preview.gallery.len() > 1, "←/→", t!("help.gallery_nav")),
        (is_text, "↑/↓", t!("help.scroll")),
        (has_hscroll, pan_key, t!("help.pan")),
        (is_text, "y", t!("help.copy")),
        (
            preview.open_file.is_some() || preview.open_url.is_some(),
            "o",
            t!("help.open"),
        ),
        (preview.open_file.is_some(), "s", t!("help.save")),
        (true, "Esc", t!("help_modal.close")),
    ];
    let mut pairs: Vec<(&str, &str)> = entries
        .iter()
        .filter(|(show, _, _)| *show)
        .map(|(_, key, label)| (*key, label.as_ref()))
        .collect();
    fit_footer_pairs(
        &mut pairs,
        usize::from(area.width),
        &[pan_key, "↑/↓", "s", "o", "←/→"],
        &state.theme,
    );
    render_modal_footer(frame, area, &pairs, state);
}

fn fit_footer_pairs(
    pairs: &mut Vec<(&str, &str)>,
    max_width: usize,
    drop_order: &[&str],
    theme: &kerm_tui::Theme,
) {
    for &drop_key in drop_order {
        if kerm_tui::build_help_bar_line(pairs, theme).width() <= max_width {
            break;
        }
        if let Some(pos) = pairs.iter().position(|(key, _)| *key == drop_key) {
            pairs.remove(pos);
        }
    }
}
