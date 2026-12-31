//! Message media actions: preview (`v`), open attachment/link (`o`), and save (`s`).

mod inline;
mod preview;

use kerm_chat_api::models::post::FileInfo;
use kerm_chat_core::attachments::{
    OpenableItem, PreviewItem, extract_openable_items, extract_preview_items, is_image_file,
    is_text_file, post_files,
};
use rust_i18n::t;

pub(super) use self::{
    inline::{schedule_inline_image_loads, schedule_single_inline_image_load},
    preview::{
        apply_clamped_scroll, handle_media_preview_key, scroll_media_preview,
        scroll_media_preview_x,
    },
};
use super::{Effect, MediaEffect, params::DownloadAttachmentParams};
use crate::state::{
    AppState, MediaPreviewContent, MediaPreviewState, Overlay, PostItemAction,
    PostItemsPickerState, PostPickerItem, PreviewSource,
};

/// Opens the centered in-TUI media preview modal (`v`) for the selected post's previewable
/// attachments (images, GIFs, text/Markdown) and external `OpenGraph`/webhook thumbnails.
pub(super) fn preview_selected_media(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = state.selected_post(in_thread).cloned() else {
        return Vec::new();
    };
    let gallery = extract_preview_items(&post);
    if gallery.is_empty() {
        state.set_info(t!("media.preview_none").into_owned());
        return Vec::new();
    }
    open_media_preview_gallery(state, gallery)
}

/// Opens the centered in-TUI media preview modal for a single [`FileInfo`] attachment, or surfaces
/// a localized notice when the file format is not previewable in-TUI (e.g. PDF, video, archive).
pub(super) fn preview_file_info(state: &mut AppState, file: FileInfo) -> Vec<Effect> {
    if !is_image_file(&file) && !is_text_file(&file) {
        let name = crate::format::sanitize_terminal_text(&file.name);
        let open_key = if matches!(state.overlay, Overlay::Search(_)) {
            state
                .keymap
                .modals
                .primary_non_printable_key(crate::keymap::ChatModalAction::FileOpen)
        } else {
            state
                .keymap
                .modals
                .primary_key(crate::keymap::ChatModalAction::FileOpen)
        };
        let msg = open_key.map_or_else(
            || {
                t!(
                    "search.file_preview_unsupported_no_key",
                    name = name.as_str()
                )
            },
            |key| {
                t!(
                    "search.file_preview_unsupported",
                    name = name.as_str(),
                    key = key.as_str()
                )
            },
        );
        state.set_info(msg.into_owned());
        return Vec::new();
    }
    open_media_preview_gallery(state, vec![PreviewItem::Attachment(file)])
}

fn open_media_preview_gallery(state: &mut AppState, gallery: Vec<PreviewItem>) -> Vec<Effect> {
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let Some(first) = gallery.first() else {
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
        text_cache: crate::state::MediaPreviewTextCache::default(),
    };
    state.open_overlay(Overlay::MediaPreview(Box::new(preview)));
    vec![Effect::Media(MediaEffect::LoadPreview {
        generation: state.workspace_generation,
        request_id,
        subdomain,
        has_image_proxy: state.has_image_proxy,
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
                    declared_size: file.size,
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

pub(super) fn emit_download_attachment(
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

pub(super) fn emit_open_url(state: &mut AppState, url: String) -> Vec<Effect> {
    state.set_info(t!("media.opening", name = url.as_str()).into_owned());
    vec![Effect::Media(MediaEffect::OpenUrl(url))]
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
        return emit_open_url(state, url);
    }
    Vec::new()
}

/// Opens the single attachment/link immediately, or opens the item picker when 2+ items exist.
pub(super) fn open_selected_media(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = state.selected_post(in_thread).cloned() else {
        return Vec::new();
    };
    let mut items = extract_openable_items(&post);
    match items.len() {
        0 => {
            state.set_info(t!("media.none_selected").into_owned());
            Vec::new()
        }
        1 => match items.remove(0) {
            OpenableItem::File(file) => emit_download_attachment(state, file.id, file.name, true),
            OpenableItem::Link { url, .. } => emit_open_url(state, url),
        },
        _ => {
            state.open_overlay(Overlay::PostItemsPicker(Box::new(PostItemsPickerState {
                action: PostItemAction::Open,
                items: items.into_iter().map(PostPickerItem::from).collect(),
                selected: 0,
            })));
            Vec::new()
        }
    }
}

/// Saves the single file attachment immediately, or opens the item picker when 2+ files exist.
pub(super) fn save_selected_media(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = state.selected_post(in_thread).cloned() else {
        return Vec::new();
    };
    let files = post_files(&post);
    match files {
        [] => {
            state.set_info(t!("media.no_file_to_save").into_owned());
            Vec::new()
        }
        [file] => emit_download_attachment(state, file.id.clone(), file.name.clone(), false),
        many => {
            state.open_overlay(Overlay::PostItemsPicker(Box::new(PostItemsPickerState {
                action: PostItemAction::Save,
                items: many
                    .iter()
                    .cloned()
                    .map(Box::new)
                    .map(PostPickerItem::File)
                    .collect(),
                selected: 0,
            })));
            Vec::new()
        }
    }
}

fn handle_file_save_error(state: &mut AppState, err: &kerm_chat_core::attachments::FileSaveError) {
    let save_key = match &state.overlay {
        Overlay::ChannelInfo(_) => state
            .keymap
            .channel_info
            .primary_key(crate::keymap::ChatChannelInfoAction::FileSave),
        Overlay::Search(_) => None,
        _ => state
            .keymap
            .messages
            .primary_key(crate::keymap::ChatMessagesAction::SaveMedia),
    };
    state.set_error(crate::i18n::format_file_save_error(
        err,
        save_key.as_deref(),
    ));
}

pub(super) fn reduce_media(state: &mut AppState, action: super::MediaAction) -> Vec<Effect> {
    match action {
        super::MediaAction::ClipboardImageRead { target, result } => {
            super::attach::handle_clipboard_image_read(state, target, result)
        }
        super::MediaAction::Notice { is_error, message } => {
            if is_error {
                state.set_error(message);
            } else {
                state.set_info(message);
            }
            Vec::new()
        }
        super::MediaAction::FileSaveError(err) => {
            handle_file_save_error(state, &err);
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
                preview.text_cache.clear();
            }
            Vec::new()
        }
        super::MediaAction::InlineImageLoaded {
            generation,
            url,
            frame,
        } => {
            inline::handle_inline_image_loaded(state, generation, &url, frame);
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
