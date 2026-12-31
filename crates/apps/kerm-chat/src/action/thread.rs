//! Thread panel actions: opening threads, pagination, and reply lifecycle.

mod input;

pub(super) use input::{handle_thread_messages_dismiss, handle_thread_messages_key};
use uuid::Uuid;

use super::{
    Effect, PostEffect, QueryEffect, ReplyOrigin, SentPost, ThreadAction,
    drafts::{clear_sent_draft_if_unchanged, sync_thread_draft},
    params::{MarkThreadReadParams, ThreadLoadParams},
};
use crate::state::{AppState, LoadedThreadPage, Screen};

/// Reduces thread loading and reply result actions.
pub(super) fn reduce_thread(state: &mut AppState, action: ThreadAction) -> Vec<Effect> {
    match action {
        ThreadAction::Loaded(page) => handle_thread_loaded(state, *page),
        ThreadAction::LoadFailed {
            generation,
            channel_id,
            root_post_id,
            request_id,
            is_older_page,
            message,
        } => {
            handle_thread_load_failed(
                state,
                ThreadLoadFailure {
                    generation,
                    channel_id,
                    root_post_id,
                    request_id,
                    is_older_page,
                    message,
                },
            );
            Vec::new()
        }
        ThreadAction::ReplySent { origin, sent } => handle_thread_reply_sent(state, &origin, *sent),
        ThreadAction::ReplyFailed {
            generation,
            channel_id,
            root_post_id,
            message,
        } => {
            handle_thread_reply_failed(
                state,
                ThreadReplyFailure {
                    generation,
                    channel_id,
                    root_post_id,
                    message,
                },
            );
            Vec::new()
        }
        ThreadAction::ListLoaded { .. }
        | ThreadAction::ListLoadFailed { .. }
        | ThreadAction::MutationFailed { .. } => {
            super::threads_view::reduce_threads_list_action(state, action)
        }
    }
}

/// Opens the thread for the currently selected post in `Messages` and focuses `ThreadComposer`.
pub(super) fn open_selected_post_thread(state: &mut AppState) -> Vec<Effect> {
    let Some(channel_id) = state.active_channel_id else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let Some(post) = state.stream.selected_post().cloned() else {
        return Vec::new();
    };
    if post.is_ephemeral() {
        state.set_info(state.ephemeral_action_unsupported_notice());
        return Vec::new();
    }

    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    let root_post_id = post.id;
    let mut effects = sync_thread_draft(state);
    let request_id = state.open_thread(channel_id, post);

    effects.push(Effect::Query(QueryEffect::LoadPostThread(
        ThreadLoadParams {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            from_post: None,
            request_id,
            coalesce: false,
        },
    )));
    effects.extend(super::media::schedule_inline_image_loads(state));
    effects
}

/// Applies loaded thread replies, continues pending jump pagination, and marks the thread read.
pub(super) fn handle_thread_loaded(state: &mut AppState, page: LoadedThreadPage) -> Vec<Effect> {
    let root_post_id = page.root_post_id;
    let is_older = page.is_older_page;
    if !state.apply_thread_posts(page) {
        return Vec::new();
    }
    let mut effects = maybe_paginate_pending_thread_select(state);
    effects.extend(super::media::schedule_inline_image_loads(state));
    if is_older || state.is_thread_previewing() {
        return effects;
    }
    if state.mark_thread_read_local(root_post_id)
        && let Some(title) = super::notify::sync_window_title(state)
    {
        effects.push(title);
    }
    let Some(thread) = state.thread.as_deref_mut() else {
        return effects;
    };
    if thread.session.root_post_id != root_post_id {
        return effects;
    }
    let Some(timestamp_ms) = thread
        .session
        .next_mark_read_timestamp(&thread.stream.buffer)
    else {
        return effects;
    };
    if let Some(server) = state.active_server() {
        effects.push(Effect::Post(PostEffect::MarkThreadRead(
            MarkThreadReadParams {
                generation: state.workspace_generation,
                subdomain: server.name.clone(),
                team_id: server.effective_team_id(),
                thread_id: root_post_id,
                timestamp_ms,
                surface_errors: false,
            },
        )));
    }
    effects
}

/// Fenced failure payload for [`handle_thread_load_failed`].
pub(super) struct ThreadLoadFailure {
    pub(super) generation: u64,
    pub(super) channel_id: Uuid,
    pub(super) root_post_id: Uuid,
    pub(super) request_id: u64,
    pub(super) is_older_page: bool,
    pub(super) message: String,
}

/// Rolls back thread loading/pagination state when the matching thread request fails.
pub(super) fn handle_thread_load_failed(state: &mut AppState, failure: ThreadLoadFailure) {
    if failure.generation != state.workspace_generation {
        return;
    }
    let Some(thread) = state.thread.as_deref_mut() else {
        return;
    };
    if !thread.session.matches_request(
        failure.channel_id,
        failure.root_post_id,
        failure.request_id,
        failure.is_older_page,
    ) {
        return;
    }
    let was_loading = thread.session.loading;
    if thread.session.apply_load_failed(failure.is_older_page) || was_loading {
        thread.stream.bump_revision();
    }
    state.set_error(failure.message);
}

/// Fenced failure payload for [`handle_thread_reply_failed`].
pub(super) struct ThreadReplyFailure {
    pub(super) generation: u64,
    pub(super) channel_id: Uuid,
    pub(super) root_post_id: Uuid,
    pub(super) message: String,
}

fn matches_reply_origin(state: &AppState, origin: &ReplyOrigin) -> bool {
    matches!(state.screen, Screen::Chat)
        && state
            .active_server()
            .is_some_and(|s| s.name == origin.subdomain)
        && state
            .me
            .as_ref()
            .is_some_and(|m| m.id == origin.sender_user_id)
}

/// Inserts a freshly sent reply into the open thread, clears its submission and draft,
/// and marks the thread as read.
pub(super) fn handle_thread_reply_sent(
    state: &mut AppState,
    origin: &ReplyOrigin,
    sent: SentPost,
) -> Vec<Effect> {
    if !matches_reply_origin(state, origin) {
        return Vec::new();
    }
    let channel_id = sent.post.channel_id;
    let root_id = sent.post.root_id.unwrap_or(sent.post.id);
    let timestamp_ms = sent.post.create_at;
    let sent_message = sent.post.message.clone();
    if origin.generation == state.workspace_generation {
        clear_sent_thread_submission(state, channel_id, root_id);
    }
    let mut effects = clear_sent_draft_if_unchanged(
        state,
        channel_id,
        Some(root_id),
        &sent.draft_policy,
        &sent_message,
    );
    state.upsert_thread_reply(sent.post);
    effects.extend(super::media::schedule_inline_image_loads(state));
    if timestamp_ms != 0
        && let Some((subdomain, team_id)) = state
            .active_server()
            .map(|s| (s.name.clone(), s.effective_team_id()))
    {
        if let Some(thread) = state.thread.as_deref_mut()
            && thread.session.channel_id == channel_id
            && thread.session.root_post_id == root_id
        {
            thread.session.record_marked_read(timestamp_ms);
        }
        effects.push(Effect::Post(PostEffect::MarkThreadRead(
            MarkThreadReadParams {
                generation: state.workspace_generation,
                subdomain,
                team_id,
                thread_id: root_id,
                timestamp_ms,
                surface_errors: false,
            },
        )));
    }
    effects
}

/// Releases the in-flight guard for a failed thread reply and surfaces the error banner,
/// leaving composer text, pending attachments, and any saved draft intact for retry.
pub(super) fn handle_thread_reply_failed(state: &mut AppState, failure: ThreadReplyFailure) {
    if failure.generation != state.workspace_generation {
        return;
    }
    let matches_open_thread = state.thread.as_deref_mut().is_some_and(|thread| {
        if thread.session.channel_id == failure.channel_id
            && thread.session.root_post_id == failure.root_post_id
        {
            thread.session.in_flight_reply = None;
            true
        } else {
            false
        }
    });
    if state.active_channel_id == Some(failure.channel_id) || matches_open_thread {
        state.set_error(failure.message);
    }
}

fn clear_sent_thread_submission(state: &mut AppState, channel_id: Uuid, root_id: Uuid) {
    state.threads_view.inbox.mark_followed(root_id);
    let editing_in_thread = state.is_editing_in(true);
    let Some(thread) = state.thread.as_deref_mut() else {
        return;
    };
    if thread.session.channel_id != channel_id || thread.session.root_post_id != root_id {
        return;
    }
    let Some(sent) = thread.session.in_flight_reply.take() else {
        return;
    };
    if thread.session.pending_attachments == sent.attachments {
        thread.session.pending_attachments.clear();
    }
    if !editing_in_thread && thread.composer.lines().join("\n").trim() == sent.message {
        state.clear_thread_composer();
    }
}

/// Triggers upward pagination (`fromPost` + `direction=up`) when scrolled near the top of a thread.
pub(super) fn maybe_prefetch_older_thread_posts(state: &mut AppState) -> Vec<Effect> {
    if !state
        .thread
        .as_deref()
        .is_some_and(|t| t.stream.should_prefetch_older(t.session.pagination))
    {
        return Vec::new();
    }
    request_older_thread_page(state)
}

/// Continues upward pagination while a jump-to-reply target has not yet been loaded.
pub(super) fn maybe_paginate_pending_thread_select(state: &mut AppState) -> Vec<Effect> {
    let Some(thread) = state.thread.as_deref_mut() else {
        return Vec::new();
    };
    if !thread.session.advance_pending_select_page() {
        return Vec::new();
    }
    request_older_thread_page(state)
}

fn request_older_thread_page(state: &mut AppState) -> Vec<Effect> {
    let Some((channel_id, root_post_id)) = state
        .thread
        .as_deref()
        .filter(|t| t.session.oldest_reply_id.is_some())
        .map(|t| (t.session.channel_id, t.session.root_post_id))
    else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let (subdomain, generation, request_id) = (
        server.name.clone(),
        state.workspace_generation,
        state.next_thread_request_id(),
    );
    let Some(from_post) = state.thread.as_deref_mut().and_then(|thread| {
        let cursor = thread.session.begin_older_page(request_id)?;
        thread.stream.bump_revision();
        Some(cursor)
    }) else {
        return Vec::new();
    };
    vec![Effect::Query(QueryEffect::LoadPostThread(
        ThreadLoadParams {
            generation,
            subdomain,
            channel_id,
            root_post_id,
            from_post: Some(from_post),
            request_id,
            coalesce: false,
        },
    ))]
}
