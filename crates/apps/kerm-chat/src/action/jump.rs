//! In-app jump-to-post navigation for same-workspace kChat permalink embeds.

use kerm_chat_api::{
    PostPageCursor,
    models::{
        channel::ChannelType,
        post::{PermalinkEmbed, Post},
    },
};
use kerm_chat_core::attachments::{PermalinkTarget, extract_permalink_targets};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Effect, QueryEffect, SessionEffect,
    drafts::{close_thread_with_draft_sync, flush_active_drafts, sync_thread_draft},
    params::{PostLoadParams, ThreadLoadParams},
    thread::maybe_paginate_pending_thread_select,
};
use crate::state::{
    AppState, FocusPane, LoadStatus, MainView, Overlay, PaginationState, PostItemAction,
    PostItemsPickerState, PostPickerItem,
};

/// Collects all same-workspace permalink targets on `post`, upgrading any unembedded `/pl/<uuid>`
/// target to a [`PermalinkTarget::Embed`] when the referenced post is already cached locally.
pub(super) fn collect_permalink_targets(state: &AppState, post: &Post) -> Vec<PermalinkTarget> {
    let subdomain = state.active_server().map_or("", |s| s.name.as_str());
    extract_permalink_targets(post, subdomain)
        .into_iter()
        .map(|target| match target {
            PermalinkTarget::PostId { post_id, url } => find_local_post(state, post_id)
                .map_or(PermalinkTarget::PostId { post_id, url }, |local| {
                    PermalinkTarget::Embed(Box::new(local_post_to_embed(state, local)))
                }),
            embed @ PermalinkTarget::Embed(_) => embed,
        })
        .collect()
}

fn find_local_post(state: &AppState, post_id: Uuid) -> Option<&Post> {
    let thread_posts = state
        .thread
        .as_deref()
        .map_or(&[][..], |t| &t.stream.buffer.posts);
    state
        .stream
        .buffer
        .posts
        .iter()
        .chain(thread_posts)
        .find(|p| p.id == post_id)
}

fn local_post_to_embed(state: &AppState, post: &Post) -> PermalinkEmbed {
    let channel_type = state
        .channels
        .iter()
        .find(|ch| ch.id == post.channel_id)
        .map(|ch| {
            match ch.kind {
                ChannelType::Public => "O",
                ChannelType::Private => "P",
                ChannelType::Direct => "D",
                ChannelType::Group => "G",
            }
            .to_owned()
        });
    PermalinkEmbed {
        post_id: post.id,
        team_name: state.active_server().map(|s| s.name.as_str().to_owned()),
        channel_id: Some(post.channel_id),
        channel_display_name: state.channel_display_label(post.channel_id),
        channel_type,
        post: post.clone(),
    }
}

/// Jumps immediately when the selected post has one permalink target, or opens the picker for 2+.
pub(super) fn jump_to_selected_permalink(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let targets = state
        .selected_post(in_thread)
        .map_or_default(|post| collect_permalink_targets(state, post));
    match targets.as_slice() {
        [] => Vec::new(),
        [single] => jump_to_permalink_target(state, single),
        _ => {
            state.open_overlay(Overlay::PostItemsPicker(Box::new(PostItemsPickerState {
                action: PostItemAction::JumpPermalink,
                items: targets.into_iter().map(PostPickerItem::Permalink).collect(),
                selected: 0,
            })));
            Vec::new()
        }
    }
}

/// Jumps in-app to `target`, emitting [`QueryEffect::LoadPostForJump`] for unembedded post IDs.
pub(super) fn jump_to_permalink_target(
    state: &mut AppState,
    target: &PermalinkTarget,
) -> Vec<Effect> {
    match target {
        PermalinkTarget::Embed(embed) => {
            let channel_id = embed.channel_id.unwrap_or(embed.post.channel_id);
            jump_to_resolved_post(state, channel_id, &embed.post)
        }
        PermalinkTarget::PostId { post_id, .. } => {
            let Some(server) = state.active_server() else {
                return Vec::new();
            };
            vec![Effect::Query(QueryEffect::LoadPostForJump {
                generation: state.workspace_generation,
                subdomain: server.name.clone(),
                post_id: *post_id,
            })]
        }
    }
}

/// Completes a deferred permalink jump once [`QueryEffect::LoadPostForJump`] resolves.
pub(super) fn apply_post_for_jump_loaded(
    state: &mut AppState,
    generation: u64,
    result: Result<Box<Post>, String>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let post = match result {
        Ok(post) => post,
        Err(message) => {
            state.set_error(message);
            return Vec::new();
        }
    };
    jump_to_resolved_post(state, post.channel_id, &post)
}

fn jump_to_resolved_post(state: &mut AppState, channel_id: Uuid, post: &Post) -> Vec<Effect> {
    if post.delete_at.is_some_and(|ts| ts > 0) {
        state.set_info(t!("messages.jump_post_deleted").into_owned());
        return Vec::new();
    }
    if !state.channels.iter().any(|ch| ch.id == channel_id) {
        state.set_error(t!("messages.jump_channel_unavailable").into_owned());
        return Vec::new();
    }
    jump_to_post(state, channel_id, post.id, post.root_id)
}

/// Navigates to `(channel_id, post_id)`, opening the parent thread panel when `root_id` is set.
pub(super) fn jump_to_post(
    state: &mut AppState,
    channel_id: Uuid,
    post_id: Uuid,
    root_id: Option<Uuid>,
) -> Vec<Effect> {
    if let Some(root) = root_id {
        let mut effects = navigate_channel_to_post(state, channel_id, root);
        effects.extend(open_thread_at_reply(state, channel_id, root, post_id));
        return effects;
    }

    let mut effects = close_thread_with_draft_sync(state);
    effects.extend(navigate_channel_to_post(state, channel_id, post_id));
    state.focus = FocusPane::Messages;
    state.sync_composer_focus();
    effects
}

fn navigate_channel_to_post(
    state: &mut AppState,
    channel_id: Uuid,
    target_post_id: Uuid,
) -> Vec<Effect> {
    let was_threads_view = state.main_view == MainView::Threads;
    state.main_view = MainView::Channel;
    if state.active_channel_id == Some(channel_id)
        && state
            .stream
            .buffer
            .posts
            .iter()
            .any(|p| p.id == target_post_id)
    {
        return select_loaded_channel_post(state, channel_id, target_post_id, was_threads_view);
    }

    let mut effects = flush_active_drafts(state);
    let selection = state.select_channel_by_id(channel_id);
    if let Some(saved) = selection.collapsed_sections_to_save {
        effects.push(Effect::Session(SessionEffect::SaveCollapsedSections(saved)));
    }

    let Some(server) = state.active_server() else {
        return effects;
    };
    let subdomain = server.name.clone();
    let generation = state.workspace_generation;

    state.active_channel_id = Some(channel_id);
    state.reset_active_channel_state();
    state.capture_unread_divider(channel_id);
    state.load_status = LoadStatus::LoadingMessages;
    state.clear_banner();
    state.sync_composer_placeholder();
    state.restore_channel_draft(channel_id);
    state.pending_jump_post_id = Some(target_post_id);
    let request_id = state.next_posts_request_id();

    effects.push(Effect::Session(SessionEffect::WatchChannel {
        subdomain: subdomain.clone(),
        channel_id,
    }));
    effects.push(Effect::Query(QueryEffect::LoadChannelPosts(
        PostLoadParams {
            generation,
            subdomain,
            channel_id,
            cursor: PostPageCursor::Around(target_post_id),
            request_id,
            reset_scroll: true,
        },
    )));
    effects
}

fn select_loaded_channel_post(
    state: &mut AppState,
    channel_id: Uuid,
    target_post_id: Uuid,
    sync_sidebar: bool,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    if sync_sidebar {
        if let Some(saved) = state
            .select_channel_by_id(channel_id)
            .collapsed_sections_to_save
        {
            effects.push(Effect::Session(SessionEffect::SaveCollapsedSections(saved)));
        }
        effects.extend(super::workspace::maybe_emit_read_receipt(state));
    }
    state.stream.selected_post_id = Some(target_post_id);
    state.stream.pending_scroll_to_selected.set(true);
    state.ensure_selected_post_visible();
    state.stream.bump_revision();
    effects
}

fn select_or_paginate_open_thread(
    state: &mut AppState,
    channel_id: Uuid,
    root_post_id: Uuid,
    reply_post_id: Uuid,
) -> Option<Vec<Effect>> {
    let thread = state.thread.as_deref_mut()?;
    if thread.channel_id != channel_id || thread.root_post_id != root_post_id {
        return None;
    }
    let already_loaded = thread
        .stream
        .buffer
        .posts
        .iter()
        .any(|p| p.id == reply_post_id);
    let can_wait_or_paginate = thread.loading || thread.pagination != PaginationState::Exhausted;
    if !already_loaded && !can_wait_or_paginate {
        return None;
    }
    if already_loaded {
        thread.pending_select_post_id = None;
        thread.pending_select_pages = 0;
        thread.stream.selected_post_id = Some(reply_post_id);
        thread.stream.pending_scroll_to_selected.set(true);
        thread.stream.bump_revision();
    } else {
        thread.pending_select_post_id = Some(reply_post_id);
        thread.pending_select_pages = 0;
    }
    state.focus = FocusPane::ThreadMessages;
    state.sync_composer_focus();
    Some(if already_loaded {
        Vec::new()
    } else {
        maybe_paginate_pending_thread_select(state)
    })
}

fn open_thread_at_reply(
    state: &mut AppState,
    channel_id: Uuid,
    root_post_id: Uuid,
    reply_post_id: Uuid,
) -> Vec<Effect> {
    if let Some(effects) =
        select_or_paginate_open_thread(state, channel_id, root_post_id, reply_post_id)
    {
        return effects;
    }
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    let root_post = state
        .stream
        .buffer
        .posts
        .iter()
        .find(|p| p.id == root_post_id)
        .cloned()
        .unwrap_or_else(|| placeholder_root_post(channel_id, root_post_id));

    let mut effects = sync_thread_draft(state);
    let request_id = state.open_thread(channel_id, root_post);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.pending_select_post_id = Some(reply_post_id);
    }
    state.focus = FocusPane::ThreadMessages;
    state.sync_composer_focus();

    effects.push(Effect::Query(QueryEffect::LoadPostThread(
        ThreadLoadParams {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            from_post: None,
            request_id,
        },
    )));
    effects
}

const fn placeholder_root_post(channel_id: Uuid, root_post_id: Uuid) -> Post {
    Post {
        id: root_post_id,
        channel_id,
        user_id: Uuid::nil(),
        root_id: None,
        message: String::new(),
        kind: None,
        create_at: 0,
        update_at: None,
        edit_at: None,
        delete_at: None,
        is_pinned: false,
        reply_count: 0,
        last_reply_at: None,
        file_ids: Vec::new(),
        props: std::collections::BTreeMap::new(),
        metadata: None,
    }
}
