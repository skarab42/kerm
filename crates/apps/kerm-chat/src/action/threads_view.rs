//! Dedicated Threads view (`All` / `Unread`) actions, keyboard handling, and thread mutations.

mod mutations;

use kerm_chat_api::models::{post::Post, thread::ThreadSummary};
use kerm_tui::{
    CommonNavAction, DispatchOutcome,
    event::{KeyCode, KeyEvent, Modifiers},
};
use rust_i18n::t;

use self::mutations::{
    copy_selected_thread_permalink, handle_thread_mutation_failed, mark_all_threads_read,
    toggle_selected_thread_read, unfollow_selected_thread,
};
use super::{
    Effect, QueryEffect, ThreadAction,
    drafts::{close_thread_with_draft_sync, flush_active_drafts, sync_thread_draft},
    notify::sync_window_title,
    params::{ThreadLoadParams, ThreadsListLoadParams},
    workspace::{maybe_emit_read_receipt, open_channel_by_id},
};
use crate::state::{AppState, FocusPane, MainView, Overlay, ThreadsFilter};

/// Opens the dedicated Threads view (optionally switching to `filter`), without auto-opening a thread.
pub(super) fn open_threads_view(
    state: &mut AppState,
    filter: Option<ThreadsFilter>,
) -> Vec<Effect> {
    let mut effects = flush_active_drafts(state);
    let target_filter = filter.unwrap_or(state.threads_view.inbox.filter);
    let filter_changed = state.threads_view.inbox.filter != target_filter;
    state.main_view = MainView::Threads;
    if state.thread.is_some() {
        state.close_thread();
    }
    state.focus = FocusPane::ThreadsList;
    state.select_threads_view_row();
    state.clear_banner();
    state.sync_composer_focus();
    effects.extend(fetch_threads_list(
        state,
        target_filter,
        filter_changed,
        false,
    ));
    effects
}

/// Handles `Esc` from `FocusPane::ThreadsList`: closes an open thread first, otherwise leaves Threads view.
pub(super) fn handle_threads_list_escape(state: &mut AppState) -> Vec<Effect> {
    if state.thread.is_some() {
        return close_thread_with_draft_sync(state);
    }
    leave_threads_view(state)
}

/// Returns from the dedicated Threads view back to `MainView::Channel` and focuses `Composer`.
pub(super) fn leave_threads_view(state: &mut AppState) -> Vec<Effect> {
    let mut effects = if state
        .thread
        .as_deref()
        .is_some_and(|t| Some(t.session.channel_id) != state.active_channel_id)
    {
        close_thread_with_draft_sync(state)
    } else {
        sync_thread_draft(state)
    };
    state.main_view = MainView::Channel;
    state.focus = FocusPane::Composer;
    if let Some(ch_id) = state.active_channel_id {
        let expanded = state.select_channel_by_id(ch_id).expanded_category;
        effects.extend(super::mute::category_collapse_effects(state, expanded));
    }
    state.sync_composer_focus();
    effects.extend(maybe_emit_read_receipt(state));
    effects
}

/// Executes `/threads [all|unread]`.
pub(super) fn cmd_threads(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    let filter = match arg.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") => None,
        Some("all") => Some(ThreadsFilter::All),
        Some("unread") => Some(ThreadsFilter::Unread),
        Some(_) => {
            state.set_error(t!("threads.usage").into_owned());
            return Vec::new();
        }
    };
    open_threads_view(state, filter)
}

/// Switches the active Threads view filter (`All` ↔ `Unread`) and fetches its first page.
pub(super) fn switch_threads_filter(state: &mut AppState, filter: ThreadsFilter) -> Vec<Effect> {
    if state.threads_view.inbox.filter == filter {
        return Vec::new();
    }
    fetch_threads_list(state, filter, true, false)
}

/// Refreshes the currently active Threads view list while preserving selection by thread ID.
pub(super) fn refresh_threads_view(state: &mut AppState) -> Vec<Effect> {
    if state.main_view != MainView::Threads {
        return Vec::new();
    }
    fetch_threads_list(state, state.threads_view.inbox.filter, false, true)
}

/// Triggers `before=<last_thread_id>` pagination when selection nears the bottom of the list.
pub(super) fn maybe_prefetch_more_threads(state: &mut AppState) -> Vec<Effect> {
    if !state.threads_view.should_prefetch_more() {
        return Vec::new();
    }
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let filter = state.threads_view.inbox.filter;
    let Some((request_id, before)) = state.threads_view.inbox.begin_load_more() else {
        return Vec::new();
    };
    vec![Effect::Query(QueryEffect::LoadThreadsList(
        ThreadsListLoadParams {
            generation: state.workspace_generation,
            subdomain,
            team_id,
            filter,
            before: Some(before),
            request_id,
            coalesce: false,
        },
    ))]
}

/// Handles keyboard input when `FocusPane::ThreadsList` is focused.
pub(super) fn handle_threads_list_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let was_pending = state.keymap.common.nav.is_pending();
    match state.keymap.common.nav.dispatch(key) {
        DispatchOutcome::Matched(nav) => return handle_threads_nav(state, nav),
        DispatchOutcome::Pending(_) => return Vec::new(),
        DispatchOutcome::Unmatched if was_pending => return Vec::new(),
        DispatchOutcome::Unmatched => {}
    }
    if key.modifiers.contains(Modifiers::CONTROL) || key.modifiers.contains(Modifiers::ALT) {
        return Vec::new();
    }
    match key.code {
        KeyCode::Char('o') => open_selected_thread_in_channel(state),
        KeyCode::Char('m') => toggle_selected_thread_read(state),
        KeyCode::Char('a') => mark_all_threads_read(state),
        KeyCode::Char('f') => unfollow_selected_thread(state),
        KeyCode::Char('K') => copy_selected_thread_permalink(state),
        KeyCode::Char('i') => super::focus::focus_contextual_composer(state),
        KeyCode::Char('?') => {
            state.open_overlay(Overlay::Help);
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn handle_threads_nav(state: &mut AppState, nav: CommonNavAction) -> Vec<Effect> {
    match nav {
        CommonNavAction::MoveUp => {
            state.threads_view.move_selection(-1);
            Vec::new()
        }
        CommonNavAction::MoveDown => {
            state.threads_view.move_selection(1);
            maybe_prefetch_more_threads(state)
        }
        CommonNavAction::JumpTop => {
            state.threads_view.selected_index = 0;
            Vec::new()
        }
        CommonNavAction::JumpBottom => {
            state.threads_view.selected_index =
                state.threads_view.inbox.threads.len().saturating_sub(1);
            maybe_prefetch_more_threads(state)
        }
        CommonNavAction::MoveLeft | CommonNavAction::MoveRight => {
            let next = state.threads_view.inbox.filter.toggled();
            switch_threads_filter(state, next)
        }
        CommonNavAction::Confirm => open_selected_thread_in_view(state),
        _ => Vec::new(),
    }
}

/// Opens the currently selected thread inside `MainView::Threads` without switching channels.
pub(super) fn open_selected_thread_in_view(state: &mut AppState) -> Vec<Effect> {
    let Some(summary) = state.threads_view.selected_thread().cloned() else {
        return Vec::new();
    };
    open_thread_panel_from_summary(state, &summary)
}

/// Opens the currently selected thread in its parent channel (`MainView::Channel`).
pub(super) fn open_selected_thread_in_channel(state: &mut AppState) -> Vec<Effect> {
    let Some(summary) = state.threads_view.selected_thread().cloned() else {
        return Vec::new();
    };
    let channel_id = summary.post.channel_id;
    let mut effects = Vec::new();
    state.main_view = MainView::Channel;
    if state.active_channel_id == Some(channel_id) {
        let expanded = state.select_channel_by_id(channel_id).expanded_category;
        effects.extend(super::mute::category_collapse_effects(state, expanded));
        effects.extend(maybe_emit_read_receipt(state));
    } else {
        effects.extend(open_channel_by_id(state, channel_id));
    }
    effects.extend(open_thread_panel_from_summary(state, &summary));
    effects
}

/// Opens `summary` in `state.thread` and requests its replies from kChat.
pub(super) fn open_thread_panel_from_summary(
    state: &mut AppState,
    summary: &ThreadSummary,
) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let channel_id = summary.post.channel_id;
    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    let root_post = state
        .stream
        .buffer
        .posts
        .iter()
        .find(|p| p.id == summary.id)
        .cloned()
        .unwrap_or_else(|| fallback_root_post(summary));
    let mut effects = sync_thread_draft(state);
    let request_id = state.open_thread(channel_id, root_post);
    effects.push(Effect::Query(QueryEffect::LoadPostThread(
        ThreadLoadParams {
            generation,
            subdomain,
            channel_id,
            root_post_id: summary.id,
            from_post: None,
            request_id,
            coalesce: false,
        },
    )));
    effects
}

/// Reduces `ThreadAction::ListLoaded`, `ListLoadFailed`, and `MutationFailed`.
pub(super) fn reduce_threads_list_action(
    state: &mut AppState,
    action: ThreadAction,
) -> Vec<Effect> {
    match action {
        ThreadAction::ListLoaded {
            generation,
            request_id,
            filter,
            append,
            response,
            users,
        } => {
            if generation != state.workspace_generation {
                return Vec::new();
            }
            state.insert_users(users);
            if !state
                .threads_view
                .apply_loaded(request_id, filter, append, response.threads)
            {
                return Vec::new();
            }
            state.apply_unread_threads_totals(
                response.total_unread_threads,
                response.total_unread_mentions,
            );
            sync_window_title(state).into_iter().collect()
        }
        ThreadAction::ListLoadFailed {
            generation,
            request_id,
            message,
        } => {
            if generation == state.workspace_generation
                && state.threads_view.inbox.fail_request(request_id)
            {
                state.set_error(message);
            }
            Vec::new()
        }
        ThreadAction::MutationFailed {
            generation,
            message,
        } => handle_thread_mutation_failed(state, generation, message),
        _ => Vec::new(),
    }
}

fn fetch_threads_list(
    state: &mut AppState,
    filter: ThreadsFilter,
    clear_existing: bool,
    coalesce: bool,
) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let request_id = state.threads_view.begin_load(filter, clear_existing);
    vec![Effect::Query(QueryEffect::LoadThreadsList(
        ThreadsListLoadParams {
            generation: state.workspace_generation,
            subdomain,
            team_id,
            filter,
            before: None,
            request_id,
            coalesce,
        },
    ))]
}

fn fallback_root_post(summary: &ThreadSummary) -> Post {
    Post {
        id: summary.post.id,
        channel_id: summary.post.channel_id,
        user_id: summary.post.user_id,
        root_id: None,
        original_id: None,
        message: summary.post.message.clone(),
        kind: None,
        create_at: summary.post.create_at,
        update_at: None,
        edit_at: None,
        delete_at: None,
        is_pinned: false,
        reply_count: summary.reply_count,
        last_reply_at: Some(summary.last_reply_at),
        file_ids: Vec::new(),
        props: summary.post.props.clone(),
        metadata: None,
    }
}
