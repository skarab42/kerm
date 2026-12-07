//! Message media actions: open attachment/link (`o`) and save attachment to Downloads (`s`).

use kchat_api::models::post::Post;
use rust_i18n::t;

use super::Effect;
use crate::{
    attachments::{extract_post_url, first_post_file},
    state::AppState,
};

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
