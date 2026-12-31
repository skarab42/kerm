//! Centered in-TUI media preview modal (`v` on a selected message).

use kerm_tui::{
    modal_cancel_key, modal_nav_lr_key, modal_nav_ud_key, pair_key, render_halfblocks_centered,
    shorten_url_display,
};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use super::{
    help_bar::push_footer_key,
    render_modal_footer,
    scrollable_text::{
        ScrollableTextSpec, fit_footer_pairs, render_document_modal_frame, render_scrollable_text,
    },
    sidebar::truncate_to_width,
};
use crate::{
    format::sanitize_terminal_text,
    keymap::ChatMessagesAction,
    state::{AppState, MediaPreviewContent, MediaPreviewState, render_cache::PreviewCacheKey},
};

/// Renders the centered media preview modal (images, animated GIFs, `OpenGraph` thumbnails, and text).
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    preview: &MediaPreviewState,
) {
    let max_w = area.width.saturating_sub(4).clamp(40, 96);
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
    let inner = render_document_modal_frame(frame, area, &title, state);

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
                render_halfblocks_centered(frame, area, &img.frame);
            }
        }
        MediaPreviewContent::Text { .. } => render_text_preview(frame, area, state, preview),
        MediaPreviewContent::DecodeError(err) => {
            let open_key = state
                .keymap
                .messages
                .primary_key(ChatMessagesAction::OpenMedia);
            let msg = crate::i18n::format_image_decode_error(*err, open_key.as_deref());
            render_error_body(frame, area, &msg, state.theme.error);
        }
        MediaPreviewContent::Error(msg) => {
            render_error_body(frame, area, msg, state.theme.error);
        }
    }
}

fn render_text_preview(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    preview: &MediaPreviewState,
) {
    let MediaPreviewContent::Text {
        raw,
        scroll,
        scroll_x,
        is_markdown,
        ..
    } = &preview.content
    else {
        return;
    };
    render_scrollable_text(
        frame,
        area,
        state,
        &ScrollableTextSpec {
            cache: &preview.text_cache,
            cache_key: PreviewCacheKey {
                request_id: preview.request_id,
                width: usize::from(area.width),
                theme: state.theme,
                is_markdown: *is_markdown,
                code_line_numbers: false,
            },
            raw,
            filename: &preview.title,
            scroll: *scroll,
            scroll_x: *scroll_x,
            chat_markdown: false,
        },
    );
}

fn render_error_body(frame: &mut Frame<'_>, area: Rect, msg: &str, color: ratatui::style::Color) {
    let line = Line::from(Span::styled(
        sanitize_terminal_text(msg),
        Style::default().fg(color),
    ));
    frame.render_widget(
        Paragraph::new(line)
            .wrap(Wrap { trim: false })
            .alignment(Alignment::Center),
        area,
    );
}

fn render_loading_body(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let label = t!("media.preview_loading");
    kerm_tui::render_centered_spinner(frame, area, state.spinner(), &label, &state.theme);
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

struct PreviewFooterKeys {
    gallery: Option<String>,
    scroll: Option<String>,
    pan: Option<String>,
    copy: Option<String>,
    open: Option<String>,
    save: Option<String>,
}

fn resolve_footer_keys(state: &AppState, preview: &MediaPreviewState) -> PreviewFooterKeys {
    let km = &state.keymap;
    let is_text = matches!(preview.content, MediaPreviewContent::Text { .. });
    let has_gallery = preview.gallery.len() > 1;
    let has_hscroll = is_text && state.layout.get().overlay_max_scroll_x > 0;
    let pan = has_hscroll
        .then(|| {
            let hscroll = pair_key(
                km.messages.primary_key(ChatMessagesAction::ScrollLeft),
                km.messages.primary_key(ChatMessagesAction::ScrollRight),
            );
            if has_gallery {
                hscroll
            } else {
                modal_nav_lr_key(&km.common).or(hscroll)
            }
        })
        .flatten();
    PreviewFooterKeys {
        gallery: has_gallery.then(|| modal_nav_lr_key(&km.common)).flatten(),
        scroll: is_text.then(|| modal_nav_ud_key(&km.common)).flatten(),
        pan,
        copy: is_text
            .then(|| km.messages.primary_key(ChatMessagesAction::Copy))
            .flatten(),
        open: (preview.open_file.is_some() || preview.open_url.is_some())
            .then(|| km.messages.primary_key(ChatMessagesAction::OpenMedia))
            .flatten(),
        save: preview
            .open_file
            .is_some()
            .then(|| km.messages.primary_key(ChatMessagesAction::SaveMedia))
            .flatten(),
    }
}

fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState, preview: &MediaPreviewState) {
    let keys = resolve_footer_keys(state, preview);
    let mut owned = Vec::with_capacity(7);
    push_footer_key(&mut owned, keys.gallery.clone(), t!("help.gallery_nav"));
    push_footer_key(&mut owned, keys.scroll.clone(), t!("help.scroll"));
    push_footer_key(&mut owned, keys.pan.clone(), t!("help.pan"));
    push_footer_key(&mut owned, keys.copy, t!("help.copy"));
    push_footer_key(&mut owned, keys.open.clone(), t!("help.open"));
    push_footer_key(&mut owned, keys.save.clone(), t!("help.save"));
    push_footer_key(
        &mut owned,
        modal_cancel_key(&state.keymap.common),
        t!("help_modal.close"),
    );

    let mut pairs: Vec<(&str, &str)> = owned
        .iter()
        .map(|(key, label)| (key.as_str(), label.as_str()))
        .collect();
    let drop_order: Vec<&str> = [
        keys.pan.as_deref(),
        keys.scroll.as_deref(),
        keys.save.as_deref(),
        keys.open.as_deref(),
        keys.gallery.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect();
    fit_footer_pairs(
        &mut pairs,
        usize::from(area.width),
        &drop_order,
        &state.theme,
    );
    render_modal_footer(frame, area, &pairs, state);
}
