//! Inline Markdown image cards and bounded RGB half-block thumbnail rendering.

use kerm_chat_api::models::post::Post;
use kerm_chat_core::attachments::{
    InlineImageEntry, extract_markdown_images, markdown_image_label,
};
use kerm_tui::render_frame_halfblocks;
use ratatui::{
    style::Style,
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    linked_markdown::RenderedLines,
    message_item::{BodyLayout, Gutter},
    sidebar::truncate_to_width,
};
use crate::state::AppState;

/// Maximum thumbnail height (terminal rows) in compact viewports (`80×24`).
const COMPACT_THUMB_MAX_HEIGHT: u16 = 5;

/// Maximum thumbnail height (terminal rows) in standard/tall viewports (`120×36+`).
const STANDARD_THUMB_MAX_HEIGHT: u16 = 8;

/// Appends collapsed or expanded inline Markdown image cards (with bounded RGB half-block
/// thumbnails when decoded and not in `NO_COLOR` monochrome mode) for `post`.
pub(super) fn append_inline_images(
    lines: &mut RenderedLines,
    post: &Post,
    gutter: Gutter,
    layout: BodyLayout,
    state: &AppState,
) {
    let images = extract_markdown_images(post);
    if images.is_empty() {
        return;
    }
    for img in &images {
        let entry = state.inline_images.get(&img.url);
        let decoded_dims = match entry {
            Some(InlineImageEntry::Ready(frame)) => Some((frame.width, frame.height)),
            _ => None,
        };
        let label = markdown_image_label(img, decoded_dims);
        if state.media_collapse.is_image_expanded(post.id, &img.url) {
            append_expanded_inline_image(lines, (&label, entry), (gutter, layout), state);
        } else {
            append_collapsed_inline_image(lines, &label, (gutter, layout), state);
        }
    }
}

fn append_collapsed_inline_image(
    lines: &mut RenderedLines,
    label: &str,
    (gutter, layout): (Gutter, BodyLayout),
    state: &AppState,
) {
    let prefix = "┃ ▸ 🖼 ";
    let budget = layout
        .width
        .saturating_sub(Span::raw(prefix).width())
        .max(8);
    let short_label = truncate_to_width(label, budget);
    lines.push(Line::from(vec![
        Span::styled(gutter.glyph, Style::default().fg(gutter.color)),
        Span::styled(
            format!("{prefix}{short_label}"),
            Style::default().fg(state.theme.text_muted),
        ),
    ]));
}

fn append_expanded_inline_image(
    lines: &mut RenderedLines,
    (label, entry): (&str, Option<&InlineImageEntry>),
    (gutter, layout): (Gutter, BodyLayout),
    state: &AppState,
) {
    let status_suffix = inline_status_suffix(entry, state.theme.monochrome);
    let bar_prefix = "┃ ";
    let icon_prefix = "▾ 🖼 ";
    let used_w = Span::raw(bar_prefix).width()
        + Span::raw(icon_prefix).width()
        + status_suffix.as_deref().map_or(0, |s| Span::raw(s).width());
    let short_label = truncate_to_width(label, layout.width.saturating_sub(used_w).max(8));

    let mut header_spans = vec![
        Span::styled(gutter.glyph, Style::default().fg(gutter.color)),
        Span::styled(
            bar_prefix,
            Style::default().fg(state.theme.accent_secondary),
        ),
        Span::styled(
            format!("{icon_prefix}{short_label}"),
            Style::default().fg(state.theme.accent_secondary),
        ),
    ];
    if let Some(suffix) = status_suffix {
        header_spans.push(Span::styled(
            suffix,
            Style::default().fg(state.theme.text_muted),
        ));
    }
    lines.push(Line::from(header_spans));

    if !state.theme.monochrome
        && let Some(InlineImageEntry::Ready(frame)) = entry
    {
        append_inline_thumbnail(lines, frame, (gutter, layout), state);
    }
}

fn inline_status_suffix(entry: Option<&InlineImageEntry>, monochrome: bool) -> Option<String> {
    if monochrome {
        return None;
    }
    match entry {
        Some(InlineImageEntry::Loading) => Some(format!(" · ⋯ {}", t!("media.inline_loading"))),
        Some(InlineImageEntry::Failed) => Some(format!(" · {}", t!("media.inline_failed"))),
        _ => None,
    }
}

fn append_inline_thumbnail(
    lines: &mut RenderedLines,
    frame: &kerm_tui::RgbaFrame,
    (gutter, layout): (Gutter, BodyLayout),
    state: &AppState,
) {
    let max_w = u16::try_from(layout.width.saturating_sub(4).clamp(8, 48)).unwrap_or(48);
    let max_h = if layout.compact_viewport {
        COMPACT_THUMB_MAX_HEIGHT
    } else {
        STANDARD_THUMB_MAX_HEIGHT
    };
    for thumb_line in render_frame_halfblocks(frame, max_w, max_h) {
        let mut spans = Vec::with_capacity(thumb_line.spans.len() + 2);
        spans.push(Span::styled(
            gutter.glyph,
            Style::default().fg(gutter.color),
        ));
        spans.push(Span::styled(
            "┃ ",
            Style::default().fg(state.theme.accent_secondary),
        ));
        spans.extend(thumb_line.spans);
        lines.push(Line::from(spans));
    }
}
