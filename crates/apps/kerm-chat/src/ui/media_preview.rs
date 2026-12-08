//! Centered Charm-styled in-TUI media preview modal (`v` on a selected message).

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph, Wrap},
};
use rust_i18n::t;

use super::{
    overlays::centered_rect, render_modal_footer, sidebar::truncate_to_width, spinner_glyph,
};
use crate::{
    attachments::render_frame_halfblocks,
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
    let modal = centered_rect(area, max_w, max_h);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    state.layout.set(regions);
    frame.render_widget(Clear, modal);

    let icon = if matches!(preview.content, MediaPreviewContent::Text { .. }) {
        "📄"
    } else {
        "🖼"
    };
    let clean_title = sanitize_terminal_text(&preview.title);
    let title_w = usize::from(modal.width).saturating_sub(8);
    let title = format!(" {icon} {} ", truncate_to_width(&clean_title, title_w));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(state.theme.border_style(true))
        .padding(Padding::new(1, 1, 0, 0))
        .title(Span::styled(title, state.theme.title_style(true)));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(4),    // media / text body
            Constraint::Length(1), // metadata / dimensions subtitle
            Constraint::Length(1), // footer shortcuts
        ])
        .split(inner);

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
                render_image_body(frame, area, img);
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

fn render_image_body(frame: &mut Frame<'_>, area: Rect, img: &crate::attachments::RgbaFrame) {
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
        Paragraph::new(tui_markdown::from_str(&safe))
    } else {
        Paragraph::new(safe)
    }
    .style(Style::default().fg(state.theme.text))
    .wrap(Wrap { trim: false });
    let max_scroll = u16::try_from(para.line_count(area.width))
        .unwrap_or(u16::MAX)
        .saturating_sub(area.height);
    let mut regions = state.layout.get();
    regions.preview_text_max_scroll = max_scroll;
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
        match state.graphics_protocol {
            crate::attachments::GraphicsProtocol::Kitty => parts.push("HD · Kitty".to_owned()),
            crate::attachments::GraphicsProtocol::Sixel => parts.push("HD · Sixel".to_owned()),
            crate::attachments::GraphicsProtocol::Halfblocks => {}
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
    if !preview.subtitle.is_empty() {
        parts.push(sanitize_terminal_text(&preview.subtitle));
    }
    let text = truncate_to_width(&parts.join(" · "), usize::from(area.width));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            text,
            Style::default().fg(state.theme.text_muted),
        ))),
        area,
    );
}

fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState, preview: &MediaPreviewState) {
    let open_lbl = t!("help.open").into_owned();
    let save_lbl = t!("help.save").into_owned();
    let scroll_lbl = t!("help.scroll").into_owned();
    let close_lbl = t!("help_modal.close").into_owned();

    let mut pairs: Vec<(&str, &str)> = Vec::new();
    if matches!(preview.content, MediaPreviewContent::Text { .. }) {
        pairs.push(("↑/↓", &scroll_lbl));
    }
    if preview.open_file.is_some() || preview.open_url.is_some() {
        pairs.push(("o", &open_lbl));
    }
    if preview.open_file.is_some() {
        pairs.push(("s", &save_lbl));
    }
    pairs.push(("Esc", &close_lbl));
    render_modal_footer(frame, area, &pairs, state);
}
