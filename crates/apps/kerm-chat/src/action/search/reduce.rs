//! Async `SearchAction` result reducer routing for Search, Files, Mentions, and Saved tabs.

use super::saved::load_saved_posts_effect;
use crate::{
    action::{Effect, SearchAction},
    state::{AppState, Overlay, SearchTab},
};

/// Applies async search, file-search, mentions, flagged-post, and bookmark actions.
pub(in crate::action) fn reduce_search(state: &mut AppState, action: SearchAction) -> Vec<Effect> {
    match action {
        SearchAction::SearchLoaded {
            generation,
            request_id,
            page,
            results,
            users,
        } => state.apply_search_loaded((generation, request_id), page, *results, users),
        SearchAction::FilesLoaded {
            generation,
            request_id,
            page,
            results,
            users,
        } => state.apply_files_loaded((generation, request_id), page, *results, users),
        SearchAction::MentionsLoaded {
            generation,
            request_id,
            page,
            results,
            users,
        } => state.apply_mentions_loaded((generation, request_id), page, *results, users),
        SearchAction::FlaggedLoaded {
            generation,
            request_id,
            posts,
            users,
            background,
        } => state.apply_flagged_loaded((generation, request_id), &posts, users, background),
        other => return reduce_search_outcome(state, other),
    }
    Vec::new()
}

fn reduce_search_outcome(state: &mut AppState, action: SearchAction) -> Vec<Effect> {
    if let Some((tab, generation, request_id, message, background)) = extract_tab_failure(&action) {
        state.apply_tab_query_failed((generation, request_id), tab, message, background);
        return Vec::new();
    }
    match action {
        SearchAction::SetFlaggedSucceeded {
            generation,
            request_id,
            post_id,
        } => {
            if generation == state.workspace_generation {
                state.bookmark_requests.complete(&post_id, request_id);
            }
        }
        SearchAction::SetFlaggedFailed(generation, request_id, post_id, message) => {
            if let Some(previous_flagged) =
                state.apply_set_flagged_failed((generation, request_id), post_id, message)
                && previous_flagged
                && matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Saved)
            {
                return load_saved_posts_effect(state);
            }
        }
        _ => {}
    }
    Vec::new()
}

fn extract_tab_failure(action: &SearchAction) -> Option<(SearchTab, u64, u64, String, bool)> {
    match action {
        SearchAction::SearchFailed {
            generation,
            request_id,
            message,
        } => Some((
            SearchTab::Search,
            *generation,
            *request_id,
            message.clone(),
            false,
        )),
        SearchAction::FilesFailed {
            generation,
            request_id,
            message,
        } => Some((
            SearchTab::Files,
            *generation,
            *request_id,
            message.clone(),
            false,
        )),
        SearchAction::MentionsFailed {
            generation,
            request_id,
            message,
        } => Some((
            SearchTab::Mentions,
            *generation,
            *request_id,
            message.clone(),
            false,
        )),
        SearchAction::FlaggedFailed {
            generation,
            request_id,
            message,
            background,
        } => Some((
            SearchTab::Saved,
            *generation,
            *request_id,
            message.clone(),
            *background,
        )),
        _ => None,
    }
}
