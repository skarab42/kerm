//! Message media actions: preview (`v`), open attachment/link (`o`), and save (`s`).

use crossterm::event::{KeyCode, KeyEvent};
use kerm_chat_api::models::post::Post;
use rust_i18n::t;

use super::Effect;
use crate::{
    attachments::{
        extract_embed_thumbnail, extract_post_url, first_post_file, format_byte_size,
        is_image_file, is_text_file,
    },
    state::{AppState, MediaPreviewContent, MediaPreviewState, Overlay, PreviewSource},
};

/// Opens the centered in-TUI media preview modal (`v`) for the selected post's attachment
/// (image, GIF, text/Markdown) or `OpenGraph` thumbnail.
pub(super) fn preview_selected_media(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = selected_post(state, in_thread).cloned() else {
        return Vec::new();
    };
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    if let Some(file) = first_post_file(&post)
        && (is_image_file(file) || is_text_file(file))
    {
        return open_file_preview(state, subdomain, file);
    }
    if let Some((title, img_url, page_url)) = extract_embed_thumbnail(&post) {
        return open_embed_preview(state, subdomain, title, img_url, page_url);
    }
    state.set_info(t!("media.preview_none").into_owned());
    Vec::new()
}

fn open_file_preview(
    state: &mut AppState,
    subdomain: kerm_chat_api::Subdomain,
    file: &kerm_chat_api::models::post::FileInfo,
) -> Vec<Effect> {
    let request_id = state.next_preview_request_id();
    let is_text = !is_image_file(file);
    let is_markdown = std::path::Path::new(&file.name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
    let preview = MediaPreviewState {
        request_id,
        title: file.name.clone(),
        subtitle: file.size.map_or_default(format_byte_size),
        content: MediaPreviewContent::Loading,
        open_file: Some((file.id.clone(), file.name.clone())),
        open_url: None,
    };
    state.overlay = Overlay::MediaPreview(Box::new(preview));
    state.sync_composer_focus();
    vec![Effect::LoadMediaPreview {
        generation: state.workspace_generation,
        request_id,
        subdomain,
        source: PreviewSource::Attachment {
            file_id: file.id.clone(),
            filename: file.name.clone(),
            is_text,
            is_markdown,
        },
    }]
}

fn open_embed_preview(
    state: &mut AppState,
    subdomain: kerm_chat_api::Subdomain,
    title: String,
    img_url: String,
    page_url: Option<String>,
) -> Vec<Effect> {
    let request_id = state.next_preview_request_id();
    let preview = MediaPreviewState {
        request_id,
        title,
        subtitle: page_url.clone().unwrap_or_else(|| img_url.clone()),
        content: MediaPreviewContent::Loading,
        open_file: None,
        open_url: page_url.or_else(|| Some(img_url.clone())),
    };
    state.overlay = Overlay::MediaPreview(Box::new(preview));
    state.sync_composer_focus();
    vec![Effect::LoadMediaPreview {
        generation: state.workspace_generation,
        request_id,
        subdomain,
        source: PreviewSource::ExternalImage { url: img_url },
    }]
}

/// Handles keyboard input inside the centered media preview modal (`v`).
pub(super) fn handle_media_preview_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q' | 'v') => {
            state.overlay = Overlay::None;
            state.sync_composer_focus();
            Vec::new()
        }
        KeyCode::Up | KeyCode::Char('k') => {
            scroll_media_preview(state, -1);
            Vec::new()
        }
        KeyCode::Down | KeyCode::Char('j') => {
            scroll_media_preview(state, 1);
            Vec::new()
        }
        KeyCode::PageUp => {
            scroll_media_preview(state, -10);
            Vec::new()
        }
        KeyCode::PageDown => {
            scroll_media_preview(state, 10);
            Vec::new()
        }
        KeyCode::Char('o') => trigger_preview_open(state, true),
        KeyCode::Char('s') => trigger_preview_open(state, false),
        _ => Vec::new(),
    }
}

pub(super) fn scroll_media_preview(state: &mut AppState, delta: i16) {
    let max_scroll = state.layout.get().preview_text_max_scroll;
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

fn trigger_preview_open(state: &mut AppState, open_after: bool) -> Vec<Effect> {
    let Overlay::MediaPreview(preview) = &state.overlay else {
        return Vec::new();
    };
    let open_file = preview.open_file.clone();
    let open_url = preview.open_url.clone();
    if let Some((file_id, filename)) = open_file {
        let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
            return Vec::new();
        };
        let key = if open_after {
            "media.opening"
        } else {
            "media.saving"
        };
        state.set_info(t!(key, name = filename.as_str()).into_owned());
        return vec![Effect::DownloadAttachment {
            generation: state.workspace_generation,
            subdomain,
            file_id,
            filename,
            open_after,
        }];
    }
    if open_after && let Some(url) = open_url {
        state.set_info(t!("media.opening", name = url.as_str()).into_owned());
        return vec![Effect::OpenUrl(url)];
    }
    Vec::new()
}

/// Opens the first attachment (via authenticated download) or HTTP link on the selected post.
pub(super) fn open_selected_media(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = selected_post(state, in_thread).cloned() else {
        return Vec::new();
    };
    if let Some(file) = first_post_file(&post) {
        let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
            return Vec::new();
        };
        let filename = file.name.clone();
        let file_id = file.id.clone();
        state.set_info(t!("media.opening", name = filename.as_str()).into_owned());
        return vec![Effect::DownloadAttachment {
            generation: state.workspace_generation,
            subdomain,
            file_id,
            filename,
            open_after: true,
        }];
    }
    if let Some(url) = extract_post_url(&post) {
        state.set_info(t!("media.opening", name = url.as_str()).into_owned());
        return vec![Effect::OpenUrl(url)];
    }
    state.set_info(t!("media.none_selected").into_owned());
    Vec::new()
}

/// Downloads the first file attachment on the selected post into the user's Downloads folder.
pub(super) fn save_selected_media(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = selected_post(state, in_thread).cloned() else {
        return Vec::new();
    };
    let Some(file) = first_post_file(&post) else {
        state.set_info(t!("media.no_file_to_save").into_owned());
        return Vec::new();
    };
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let filename = file.name.clone();
    let file_id = file.id.clone();
    state.set_info(t!("media.saving", name = filename.as_str()).into_owned());
    vec![Effect::DownloadAttachment {
        generation: state.workspace_generation,
        subdomain,
        file_id,
        filename,
        open_after: false,
    }]
}

fn selected_post(state: &AppState, in_thread: bool) -> Option<&Post> {
    if in_thread {
        state.thread.as_deref().and_then(|t| {
            t.stream
                .selected_post_id
                .and_then(|id| t.stream.posts.iter().find(|p| p.id == id))
        })
    } else {
        state
            .selected_post_id
            .and_then(|id| state.posts.iter().find(|p| p.id == id))
    }
}
