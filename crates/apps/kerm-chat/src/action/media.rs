//! Message media actions: preview (`v`), open attachment/link (`o`), and save (`s`).

use crossterm::event::KeyEvent;
use kerm_chat_core::{
    attachments::{
        PreviewItem, extract_post_url, extract_preview_items, first_post_file, is_image_file,
    },
    params::DownloadAttachmentParams,
};
use kerm_tui::{CommonNavAction, DispatchOutcome};
use rust_i18n::t;

use super::{Effect, MediaEffect};
use crate::{
    keymap::ChatMessagesAction,
    state::{AppState, MediaPreviewContent, MediaPreviewState, Overlay, PreviewSource},
};

/// Opens the centered in-TUI media preview modal (`v`) for the selected post's previewable
/// attachments (images, GIFs, text/Markdown) and external `OpenGraph`/webhook thumbnails.
pub(super) fn preview_selected_media(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = state.selected_post(in_thread).cloned() else {
        return Vec::new();
    };
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let gallery = extract_preview_items(&post);
    let Some(first) = gallery.first() else {
        state.set_info(t!("media.preview_none").into_owned());
        return Vec::new();
    };
    let spec = build_preview_item_spec(first);
    let request_id = state.next_preview_request_id();
    let preview = MediaPreviewState {
        request_id,
        subdomain: subdomain.clone(),
        gallery,
        gallery_index: 0,
        title: spec.title,
        subtitle: spec.subtitle,
        content: MediaPreviewContent::Loading,
        open_file: spec.open_file,
        open_url: spec.open_url,
    };
    state.open_overlay(Overlay::MediaPreview(Box::new(preview)));
    vec![Effect::Media(MediaEffect::LoadPreview {
        generation: state.workspace_generation,
        request_id,
        subdomain,
        source: spec.source,
    })]
}

struct PreviewItemSpec {
    title: String,
    subtitle: String,
    open_file: Option<(String, String)>,
    open_url: Option<String>,
    source: PreviewSource,
}

fn build_preview_item_spec(item: &PreviewItem) -> PreviewItemSpec {
    match item {
        PreviewItem::Attachment(file) => {
            let is_text = !is_image_file(file);
            let is_markdown = std::path::Path::new(&file.name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
            PreviewItemSpec {
                title: file.name.clone(),
                subtitle: file.size.map_or_default(crate::i18n::format_byte_size),
                open_file: Some((file.id.clone(), file.name.clone())),
                open_url: None,
                source: PreviewSource::Attachment {
                    file_id: file.id.clone(),
                    filename: file.name.clone(),
                    is_text,
                    is_markdown,
                },
            }
        }
        PreviewItem::ExternalImage {
            title,
            image_url,
            page_url,
        } => {
            let title = title
                .clone()
                .unwrap_or_else(|| t!("media.embed_fallback_title").into_owned());
            PreviewItemSpec {
                title,
                subtitle: page_url.clone().unwrap_or_else(|| image_url.clone()),
                open_file: None,
                open_url: page_url.clone().or_else(|| Some(image_url.clone())),
                source: PreviewSource::ExternalImage {
                    url: image_url.clone(),
                },
            }
        }
    }
}

/// Handles keyboard input inside the centered media preview modal (`v`).
pub(super) fn handle_media_preview_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.keymap.common.nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Cancel) => {
            state.dismiss_overlay();
            return Vec::new();
        }
        DispatchOutcome::Matched(nav) => return apply_media_preview_nav(state, nav),
        DispatchOutcome::Pending(_) => return Vec::new(),
        DispatchOutcome::Unmatched => {}
    }
    match state.keymap.messages.dispatch(key) {
        DispatchOutcome::Matched(ChatMessagesAction::PreviewMedia) => {
            state.dismiss_overlay();
            Vec::new()
        }
        DispatchOutcome::Matched(ChatMessagesAction::OpenMedia) => {
            trigger_preview_open(state, true)
        }
        DispatchOutcome::Matched(ChatMessagesAction::SaveMedia) => {
            trigger_preview_open(state, false)
        }
        _ => Vec::new(),
    }
}

fn apply_media_preview_nav(state: &mut AppState, nav: CommonNavAction) -> Vec<Effect> {
    match nav {
        CommonNavAction::MoveLeft => return step_media_preview_gallery(state, -1),
        CommonNavAction::MoveRight => return step_media_preview_gallery(state, 1),
        CommonNavAction::MoveUp => scroll_media_preview(state, -1),
        CommonNavAction::MoveDown => scroll_media_preview(state, 1),
        CommonNavAction::PageUp => scroll_media_preview(state, -10),
        CommonNavAction::PageDown => scroll_media_preview(state, 10),
        CommonNavAction::HalfPageUp => scroll_media_preview(state, -5),
        CommonNavAction::HalfPageDown => scroll_media_preview(state, 5),
        CommonNavAction::JumpTop => set_media_preview_scroll(state, 0),
        CommonNavAction::JumpBottom => set_media_preview_scroll(state, u16::MAX),
        _ => {}
    }
    Vec::new()
}

fn step_media_preview_gallery(state: &mut AppState, delta: isize) -> Vec<Effect> {
    let Overlay::MediaPreview(preview) = &state.overlay else {
        return Vec::new();
    };
    if preview.gallery.len() <= 1 {
        return Vec::new();
    }
    let Some(next_idx) = kerm_tui::wrap_index(preview.gallery_index, delta, preview.gallery.len())
    else {
        return Vec::new();
    };
    let Some(item) = preview.gallery.get(next_idx) else {
        return Vec::new();
    };
    let spec = build_preview_item_spec(item);
    let subdomain = preview.subdomain.clone();
    let request_id = state.next_preview_request_id();
    if let Overlay::MediaPreview(preview) = &mut state.overlay {
        preview.gallery_index = next_idx;
        preview.request_id = request_id;
        preview.title = spec.title;
        preview.subtitle = spec.subtitle;
        preview.content = MediaPreviewContent::Loading;
        preview.open_file = spec.open_file;
        preview.open_url = spec.open_url;
    }
    vec![Effect::Media(MediaEffect::LoadPreview {
        generation: state.workspace_generation,
        request_id,
        subdomain,
        source: spec.source,
    })]
}

fn set_media_preview_scroll(state: &mut AppState, target: u16) {
    let max_scroll = state.layout.get().overlay_max_scroll;
    if let Overlay::MediaPreview(preview) = &mut state.overlay
        && let MediaPreviewContent::Text { scroll, .. } = &mut preview.content
    {
        *scroll = target.min(max_scroll);
    }
}

pub(super) fn scroll_media_preview(state: &mut AppState, delta: i16) {
    let max_scroll = state.layout.get().overlay_max_scroll;
    if let Overlay::MediaPreview(preview) = &mut state.overlay
        && let MediaPreviewContent::Text { scroll, .. } = &mut preview.content
    {
        if delta < 0 {
            *scroll = (*scroll)
                .min(max_scroll)
                .saturating_sub(delta.unsigned_abs());
        } else {
            *scroll = scroll.saturating_add(delta.unsigned_abs()).min(max_scroll);
        }
    }
}

fn emit_download_attachment(
    state: &mut AppState,
    file_id: String,
    filename: String,
    open_after: bool,
) -> Vec<Effect> {
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let key = if open_after {
        "media.opening"
    } else {
        "media.saving"
    };
    state.set_info(t!(key, name = filename.as_str()).into_owned());
    vec![Effect::Media(MediaEffect::DownloadAttachment(
        DownloadAttachmentParams {
            generation: state.workspace_generation,
            subdomain,
            file_id,
            filename,
            open_after,
        },
    ))]
}

fn trigger_preview_open(state: &mut AppState, open_after: bool) -> Vec<Effect> {
    let Overlay::MediaPreview(preview) = &state.overlay else {
        return Vec::new();
    };
    let open_file = preview.open_file.clone();
    let open_url = preview.open_url.clone();
    if let Some((file_id, filename)) = open_file {
        return emit_download_attachment(state, file_id, filename, open_after);
    }
    if open_after && let Some(url) = open_url {
        state.set_info(t!("media.opening", name = url.as_str()).into_owned());
        return vec![Effect::Media(MediaEffect::OpenUrl(url))];
    }
    Vec::new()
}

/// Opens the first attachment (via authenticated download) or HTTP link on the selected post.
pub(super) fn open_selected_media(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = state.selected_post(in_thread).cloned() else {
        return Vec::new();
    };
    if let Some(file) = first_post_file(&post) {
        return emit_download_attachment(state, file.id.clone(), file.name.clone(), true);
    }
    if let Some(url) = extract_post_url(&post) {
        state.set_info(t!("media.opening", name = url.as_str()).into_owned());
        return vec![Effect::Media(MediaEffect::OpenUrl(url))];
    }
    state.set_info(t!("media.none_selected").into_owned());
    Vec::new()
}

/// Downloads the first file attachment on the selected post into the user's Downloads folder.
pub(super) fn save_selected_media(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = state.selected_post(in_thread).cloned() else {
        return Vec::new();
    };
    let Some(file) = first_post_file(&post) else {
        state.set_info(t!("media.no_file_to_save").into_owned());
        return Vec::new();
    };
    emit_download_attachment(state, file.id.clone(), file.name.clone(), false)
}

pub(super) fn reduce_media(state: &mut AppState, action: super::MediaAction) -> Vec<Effect> {
    match action {
        super::MediaAction::ClipboardImageRead { target, result } => {
            super::commands::handle_clipboard_image_read(state, target, result)
        }
        super::MediaAction::Notice { is_error, message } => {
            if is_error {
                state.set_error(message);
            } else {
                state.set_info(message);
            }
            Vec::new()
        }
        super::MediaAction::PreviewLoaded {
            request_id,
            content,
        } => {
            if let Overlay::MediaPreview(preview) = &mut state.overlay
                && preview.request_id == request_id
            {
                preview.content = content;
            }
            Vec::new()
        }
        super::MediaAction::AdvancePreviewFrame => {
            if let Overlay::MediaPreview(preview) = &mut state.overlay
                && let MediaPreviewContent::Image {
                    frames, frame_idx, ..
                } = &mut preview.content
                && frames.len() > 1
            {
                *frame_idx = (*frame_idx + 1) % frames.len();
            }
            Vec::new()
        }
    }
}
