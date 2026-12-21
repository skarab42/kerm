//! Debounced server-side `@mention` user search synchronization and response reducers.

use kerm_chat_api::models::user::User;
use kerm_tui::InlineTriggerKind;

use super::{Effect, QueryEffect, params::SearchMentionUsersParams};
use crate::state::{AppState, CompletionVisibility};

/// Asynchronous server-side `@mention` user search results.
#[derive(Debug)]
pub(crate) enum MentionSearchAction {
    Loaded {
        generation: u64,
        query: String,
        users: Vec<User>,
    },
    Failed {
        generation: u64,
        query: String,
    },
}

/// Reduces asynchronous `@mention` user search outcomes.
pub(super) fn reduce_mention_search(
    state: &mut AppState,
    action: MentionSearchAction,
) -> Vec<Effect> {
    match action {
        MentionSearchAction::Loaded {
            generation,
            query,
            users,
        } => apply_mention_users_loaded(state, generation, query, users),
        MentionSearchAction::Failed { generation, query } => {
            apply_mention_search_failed(state, generation, &query)
        }
    }
}

/// Minimum character count after `@` before issuing a server-side user search fallback.
const MIN_MENTION_SEARCH_QUERY_LEN: usize = 2;

/// Synchronizes server-side `@mention` search state with the active composer token.
///
/// Emits [`QueryEffect::SearchMentionUsers`] when the active inline token is a `@mention` with
/// at least 2 characters that has not been fetched in the current workspace and is not already
/// pending. Emits [`QueryEffect::CancelMentionSearch`] when a pending search is no longer needed.
pub(super) fn sync_mention_search_effect(state: &mut AppState, in_thread: bool) -> Option<Effect> {
    let query = active_searchable_mention_query(state, in_thread);
    let Some(normalized) = query else {
        return cancel_mention_search_effect(state);
    };

    if state.mention_search.searched_queries.contains(&normalized) {
        return cancel_mention_search_effect(state);
    }
    if state.mention_search.pending_query.as_deref() == Some(normalized.as_str()) {
        return None;
    }

    let Some(server) = state.active_server() else {
        return cancel_mention_search_effect(state);
    };
    let params = SearchMentionUsersParams {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        team_id: server.effective_team_id(),
        query: normalized.clone(),
    };
    state.mention_search.pending_query = Some(normalized);
    Some(Effect::Query(QueryEffect::SearchMentionUsers(params)))
}

/// Cancels any pending debounced `@mention` user search.
pub(super) fn cancel_mention_search_effect(state: &mut AppState) -> Option<Effect> {
    state
        .mention_search
        .pending_query
        .take()
        .map(|_| Effect::Query(QueryEffect::CancelMentionSearch))
}

/// Merges server-returned `@mention` search users into `state.users` and marks `query` as cached.
fn apply_mention_users_loaded(
    state: &mut AppState,
    generation: u64,
    query: String,
    users: Vec<User>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if state.mention_search.pending_query.as_deref() == Some(query.as_str()) {
        state.mention_search.pending_query = None;
    }
    state.mention_search.searched_queries.insert(query);
    state.insert_users(users);
    Vec::new()
}

/// Clears the pending marker after a transient mention search failure without caching or surfacing
/// a disruptive error toast.
fn apply_mention_search_failed(state: &mut AppState, generation: u64, query: &str) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if state.mention_search.pending_query.as_deref() == Some(query) {
        state.mention_search.pending_query = None;
    }
    Vec::new()
}

fn active_searchable_mention_query(state: &AppState, in_thread: bool) -> Option<String> {
    if state.is_slash_completion_mode(in_thread) {
        return None;
    }
    let (textarea, cycle, visibility) = if in_thread {
        let thread = state.thread.as_deref()?;
        (
            &thread.composer,
            &thread.inline_cycle,
            thread.completion_visibility,
        )
    } else {
        (
            &state.composer,
            &state.inline_cycle,
            state.completion_visibility,
        )
    };
    if visibility != CompletionVisibility::Visible {
        return None;
    }
    let token = kerm_tui::active_inline_token(textarea, cycle)?;
    if token.kind != InlineTriggerKind::Mention {
        return None;
    }
    let normalized = token.query.trim().to_lowercase();
    (normalized.chars().count() >= MIN_MENTION_SEARCH_QUERY_LEN).then_some(normalized)
}
