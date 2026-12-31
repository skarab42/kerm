//! Lazy inline Markdown image fetch scheduling and decoded-frame cache updates.

use std::collections::HashSet;

use kerm_chat_core::attachments::{MAX_INLINE_IMAGE_CACHE_ENTRIES, extract_markdown_images};
use kerm_tui::RgbaFrame;

use crate::{
    action::{Effect, MediaEffect},
    state::AppState,
};

/// Scans the active channel stream and open thread (newest posts first) for expanded inline
/// Markdown images that are not yet cached, scheduling bounded `LoadInlineImage` effects.
///
/// Skips fetching in `NO_COLOR` monochrome mode since RGB half-blocks are not rendered.
pub(in crate::action) fn schedule_inline_image_loads(state: &mut AppState) -> Vec<Effect> {
    if state.theme.monochrome {
        return Vec::new();
    }
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let generation = state.workspace_generation;
    let has_image_proxy = state.has_image_proxy;

    let mut candidate_urls = Vec::new();
    let mut seen = HashSet::new();

    for post in state.stream.buffer.posts.iter().rev() {
        collect_expanded_image_urls(state, post, &mut seen, &mut candidate_urls);
        if candidate_urls.len() >= MAX_INLINE_IMAGE_CACHE_ENTRIES {
            break;
        }
    }
    if candidate_urls.len() < MAX_INLINE_IMAGE_CACHE_ENTRIES
        && let Some(thread) = state.thread.as_deref()
    {
        for post in thread.stream.buffer.posts.iter().rev() {
            collect_expanded_image_urls(state, post, &mut seen, &mut candidate_urls);
            if candidate_urls.len() >= MAX_INLINE_IMAGE_CACHE_ENTRIES {
                break;
            }
        }
    }

    let mut effects = Vec::new();
    for url in candidate_urls {
        if state.inline_images.begin_load(&url) {
            effects.push(Effect::Media(MediaEffect::LoadInlineImage {
                generation,
                subdomain: subdomain.clone(),
                has_image_proxy,
                url,
            }));
        }
    }
    effects
}

fn collect_expanded_image_urls(
    state: &AppState,
    post: &kerm_chat_api::models::post::Post,
    seen: &mut HashSet<String>,
    out: &mut Vec<String>,
) {
    for img in extract_markdown_images(post) {
        if out.len() >= MAX_INLINE_IMAGE_CACHE_ENTRIES {
            break;
        }
        if state.media_collapse.is_image_expanded(post.id, &img.url) && seen.insert(img.url.clone())
        {
            out.push(img.url);
        }
    }
}

/// Schedules a lazy fetch (or retries a previously failed fetch) for a single inline image URL
/// explicitly expanded by the user.
pub(in crate::action) fn schedule_single_inline_image_load(
    state: &mut AppState,
    url: &str,
) -> Option<Effect> {
    if state.theme.monochrome {
        return None;
    }
    let subdomain = state.active_server()?.name.clone();
    let should_load =
        state.inline_images.retry_if_failed(url) || state.inline_images.begin_load(url);
    if !should_load {
        state.inline_images.touch(url);
        return None;
    }
    Some(Effect::Media(MediaEffect::LoadInlineImage {
        generation: state.workspace_generation,
        subdomain,
        has_image_proxy: state.has_image_proxy,
        url: url.to_owned(),
    }))
}

/// Applies a completed inline image decode result if `generation` matches the active workspace.
pub(super) fn handle_inline_image_loaded(
    state: &mut AppState,
    generation: u64,
    url: &str,
    frame: Option<RgbaFrame>,
) {
    if generation != state.workspace_generation {
        return;
    }
    match frame {
        Some(rgba) => state.inline_images.mark_loaded(url, rgba),
        None => state.inline_images.mark_failed(url),
    }
    state.invalidate_streams();
}
