//! Thread read/unread/unfollow mutation actions for the dedicated Threads view.

use kerm_chat_core::{
    permalink::build_post_permalink,
    threads_view::{thread_is_unread, thread_read_timestamp_ms},
};
use rust_i18n::t;

use crate::{
    action::{
        Effect, MediaEffect, PostEffect, QueryEffect,
        drafts::close_thread_with_draft_sync,
        notify::sync_window_title,
        params::{
            CopyKind, MarkThreadReadParams, MarkThreadUnreadParams, SetThreadFollowingParams,
        },
    },
    state::AppState,
};

fn selected_thread_target(
    state: &AppState,
) -> Option<(
    kerm_chat_api::models::thread::ThreadSummary,
    kerm_chat_api::Subdomain,
    uuid::Uuid,
)> {
    let summary = state.threads_view.selected_thread()?.clone();
    let server = state.active_server()?;
    Some((summary, server.name.clone(), server.effective_team_id()))
}

pub(super) fn toggle_selected_thread_read(state: &mut AppState) -> Vec<Effect> {
    let Some((summary, subdomain, team_id)) = selected_thread_target(state) else {
        return Vec::new();
    };
    let generation = state.workspace_generation;

    let mut effects = Vec::new();
    if thread_is_unread(&summary) {
        let timestamp_ms = thread_read_timestamp_ms(&summary);
        state.mark_thread_read_local(summary.id);
        effects.push(Effect::Post(PostEffect::MarkThreadRead(
            MarkThreadReadParams {
                generation,
                subdomain,
                team_id,
                thread_id: summary.id,
                timestamp_ms,
                surface_errors: true,
            },
        )));
    } else {
        state.mark_thread_unread_local(summary.id);
        effects.push(Effect::Post(PostEffect::MarkThreadUnread(
            MarkThreadUnreadParams {
                generation,
                subdomain,
                team_id,
                thread_id: summary.id,
                post_id: summary.post.id,
            },
        )));
    }
    if let Some(title) = sync_window_title(state) {
        effects.push(title);
    }
    effects
}

pub(super) fn mark_all_threads_read(state: &mut AppState) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    state.mark_all_threads_read_local();
    state.set_info(t!("threads.marked_all_read").into_owned());
    let mut effects = vec![Effect::Post(PostEffect::MarkAllThreadsRead {
        generation: state.workspace_generation,
        subdomain,
        team_id,
    })];
    if let Some(title) = sync_window_title(state) {
        effects.push(title);
    }
    effects
}

pub(super) fn unfollow_selected_thread(state: &mut AppState) -> Vec<Effect> {
    let Some((summary, subdomain, team_id)) = selected_thread_target(state) else {
        return Vec::new();
    };
    let mut effects = Vec::new();
    if state
        .thread
        .as_deref()
        .is_some_and(|t| t.session.root_post_id == summary.id)
    {
        effects.extend(close_thread_with_draft_sync(state));
    }
    state.remove_unfollowed_thread_local(summary.id);
    state.set_info(t!("threads.unfollowed").into_owned());
    effects.push(Effect::Post(PostEffect::SetThreadFollowing(
        SetThreadFollowingParams {
            generation: state.workspace_generation,
            subdomain,
            team_id,
            thread_id: summary.id,
            following: false,
        },
    )));
    if let Some(title) = sync_window_title(state) {
        effects.push(title);
    }
    effects
}

pub(super) fn copy_selected_thread_permalink(state: &AppState) -> Vec<Effect> {
    let Some(summary) = state.threads_view.selected_thread() else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let Some(text) = build_post_permalink(server.name.as_str(), summary.post.id) else {
        return Vec::new();
    };
    vec![Effect::Media(MediaEffect::CopyToClipboard {
        text,
        kind: CopyKind::Permalink,
    })]
}

pub(super) fn handle_thread_mutation_failed(
    state: &mut AppState,
    generation: u64,
    message: String,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    state.set_error(message);
    let mut effects = Vec::new();
    if let Some(server) = state.active_server() {
        effects.push(Effect::Query(QueryEffect::RefreshChannels {
            generation,
            subdomain: server.name.clone(),
            team_id: server.effective_team_id(),
        }));
    }
    effects.extend(super::refresh_threads_view(state));
    effects
}
