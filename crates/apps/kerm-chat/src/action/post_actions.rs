//! Selected-post clipboard actions (copy text/permalink/ID) and mark-unread mutations.

use std::borrow::Cow;

use kerm_chat_api::Subdomain;
use kerm_chat_core::{
    attachments::{CollapsiblePostItem, collect_post_collapsible_items},
    markdown::extract_fenced_code_blocks,
    messages::{post_has_truncatable_voice_transcript, post_voice_transcript_text},
    permalink::build_post_permalink,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, MediaEffect, PostEffect,
    notify::sync_window_title,
    params::{CopyKind, MarkPostUnreadParams, MarkThreadUnreadParams, SetPostPinnedParams},
};
use crate::state::{AppState, Overlay, PostItemAction, PostItemsPickerState, PostPickerItem};

/// Copies the selected post's message text (falling back to voice transcript text, email
/// attachment summary, then webhook attachment summary) to clipboard.
pub(super) fn copy_selected_post_text(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = state.selected_post(in_thread) else {
        return Vec::new();
    };
    let text = if post.message.trim().is_empty() {
        post_voice_transcript_text(post)
            .map(Cow::into_owned)
            .or_else(|| post.fallback_summary())
            .unwrap_or_default()
    } else {
        post.message.clone()
    };
    if text.trim().is_empty() {
        state.set_info(t!("messages.copy_empty").into_owned());
        return Vec::new();
    }
    vec![Effect::Media(MediaEffect::CopyToClipboard {
        text,
        kind: CopyKind::Text,
    })]
}

/// Copies the single fenced code block from the selected post directly, or opens
/// [`Overlay::PostItemsPicker`] when 2+ fenced code blocks are present.
pub(super) fn copy_selected_post_code(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = state.selected_post(in_thread) else {
        return Vec::new();
    };
    let mut blocks = extract_fenced_code_blocks(&post.message);
    match blocks.len() {
        0 => {
            state.set_info(t!("messages.copy_code_empty").into_owned());
            Vec::new()
        }
        1 => vec![Effect::Media(MediaEffect::CopyToClipboard {
            text: blocks.remove(0).content,
            kind: CopyKind::CodeBlock,
        })],
        _ => {
            let items = blocks
                .into_iter()
                .enumerate()
                .map(|(idx, block)| {
                    let preview = block
                        .content
                        .lines()
                        .map(str::trim)
                        .find(|line| !line.is_empty())
                        .unwrap_or_default()
                        .to_owned();
                    PostPickerItem::CodeBlock {
                        index: idx + 1,
                        language: block.language,
                        preview,
                        line_count: block.line_count,
                        content: block.content,
                    }
                })
                .collect();
            state.open_overlay(Overlay::PostItemsPicker(Box::new(PostItemsPickerState {
                action: PostItemAction::CopyCode,
                items,
                selected: 0,
            })));
            Vec::new()
        }
    }
}

/// Toggles expanded/collapsed voice transcript display (for voice posts with a truncatable
/// transcript), toggles a single collapsible embed/inline image directly, or opens
/// [`Overlay::PostItemsPicker`] when 2+ collapsible items exist on the selected post.
pub(super) fn toggle_selected_transcript(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post) = state.selected_post(in_thread) else {
        return Vec::new();
    };
    let post_id = post.id;
    if post_has_truncatable_voice_transcript(post) {
        let stream = if in_thread {
            let Some(thread) = state.thread.as_deref_mut() else {
                return Vec::new();
            };
            &mut thread.stream
        } else {
            &mut state.stream
        };
        stream.toggle_transcript_expanded(post_id);
        stream.pending_ensure_selection_visible.set(true);
        return Vec::new();
    }
    let mut items = collect_post_collapsible_items(post);
    match items.len() {
        0 => Vec::new(),
        1 => toggle_collapsible_item(state, post_id, in_thread, &items.remove(0)),
        _ => {
            let picker_items = items
                .into_iter()
                .map(|item| {
                    let expanded = match &item {
                        CollapsiblePostItem::Embed { .. } => {
                            state.media_collapse.is_embed_expanded(post_id)
                        }
                        CollapsiblePostItem::Image(img) => {
                            state.media_collapse.is_image_expanded(post_id, &img.url)
                        }
                    };
                    PostPickerItem::CollapsibleMedia {
                        post_id,
                        in_thread,
                        item,
                        expanded,
                    }
                })
                .collect();
            state.open_overlay(Overlay::PostItemsPicker(Box::new(PostItemsPickerState {
                action: PostItemAction::ToggleCollapse,
                items: picker_items,
                selected: 0,
            })));
            Vec::new()
        }
    }
}

/// Toggles a single collapsible embed or inline Markdown image on `post_id` and schedules a lazy
/// fetch (or retry) when expanding an inline image.
pub(super) fn toggle_collapsible_item(
    state: &mut AppState,
    post_id: Uuid,
    in_thread: bool,
    item: &CollapsiblePostItem,
) -> Vec<Effect> {
    let effects = match item {
        CollapsiblePostItem::Embed { .. } => {
            state.media_collapse.toggle_embed(post_id);
            Vec::new()
        }
        CollapsiblePostItem::Image(img) => {
            let expanded = state.media_collapse.toggle_image(post_id, &img.url);
            if expanded {
                super::media::schedule_single_inline_image_load(state, &img.url)
                    .into_iter()
                    .collect()
            } else {
                Vec::new()
            }
        }
    };
    state.invalidate_streams();
    if let Some(stream) = state.stream_ref(in_thread) {
        stream.pending_ensure_selection_visible.set(true);
    }
    effects
}

/// Copies the canonical kChat permalink URL of the selected non-ephemeral post to clipboard.
pub(super) fn copy_selected_post_permalink(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some((post_id, _, _)) = selected_non_ephemeral_meta(state, in_thread) else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let Some(text) = build_post_permalink(server.name.as_str(), post_id) else {
        return Vec::new();
    };
    vec![Effect::Media(MediaEffect::CopyToClipboard {
        text,
        kind: CopyKind::Permalink,
    })]
}

/// Copies the UUID string of the selected non-ephemeral post to clipboard.
pub(super) fn copy_selected_post_id(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some((post_id, _, _)) = selected_non_ephemeral_meta(state, in_thread) else {
        return Vec::new();
    };
    vec![Effect::Media(MediaEffect::CopyToClipboard {
        text: post_id.to_string(),
        kind: CopyKind::PostId,
    })]
}

/// Marks the active channel or open thread unread starting from the selected non-ephemeral post.
pub(super) fn mark_selected_post_unread(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some((post_id, channel_id, create_at)) = selected_non_ephemeral_meta(state, in_thread)
    else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let generation = state.workspace_generation;

    if in_thread {
        mark_thread_post_unread(state, generation, subdomain, team_id, post_id)
    } else {
        mark_channel_post_unread(
            state,
            (generation, subdomain, team_id),
            (channel_id, post_id, create_at),
        )
    }
}

fn selected_non_ephemeral_meta(state: &mut AppState, in_thread: bool) -> Option<(Uuid, Uuid, u64)> {
    let post = state.selected_post(in_thread)?;
    if post.is_ephemeral() {
        state.set_info(state.ephemeral_action_unsupported_notice());
        return None;
    }
    Some((post.id, post.channel_id, post.create_at))
}

fn mark_thread_post_unread(
    state: &mut AppState,
    generation: u64,
    subdomain: Subdomain,
    team_id: Uuid,
    post_id: Uuid,
) -> Vec<Effect> {
    let Some(root_post_id) = state.thread.as_deref().map(|t| t.session.root_post_id) else {
        return Vec::new();
    };
    state.mark_thread_unread_local(root_post_id);
    state.set_info(t!("messages.marked_unread").into_owned());
    let mut effects = vec![Effect::Post(PostEffect::MarkThreadUnread(
        MarkThreadUnreadParams {
            generation,
            subdomain,
            team_id,
            thread_id: root_post_id,
            post_id,
        },
    ))];
    if let Some(title) = sync_window_title(state) {
        effects.push(title);
    }
    effects
}

fn mark_channel_post_unread(
    state: &mut AppState,
    (generation, subdomain, team_id): (u64, Subdomain, Uuid),
    (channel_id, post_id, create_at): (Uuid, Uuid, u64),
) -> Vec<Effect> {
    let Some(user_id) = state.me.as_ref().map(|me| me.id) else {
        return Vec::new();
    };
    let prev_unread_divider_at = state.unread_divider_at;
    state.unread_divider_at = Some(create_at.saturating_sub(1));
    state.suppress_channel_read_receipt = true;
    state.last_viewed_post.remove(&channel_id);
    state.stream.bump_revision();
    state.set_info(t!("messages.marked_unread").into_owned());
    vec![Effect::Post(PostEffect::MarkPostUnread(
        MarkPostUnreadParams {
            generation,
            subdomain,
            team_id,
            channel_id,
            user_id,
            post_id,
            prev_unread_divider_at,
        },
    ))]
}

/// Toggles pinned status on the currently selected post in `Messages` or `ThreadMessages`.
///
/// When `show_no_selection_hint` is `true` (e.g. invoked via `/pin` from the composer) and no
/// post is selected, surfaces a localized info notice instead of silently returning.
pub(super) fn toggle_pin_selected_post(
    state: &mut AppState,
    in_thread: bool,
    show_no_selection_hint: bool,
) -> Vec<Effect> {
    let Some(post) = state.selected_post(in_thread) else {
        if show_no_selection_hint {
            let msg = state
                .keymap
                .messages
                .primary_key(crate::keymap::ChatMessagesAction::PinPost)
                .map_or_else(
                    || t!("messages.pin_no_selection_no_key").into_owned(),
                    |key| t!("messages.pin_no_selection", key = key.as_str()).into_owned(),
                );
            state.set_info(msg);
        }
        return Vec::new();
    };
    if post.is_ephemeral() {
        state.set_info(state.ephemeral_action_unsupported_notice());
        return Vec::new();
    }
    let post_id = post.id;
    let next_pinned = !post.is_pinned;
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let (subdomain, generation) = (server.name.clone(), state.workspace_generation);
    let request_id = state.pin_requests.start(post_id, !next_pinned);
    state.set_post_pinned_local(post_id, next_pinned);
    let msg = if next_pinned {
        t!("messages.post_pinned")
    } else {
        t!("messages.post_unpinned")
    };
    state.set_info(msg.into_owned());
    vec![Effect::Post(PostEffect::SetPostPinned(
        SetPostPinnedParams {
            generation,
            request_id,
            subdomain,
            post_id,
            pinned: next_pinned,
        },
    ))]
}
