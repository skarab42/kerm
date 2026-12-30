//! Dedicated Drafts & Scheduled view (`Drafts` / `Scheduled` tabs) action handlers.

use kerm_chat_core::messages::ComposerPriority;
use kerm_tui::{ChordEventExt, DispatchOutcome, event::KeyEvent};
use rust_i18n::t;

use super::{
    Effect, PostEffect, QueryEffect,
    drafts::{
        clear_draft_and_emit, clear_matching_composer, flush_active_drafts, open_draft_entry,
    },
    jump::jump_to_post,
    params::{DeleteScheduledPostParams, SendScheduledNowParams},
    schedule_modal::open_reschedule_modal,
    workspace::open_channel_by_id,
};
use crate::{
    keymap::ChatDraftsAction,
    state::{AppState, DraftsTab, FocusPane, MainView, Overlay, ScheduledPostEntry},
};

/// Opens the dedicated `Drafts & Scheduled` view (via `Alt+D`, sidebar row, or `/drafts`).
pub(super) fn open_drafts_view(
    state: &mut AppState,
    tab_override: Option<DraftsTab>,
) -> Vec<Effect> {
    let mut effects = flush_active_drafts(state);
    if let Some(tab) = tab_override {
        state.drafts_view.tab = tab;
        state.drafts_view.selected_index = 0;
        state.drafts_view.scroll_offset.set(0);
    }
    state.main_view = MainView::Drafts;
    state.focus = FocusPane::DraftsList;
    state.select_drafts_view_row();
    state.clamp_drafts_view_selection();
    state.sync_composer_focus();
    effects.extend(refresh_scheduled_posts(state));
    effects
}

/// Leaves the dedicated `Drafts & Scheduled` view and returns to the active channel.
pub(super) fn leave_drafts_view(state: &mut AppState) -> Vec<Effect> {
    state.main_view = MainView::Channel;
    state.focus = FocusPane::Composer;
    let mut effects = Vec::new();
    if let Some(channel_id) = state.active_channel_id {
        let sel = state.select_channel_by_id(channel_id);
        effects.extend(super::mute::category_collapse_effects(
            state,
            sel.expanded_category,
        ));
    }
    state.sync_composer_focus();
    effects.extend(super::workspace::maybe_emit_read_receipt(state));
    effects
}

/// Executes `/drafts [drafts|scheduled]`.
pub(super) fn cmd_drafts(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    match arg.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") => open_drafts_view(state, None),
        Some("drafts") => open_drafts_view(state, Some(DraftsTab::Drafts)),
        Some("scheduled") => open_drafts_view(state, Some(DraftsTab::Scheduled)),
        Some(_) => {
            state.set_error(t!("cmd.drafts_usage").into_owned());
            Vec::new()
        }
    }
}

/// Emits a background refresh of scheduled posts for the active workspace.
pub(super) fn refresh_scheduled_posts(state: &mut AppState) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let request_id = state.drafts_view.next_scheduled_request_id();
    vec![Effect::Query(QueryEffect::LoadScheduledPosts {
        generation: state.workspace_generation,
        request_id,
        subdomain,
        team_id,
    })]
}

/// Switches between the `Drafts` and `Scheduled` tabs.
pub(super) fn select_drafts_tab(state: &mut AppState, tab: DraftsTab) {
    if state.drafts_view.tab != tab {
        state.drafts_view.tab = tab;
        state.drafts_view.selected_index = 0;
        state.drafts_view.scroll_offset.set(0);
        state.clamp_drafts_view_selection();
    }
}

/// Handles `Esc` when `FocusPane::DraftsList` is active.
pub(super) fn handle_drafts_list_escape(state: &mut AppState) -> Vec<Effect> {
    leave_drafts_view(state)
}

/// Handles keyboard input when `FocusPane::DraftsList` is focused.
pub(super) fn handle_drafts_list_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let DispatchOutcome::Matched(action) = state
        .keymap
        .common
        .chord
        .dispatch_key(&state.keymap.drafts, key)
    else {
        return Vec::new();
    };
    let count = state.active_drafts_tab_len();
    match action {
        ChatDraftsAction::MoveUp => state.drafts_view.move_selection(-1, count),
        ChatDraftsAction::MoveDown => state.drafts_view.move_selection(1, count),
        ChatDraftsAction::JumpTop => state.drafts_view.jump_edge(true, count),
        ChatDraftsAction::JumpBottom => state.drafts_view.jump_edge(false, count),
        ChatDraftsAction::MoveLeft | ChatDraftsAction::MoveRight => {
            select_drafts_tab(state, state.drafts_view.tab.toggled());
        }
        ChatDraftsAction::Confirm => return confirm_selected_drafts_view_item(state),
        ChatDraftsAction::Edit if state.drafts_view.tab == DraftsTab::Scheduled => {
            return edit_selected_scheduled(state);
        }
        ChatDraftsAction::Reschedule if state.drafts_view.tab == DraftsTab::Scheduled => {
            if let Some(entry) = state.selected_drafts_view_scheduled() {
                open_reschedule_modal(state, entry);
            }
        }
        ChatDraftsAction::SendNow if state.drafts_view.tab == DraftsTab::Scheduled => {
            return send_selected_scheduled_now(state);
        }
        ChatDraftsAction::Delete => return delete_selected_drafts_view_item(state),
        ChatDraftsAction::Open => return open_or_jump_selected_item(state),
        ChatDraftsAction::SearchLocal => return super::search::open_search_modal(state, None),
        ChatDraftsAction::OpenHelp => state.open_overlay(Overlay::Help),
        ChatDraftsAction::Edit | ChatDraftsAction::Reschedule | ChatDraftsAction::SendNow => {}
    }
    Vec::new()
}

/// Confirms the highlighted row (`Enter` or double-click).
pub(super) fn confirm_selected_drafts_view_item(state: &mut AppState) -> Vec<Effect> {
    match state.drafts_view.tab {
        DraftsTab::Drafts => {
            let Some(draft) = state.selected_drafts_view_draft() else {
                return Vec::new();
            };
            open_draft_entry(state, &draft)
        }
        DraftsTab::Scheduled => edit_selected_scheduled(state),
    }
}

fn open_or_jump_selected_item(state: &mut AppState) -> Vec<Effect> {
    match state.drafts_view.tab {
        DraftsTab::Drafts => confirm_selected_drafts_view_item(state),
        DraftsTab::Scheduled => {
            let Some(entry) = state.selected_drafts_view_scheduled() else {
                return Vec::new();
            };
            jump_to_scheduled_target(state, &entry)
        }
    }
}

fn edit_selected_scheduled(state: &mut AppState) -> Vec<Effect> {
    let Some(entry) = state.selected_drafts_view_scheduled() else {
        return Vec::new();
    };
    let effects = jump_to_scheduled_target(state, &entry);
    if !state.has_channel_entry(entry.channel_id) {
        return effects;
    }
    let body = entry.message.clone();
    let in_thread = entry.root_id.is_some();
    let priority = ComposerPriority::from_api_priority(entry.priority.as_ref());
    state.editing_post = None;
    state.editing_scheduled = Some(entry);
    if in_thread {
        state.replace_thread_composer_text(&body);
        state.focus = FocusPane::ThreadComposer;
    } else {
        state.replace_composer_text(&body);
        state.composer_priority = priority;
        state.focus = FocusPane::Composer;
    }
    state.sync_composer_focus();
    effects
}

fn jump_to_scheduled_target(state: &mut AppState, entry: &ScheduledPostEntry) -> Vec<Effect> {
    if !state.has_channel_entry(entry.channel_id) {
        state.set_error(t!("messages.jump_channel_unavailable").into_owned());
        return Vec::new();
    }
    if let Some(root_id) = entry.root_id {
        return jump_to_post(state, entry.channel_id, root_id, Some(root_id));
    }
    let effects = open_channel_by_id(state, entry.channel_id);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    effects
}

fn send_selected_scheduled_now(state: &mut AppState) -> Vec<Effect> {
    let (Some(entry), Some(server)) = (
        state.selected_drafts_view_scheduled(),
        state.active_server(),
    ) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    if !state.drafts_view.in_flight_send_now.insert(entry.id) {
        return Vec::new();
    }
    vec![Effect::Post(PostEffect::SendScheduledNow(Box::new(
        SendScheduledNowParams {
            generation: state.workspace_generation,
            subdomain,
            scheduled_id: entry.id,
            channel_id: entry.channel_id,
            root_id: entry.root_id,
            message: entry.message,
            file_ids: entry.file_ids,
            priority: entry.priority,
        },
    )))]
}

fn delete_selected_drafts_view_item(state: &mut AppState) -> Vec<Effect> {
    match state.drafts_view.tab {
        DraftsTab::Drafts => {
            let Some(draft) = state.selected_drafts_view_draft() else {
                return Vec::new();
            };
            let effects = clear_draft_and_emit(state, draft.channel_id, draft.root_id);
            if !draft.delete_failed {
                clear_matching_composer(state, &draft);
            }
            state.set_info(t!("sidebar.draft_deleted").into_owned());
            effects
        }
        DraftsTab::Scheduled => {
            let (Some(entry), Some(server)) = (
                state.selected_drafts_view_scheduled(),
                state.active_server(),
            ) else {
                return Vec::new();
            };
            vec![Effect::Post(PostEffect::DeleteScheduledPost(
                DeleteScheduledPostParams {
                    generation: state.workspace_generation,
                    subdomain: server.name.clone(),
                    id: entry.id,
                },
            ))]
        }
    }
}
