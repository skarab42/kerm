//! TEA handlers for global workspace search, saved/flagged posts, and bookmark toggling.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_tui::wrap_index;
use rust_i18n::t;

use super::{
    Effect, FlaggedPostsParams, PostEffect, QueryEffect, SearchAction, SearchPostsParams,
    SetPostFlaggedParams, jump::jump_to_post,
};
use crate::state::{AppState, Overlay, SearchModalState, SearchTab};

/// Opens the global Search & Saved modal on the Search tab, submitting `initial` if non-empty.
pub(super) fn open_search_modal(state: &mut AppState, initial: Option<String>) -> Vec<Effect> {
    let query = initial.unwrap_or_default();
    let submit = !query.trim().is_empty();
    let modal = SearchModalState::open_search(&query, &state.theme);
    state.open_overlay(Overlay::Search(Box::new(modal)));
    if submit {
        submit_search_query(state)
    } else {
        Vec::new()
    }
}

/// Opens the global Search & Saved modal on the Saved tab and loads flagged posts.
pub(super) fn open_saved_modal(state: &mut AppState) -> Vec<Effect> {
    state.open_overlay(Overlay::Search(Box::new(SearchModalState::open_saved(
        &state.theme,
    ))));
    load_saved_posts_effect(state)
}

/// Toggles bookmark/flag status on the currently selected post in `Messages` or `ThreadMessages`.
pub(super) fn toggle_bookmark_selected_post(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some(post_id) = state.selected_post(in_thread).map(|p| p.id) else {
        return Vec::new();
    };
    emit_set_flagged(state, post_id, !state.flagged_post_ids.contains(&post_id))
}

fn emit_set_flagged(state: &mut AppState, post_id: uuid::Uuid, flagged: bool) -> Vec<Effect> {
    let (Some(me_id), Some(server)) = (state.me.as_ref().map(|m| m.id), state.active_server())
    else {
        return Vec::new();
    };
    let (subdomain, generation) = (server.name.clone(), state.workspace_generation);
    state.next_search_request_id();
    let msg = if flagged {
        state.flagged_post_ids.insert(post_id);
        t!("search.post_saved")
    } else {
        state.flagged_post_ids.remove(&post_id);
        t!("search.post_unsaved")
    };
    state.set_info(msg.into_owned());
    vec![Effect::Post(PostEffect::SetPostFlagged(
        SetPostFlaggedParams {
            generation,
            subdomain,
            user_id: me_id,
            post_id,
            flagged,
        },
    ))]
}

/// Handles keyboard events while `Overlay::Search` is active.
pub(super) fn handle_search_modal_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Esc => {
            state.dismiss_overlay();
            Vec::new()
        }
        KeyCode::Tab | KeyCode::BackTab => switch_search_tab(state),
        KeyCode::Up | KeyCode::Down => {
            move_search_selection(state, if key.code == KeyCode::Up { -1 } else { 1 });
            Vec::new()
        }
        KeyCode::Enter if key.modifiers.is_empty() => confirm_search_modal(state),
        KeyCode::Enter | KeyCode::Char('\n' | '\r') => Vec::new(),
        KeyCode::Char('j' | 'm') if ctrl => Vec::new(),
        KeyCode::Char('d') if ctrl => unsave_selected_post(state),
        KeyCode::Char('u') if ctrl => edit_search_input(state, SearchModalState::clear_input),
        _ => edit_search_input(state, |m, _| {
            kerm_tui::apply_composer_key(&mut m.input, key);
        }),
    }
}

/// Inserts sanitized single-line pasted text at the Search/Saved input cursor.
pub(super) fn paste_search_input(state: &mut AppState, text: &str) {
    let clean = crate::format::sanitize_terminal_text(&text.replace(['\r', '\n'], " "));
    if !clean.is_empty() {
        let _ = edit_search_input(state, |m, _| {
            kerm_tui::apply_composer_paste(&mut m.input, &clean);
        });
    }
}

fn edit_search_input(
    state: &mut AppState,
    mutate: impl FnOnce(&mut SearchModalState, &kerm_tui::Theme),
) -> Vec<Effect> {
    let theme = state.theme;
    let Overlay::Search(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let before = modal.query().to_owned();
    mutate(modal, &theme);
    if modal.query() != before {
        modal.selected = 0;
        if modal.tab == SearchTab::Search {
            let next_id = state.next_search_request_id();
            if let Overlay::Search(modal) = &mut state.overlay {
                modal.reset_search_results(next_id);
            }
        }
    }
    Vec::new()
}

/// Advances the live search debounce timer on each UI tick, submitting when it reaches zero.
pub(super) fn tick_search_debounce(state: &mut AppState) -> Vec<Effect> {
    let should_submit = match &mut state.overlay {
        Overlay::Search(modal) if modal.tab == SearchTab::Search && modal.debounce_ticks > 0 => {
            modal.debounce_ticks -= 1;
            modal.debounce_ticks == 0
        }
        _ => false,
    };
    if should_submit {
        submit_search_query(state)
    } else {
        Vec::new()
    }
}

fn switch_search_tab(state: &mut AppState) -> Vec<Effect> {
    let (reset_search, was_loading) = match &state.overlay {
        Overlay::Search(m) => (
            m.tab == SearchTab::Saved && m.query().trim() != m.submitted_query,
            m.loading,
        ),
        _ => return Vec::new(),
    };
    let next_id = (reset_search || was_loading).then(|| state.next_search_request_id());
    let theme = state.theme;
    let Overlay::Search(modal) = &mut state.overlay else {
        return Vec::new();
    };
    modal.tab = modal.tab.toggled();
    modal.configure_input(&theme);
    modal.selected = 0;
    modal.loading = false;
    if let Some(id) = next_id {
        modal.request_id = id;
    }
    if modal.tab == SearchTab::Saved {
        modal.debounce_ticks = 0;
        if was_loading {
            modal.submitted_query.clear();
        }
        if !modal.saved_loaded {
            return load_saved_posts_effect(state);
        }
    } else if reset_search && let Some(id) = next_id {
        modal.reset_search_results(id);
    }
    Vec::new()
}

/// Moves the selected index across visible search/saved results with wrap-around.
pub(super) fn move_search_selection(state: &mut AppState, delta: isize) {
    let len = match &state.overlay {
        Overlay::Search(modal) => state.search_modal_visible_posts(modal).len(),
        _ => return,
    };
    if let Overlay::Search(modal) = &mut state.overlay
        && let Some(idx) = wrap_index(modal.selected, delta, len)
    {
        modal.selected = idx;
    }
}

fn confirm_search_modal(state: &mut AppState) -> Vec<Effect> {
    let should_submit = match &state.overlay {
        Overlay::Search(modal) if modal.loading => return Vec::new(),
        Overlay::Search(modal) if modal.tab == SearchTab::Search => {
            let trimmed = modal.query().trim();
            !trimmed.is_empty() && (trimmed != modal.submitted_query || modal.results.is_empty())
        }
        Overlay::Search(_) => false,
        _ => return Vec::new(),
    };
    if should_submit {
        submit_search_query(state)
    } else {
        jump_to_selected_search_post(state)
    }
}

/// Closes the Search/Saved modal and jumps to the currently highlighted post.
pub(super) fn jump_to_selected_search_post(state: &mut AppState) -> Vec<Effect> {
    let target = match &state.overlay {
        Overlay::Search(modal) => {
            let visible = state.search_modal_visible_posts(modal);
            let idx = modal.selected.min(visible.len().saturating_sub(1));
            visible.get(idx).map(|p| (p.channel_id, p.id, p.root_id))
        }
        _ => None,
    };
    let Some((channel_id, post_id, root_id)) = target else {
        return Vec::new();
    };
    state.take_overlay();
    if !state.channels.iter().any(|ch| ch.id == channel_id) {
        state.set_error(t!("messages.jump_channel_unavailable").into_owned());
        return Vec::new();
    }
    jump_to_post(state, channel_id, post_id, root_id)
}

fn unsave_selected_post(state: &mut AppState) -> Vec<Effect> {
    let target_id = match &state.overlay {
        Overlay::Search(modal) if modal.loading || modal.tab != SearchTab::Saved => {
            return Vec::new();
        }
        Overlay::Search(modal) => {
            let visible = state.search_modal_visible_posts(modal);
            let idx = modal.selected.min(visible.len().saturating_sub(1));
            visible.get(idx).map(|p| p.id)
        }
        _ => None,
    };
    let Some(post_id) = target_id else {
        return Vec::new();
    };
    let effects = emit_set_flagged(state, post_id, false);
    if !effects.is_empty() {
        if let Overlay::Search(modal) = &mut state.overlay {
            modal.saved_posts.retain(|p| p.id != post_id);
        }
        let len = match &state.overlay {
            Overlay::Search(modal) => state.search_modal_visible_posts(modal).len(),
            _ => 0,
        };
        if let Overlay::Search(modal) = &mut state.overlay {
            modal.selected = modal.selected.min(len.saturating_sub(1));
        }
    }
    effects
}

fn submit_search_query(state: &mut AppState) -> Vec<Effect> {
    let Some((subdomain, team_id)) = state
        .active_server()
        .map(|s| (s.name.clone(), s.effective_team_id()))
    else {
        return Vec::new();
    };
    let (generation, request_id) = (state.workspace_generation, state.next_search_request_id());
    let Overlay::Search(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let terms = modal.query().trim().to_owned();
    if terms.is_empty() {
        return Vec::new();
    }
    modal.submitted_query.clone_from(&terms);
    modal.results.clear();
    modal.limitations.search = false;
    modal.debounce_ticks = 0;
    modal.loading = true;
    modal.request_id = request_id;
    modal.selected = 0;
    vec![Effect::Query(QueryEffect::SearchPosts(SearchPostsParams {
        generation,
        request_id,
        subdomain,
        team_id,
        terms,
    }))]
}

fn load_saved_posts_effect(state: &mut AppState) -> Vec<Effect> {
    let Some((subdomain, team_id)) = state
        .active_server()
        .map(|s| (s.name.clone(), s.effective_team_id()))
    else {
        return Vec::new();
    };
    let (generation, request_id) = (state.workspace_generation, state.next_search_request_id());
    if let Overlay::Search(modal) = &mut state.overlay {
        modal.loading = true;
        modal.request_id = request_id;
    }
    vec![Effect::Query(QueryEffect::LoadFlaggedPosts(
        FlaggedPostsParams {
            generation,
            request_id,
            subdomain,
            team_id,
        },
    ))]
}

/// Applies async search, flagged-post load, and bookmark-toggle failure actions.
pub(super) fn reduce_search(state: &mut AppState, action: SearchAction) -> Vec<Effect> {
    match action {
        SearchAction::SearchLoaded {
            generation,
            request_id,
            posts,
            users,
        } => state.apply_search_loaded(generation, request_id, &posts, users),
        SearchAction::FlaggedLoaded {
            generation,
            request_id,
            posts,
            users,
        } => state.apply_flagged_loaded(generation, request_id, &posts, users),
        SearchAction::SearchFailed {
            generation,
            request_id,
            message,
        }
        | SearchAction::FlaggedFailed {
            generation,
            request_id,
            message,
        } => state.apply_search_failed(generation, request_id, message),
        SearchAction::SetFlaggedFailed {
            generation,
            post_id,
            attempted_flagged,
            message,
        } => {
            state.apply_set_flagged_failed(generation, post_id, attempted_flagged, message);
            if generation == state.workspace_generation
                && !attempted_flagged
                && matches!(&state.overlay, Overlay::Search(m) if m.tab == SearchTab::Saved)
            {
                return load_saved_posts_effect(state);
            }
        }
    }
    Vec::new()
}
