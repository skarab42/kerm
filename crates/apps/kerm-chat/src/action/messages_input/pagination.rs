//! Channel message stream pagination prefetch, live-tail jump, and paged load failure handling.

use kerm_chat_api::PostPageCursor;
use tracing::info;
use uuid::Uuid;

use crate::{
    action::{
        Effect, QueryEffect,
        params::{NewerPostsParams, OlderPostsParams, PostLoadParams},
        workspace::maybe_emit_read_receipt,
    },
    state::{AppState, LoadStatus, MAX_CHANNEL_POSTS_BUFFER, PaginationState},
};

pub(in crate::action) fn maybe_prefetch_older_posts(state: &mut AppState) -> Vec<Effect> {
    if state.stream.buffer.posts.len() >= MAX_CHANNEL_POSTS_BUFFER
        || !state.stream.should_prefetch_older(state.pagination)
    {
        return Vec::new();
    }
    let (Some(before), Some(channel_id), Some(server)) = (
        state.oldest_post_id,
        state.active_channel_id,
        state.active_server(),
    ) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let distance_from_top = state.stream.distance_from_top();
    state.pagination = PaginationState::Loading;
    state.stream.bump_revision();
    let request_id = state.next_older_posts_request_id();
    info!(
        before = %before,
        distance_from_top,
        buffered = state.stream.buffer.posts.len(),
        "prefetching older posts"
    );

    vec![Effect::Query(QueryEffect::LoadOlderPosts(
        OlderPostsParams {
            generation: state.workspace_generation,
            subdomain,
            channel_id,
            before,
            request_id,
        },
    ))]
}

/// Prefetches newer posts when scrolling down in a detached `around` window, or emits a read receipt.
pub(in crate::action) fn after_scroll_down(state: &mut AppState) -> Vec<Effect> {
    if state.is_detached_from_live_tail() {
        maybe_prefetch_newer_posts(state)
    } else {
        maybe_emit_read_receipt(state)
    }
}

pub(in crate::action) fn maybe_prefetch_newer_posts(state: &mut AppState) -> Vec<Effect> {
    if !state.stream.should_prefetch_newer(state.newer_pagination) {
        return Vec::new();
    }
    let (Some(after), Some(channel_id), Some(server)) = (
        state.newest_post_id,
        state.active_channel_id,
        state.active_server(),
    ) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    state.newer_pagination = PaginationState::Loading;
    state.stream.bump_revision();
    let request_id = state.next_newer_posts_request_id();
    info!(
        after = %after,
        scroll_from_bottom = state.stream.scroll_from_bottom.get(),
        buffered = state.stream.buffer.posts.len(),
        "prefetching newer posts"
    );

    vec![Effect::Query(QueryEffect::LoadNewerPosts(
        NewerPostsParams {
            generation: state.workspace_generation,
            subdomain,
            channel_id,
            after,
            request_id,
        },
    ))]
}

pub(in crate::action) fn jump_to_live_bottom(state: &mut AppState) -> Vec<Effect> {
    if !state.is_detached_from_live_tail() {
        state.stream.scroll_to_bottom();
        return maybe_emit_read_receipt(state);
    }
    let (Some(channel_id), Some(server)) = (state.active_channel_id, state.active_server()) else {
        state.stream.scroll_to_bottom();
        return Vec::new();
    };
    let subdomain = server.name.clone();
    state.stream.reset();
    state.oldest_post_id = None;
    state.newest_post_id = None;
    state.pagination = PaginationState::Exhausted;
    state.newer_pagination = PaginationState::Exhausted;
    state.pending_jump_post_id = None;
    state.next_older_posts_request_id();
    state.next_newer_posts_request_id();
    state.load_status = LoadStatus::LoadingMessages;
    let request_id = state.next_posts_request_id();

    vec![Effect::Query(QueryEffect::LoadChannelPosts(
        PostLoadParams {
            generation: state.workspace_generation,
            subdomain,
            channel_id,
            cursor: PostPageCursor::Latest,
            request_id,
            reset_scroll: true,
        },
    ))]
}

pub(in crate::action) fn handle_paged_posts_failed(
    state: &mut AppState,
    channel_id: Uuid,
    request_id: u64,
    message: String,
    is_newer: bool,
) -> Vec<Effect> {
    let expected = if is_newer {
        state.newer_posts_request_id
    } else {
        state.older_posts_request_id
    };
    if state.active_channel_id == Some(channel_id) && expected == request_id {
        let slot = if is_newer {
            &mut state.newer_pagination
        } else {
            &mut state.pagination
        };
        *slot = PaginationState::HasMore;
        state.stream.bump_revision();
        state.set_error(message);
    }
    Vec::new()
}
