//! Keyboard and bracketed-paste input handlers across onboarding, overlays, and chat panes.

use kerm_chat_core::{
    attachments::parse_dropped_file_path,
    sidebar::{find_adjacent_unread_channel, muted_custom_category_channel_ids},
};
use kerm_tui::{CommonGlobalAction, DispatchOutcome, event::KeyEvent};

pub(super) use super::messages_input::maybe_prefetch_older_posts;
use super::{
    Effect, SessionEffect,
    attach::attach_local_path,
    browse_channels::handle_browse_query_changed,
    category_crud::paste_category_input,
    channel_manage::{paste_channel_single_line_modal_input, paste_create_channel_input},
    channel_preview::{exit_channel_preview, guard_preview_mutation},
    composer_input::handle_composer_key,
    dm::{open_dm_picker, paste_dm_picker_input},
    drafts::{close_thread_with_draft_sync, flush_active_drafts, sync_channel_draft},
    drafts_view::{handle_drafts_list_escape, handle_drafts_list_key, open_drafts_view},
    focus::{
        focus_main_composer, focus_messages_pane, focus_pane, focus_thread_pane, handle_focus_cycle,
    },
    forward_modal::paste_forward_modal_input,
    mention_search::{cancel_mention_search_effect, sync_mention_search_effect},
    messages_input::handle_messages_key,
    move_thread_modal::paste_move_thread_modal_input,
    onboarding::handle_onboarding_key,
    overlays::handle_overlay_key,
    remind_picker::paste_remind_picker_input,
    schedule_modal::paste_schedule_modal_input,
    search::{open_mentions_modal, open_search_modal, paste_search_input},
    sidebar_input::handle_sidebar_key,
    sidebar_move::cancel_sidebar_move,
    switcher::{open_quick_switcher, trigger_switcher_query_search},
    thread::{handle_thread_messages_dismiss, handle_thread_messages_key},
    thread_composer::{
        handle_thread_composer_escape, handle_thread_composer_key, handle_thread_paste,
    },
    threads_view::{handle_threads_list_escape, handle_threads_list_key, open_threads_view},
    workspace::{open_channel_by_id, open_selected_channel},
};
use crate::{
    keymap::ChatGlobalAction,
    state::{AppState, CompletionVisibility, FocusPane, MutedVisibility, Overlay, Screen},
};

pub(super) fn handle_paste(state: &mut AppState, text: &str) -> Vec<Effect> {
    match &mut state.screen {
        Screen::Onboarding(onboarding) if !onboarding.is_verifying() => {
            onboarding.focus = crate::state::OnboardingFocus::TokenInput;
            kerm_tui::apply_line_paste(&mut onboarding.token_input, text, true);
            onboarding.clear_feedback();
            Vec::new()
        }
        Screen::Chat => handle_chat_paste(state, text),
        Screen::Onboarding(_) => Vec::new(),
    }
}

fn handle_chat_paste(state: &mut AppState, text: &str) -> Vec<Effect> {
    match &mut state.overlay {
        Overlay::QuickSwitcher(sw) => {
            kerm_tui::apply_line_paste(&mut sw.query, text, true);
            return trigger_switcher_query_search(state);
        }
        Overlay::BrowseChannels(modal) => {
            kerm_tui::apply_line_paste(&mut modal.query, text, true);
            return handle_browse_query_changed(state);
        }
        Overlay::ReactionPicker(rp) => {
            kerm_tui::apply_line_paste(&mut rp.query, text, true);
            rp.selected = 0;
        }
        Overlay::DmPicker(_) => return paste_dm_picker_input(state, text),
        Overlay::Search(_) => paste_search_input(state, text),
        Overlay::ScheduleModal(_) => paste_schedule_modal_input(state, text),
        Overlay::RemindPicker(_) => paste_remind_picker_input(state, text),
        Overlay::ForwardPost(_) => paste_forward_modal_input(state, text),
        Overlay::MoveThread(_) => paste_move_thread_modal_input(state, text),
        Overlay::CategoryInput(_) => paste_category_input(state, text),
        Overlay::CreateChannel(_) => paste_create_channel_input(state, text),
        Overlay::ChannelEdit(_) | Overlay::ConvertGm(_) => {
            paste_channel_single_line_modal_input(state, text);
        }
        Overlay::ChannelInfo(_) => {
            return super::channel_info::paste_channel_info_input(state, text);
        }
        Overlay::None => return handle_pane_paste(state, text),
        _ => {}
    }
    Vec::new()
}

fn handle_pane_paste(state: &mut AppState, text: &str) -> Vec<Effect> {
    state.reconcile_narrow_thread_focus();
    let preview_blocked = match state.focus {
        FocusPane::ThreadComposer | FocusPane::ThreadMessages => state.is_thread_previewing(),
        _ => state.is_previewing_channel(),
    };
    if preview_blocked && guard_preview_mutation(state) {
        return Vec::new();
    }
    match state.focus {
        FocusPane::Composer => {
            if let Some(path) = parse_dropped_file_path(text) {
                let current = state.composer.lines().join("\n");
                if matches!(
                    current.trim().to_ascii_lowercase().as_str(),
                    "/attach" | "/upload"
                ) {
                    state.clear_composer();
                }
                attach_local_path(state, path, false);
                return cancel_mention_search_effect(state).into_iter().collect();
            }
            state.completion_visibility = CompletionVisibility::Visible;
            state.inline_cycle.clear();
            state.input_history.reset_navigation();
            kerm_tui::apply_composer_paste(&mut state.composer, text);
            sync_mention_search_effect(state, false)
                .into_iter()
                .collect()
        }
        FocusPane::ThreadComposer => handle_thread_paste(state, text),
        _ => {
            if let Some(path) = parse_dropped_file_path(text) {
                let effects = cancel_sidebar_move(state);
                let in_thread = state.focus == FocusPane::ThreadMessages && state.thread.is_some();
                attach_local_path(state, path, in_thread);
                state.focus = if in_thread {
                    FocusPane::ThreadComposer
                } else {
                    FocusPane::Composer
                };
                state.sync_composer_focus();
                return effects;
            }
            Vec::new()
        }
    }
}

pub(super) fn handle_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let common_outcome = state.keymap.common.global.dispatch(key);
    match common_outcome {
        DispatchOutcome::Matched(CommonGlobalAction::Quit) => {
            state.should_quit = true;
            return flush_active_drafts(state);
        }
        DispatchOutcome::Matched(CommonGlobalAction::Redraw) => {
            return vec![Effect::Session(SessionEffect::Redraw)];
        }
        _ => {}
    }

    if matches!(state.screen, Screen::Onboarding(_)) {
        return handle_onboarding_key(state, key, &common_outcome);
    }

    if state.overlay != Overlay::None {
        return handle_overlay_key(state, key, &common_outcome);
    }

    state.reconcile_narrow_thread_focus();

    if active_pane_is_pending(state) {
        return dispatch_active_pane(state, key);
    }

    if state.keymap.global.is_pending() {
        return dispatch_chat_global(state, key).unwrap_or_default();
    }

    match common_outcome {
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss) => handle_global_dismiss(state),
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext) => handle_focus_cycle(state, false),
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev) => handle_focus_cycle(state, true),
        DispatchOutcome::Pending(_) => Vec::new(),
        DispatchOutcome::Unmatched
        | DispatchOutcome::Matched(CommonGlobalAction::Quit | CommonGlobalAction::Redraw) => {
            if let Some(effects) = dispatch_chat_global(state, key) {
                return effects;
            }
            dispatch_active_pane(state, key)
        }
    }
}

const fn active_pane_is_pending(state: &AppState) -> bool {
    match state.focus {
        FocusPane::Sidebar => state.keymap.sidebar.is_pending(),
        FocusPane::Messages | FocusPane::ThreadMessages => state.keymap.messages.is_pending(),
        FocusPane::ThreadsList => state.keymap.threads.is_pending(),
        FocusPane::DraftsList => state.keymap.drafts.is_pending(),
        FocusPane::Composer => state.keymap.composer.is_pending(),
        FocusPane::ThreadComposer => {
            state.keymap.composer.is_pending() || state.keymap.common.nav.is_pending()
        }
    }
}

fn dispatch_chat_global(state: &mut AppState, key: KeyEvent) -> Option<Vec<Effect>> {
    match state.keymap.global.dispatch(key) {
        DispatchOutcome::Matched(action) => Some(apply_chat_global_action(state, action)),
        DispatchOutcome::Pending(_) => Some(Vec::new()),
        DispatchOutcome::Unmatched => None,
    }
}

fn apply_chat_global_action(state: &mut AppState, action: ChatGlobalAction) -> Vec<Effect> {
    state.keymap.reset_pending();
    let mut effects = cancel_sidebar_move(state);
    let action_effects = match action {
        ChatGlobalAction::QuickSwitcher => open_quick_switcher(state),
        ChatGlobalAction::OpenDmPicker => open_dm_picker(state, None),
        ChatGlobalAction::Search => open_search_modal(state, None),
        ChatGlobalAction::OpenMentions => open_mentions_modal(state),
        ChatGlobalAction::OpenThreads => open_threads_view(state, None),
        ChatGlobalAction::OpenDrafts => open_drafts_view(state, None),
        ChatGlobalAction::OpenPinned => super::pinned_modal::open_pinned_modal(state, None),
        ChatGlobalAction::ToggleChannelInfo => {
            super::channel_info::toggle_channel_info_modal(state)
        }
        ChatGlobalAction::ToggleHelp => {
            state.open_overlay(Overlay::Help);
            Vec::new()
        }
        ChatGlobalAction::PrevChannel => {
            state.move_sidebar_channel(-1);
            open_selected_channel(state)
        }
        ChatGlobalAction::NextChannel => {
            state.move_sidebar_channel(1);
            open_selected_channel(state)
        }
        ChatGlobalAction::PrevUnreadChannel => jump_adjacent_unread_channel(state, false),
        ChatGlobalAction::NextUnreadChannel => jump_adjacent_unread_channel(state, true),
        ChatGlobalAction::ToggleUnreadFilter => {
            state.sidebar_unread_only = !state.sidebar_unread_only;
            state.rebuild_sidebar();
            Vec::new()
        }
        ChatGlobalAction::MarkAllRead => super::mark_all_read::trigger_mark_all_read(state),
        ChatGlobalAction::FocusSidebar => focus_pane(state, FocusPane::Sidebar),
        ChatGlobalAction::FocusMessages => focus_messages_pane(state),
        ChatGlobalAction::FocusComposer => focus_main_composer(state),
        ChatGlobalAction::FocusThreadMessages => {
            focus_thread_pane(state, FocusPane::ThreadMessages)
        }
        ChatGlobalAction::FocusThreadComposer => {
            focus_thread_pane(state, FocusPane::ThreadComposer)
        }
    };
    effects.extend(action_effects);
    effects
}

fn jump_adjacent_unread_channel(state: &mut AppState, forward: bool) -> Vec<Effect> {
    let target_id = if state.muted_visibility == MutedVisibility::Hidden {
        let muted_custom_ids = muted_custom_category_channel_ids(&state.categories);
        let eligible: Vec<_> = state
            .channel_entries
            .iter()
            .filter(|entry| !entry.muted || muted_custom_ids.contains(&entry.channel.id))
            .cloned()
            .collect();
        find_adjacent_unread_channel(&eligible, state.active_channel_id, forward)
    } else {
        find_adjacent_unread_channel(&state.channel_entries, state.active_channel_id, forward)
    };
    let Some(target_id) = target_id else {
        state.set_info(rust_i18n::t!("channel.no_unread").into_owned());
        return Vec::new();
    };
    open_channel_by_id(state, target_id)
}

fn handle_global_dismiss(state: &mut AppState) -> Vec<Effect> {
    state.keymap.reset_pending();
    if state.sidebar_move.is_some() {
        return cancel_sidebar_move(state);
    }
    if state.banner.is_some() {
        state.clear_banner();
        return Vec::new();
    }
    match state.focus {
        FocusPane::ThreadMessages => handle_thread_messages_dismiss(state),
        FocusPane::ThreadComposer => handle_thread_composer_escape(state),
        FocusPane::ThreadsList => handle_threads_list_escape(state),
        FocusPane::DraftsList => handle_drafts_list_escape(state),
        _ => handle_chat_escape(state),
    }
}

fn dispatch_active_pane(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.focus {
        FocusPane::Composer => handle_composer_key(state, key),
        FocusPane::Sidebar => handle_sidebar_key(state, key),
        FocusPane::Messages => handle_messages_key(state, key),
        FocusPane::ThreadsList => handle_threads_list_key(state, key),
        FocusPane::DraftsList => handle_drafts_list_key(state, key),
        FocusPane::ThreadMessages => handle_thread_messages_key(state, key),
        FocusPane::ThreadComposer => handle_thread_composer_key(state, key),
    }
}

fn handle_chat_escape(state: &mut AppState) -> Vec<Effect> {
    if state.focus == FocusPane::Messages && state.stream.selected_post_id.take().is_some() {
        return Vec::new();
    }
    if state.focus == FocusPane::Composer {
        if state.completion_visibility == CompletionVisibility::Visible
            && !state.completions_for(false).is_empty()
        {
            state.completion_visibility = CompletionVisibility::Dismissed;
            state.inline_cycle.clear();
            return cancel_mention_search_effect(state).into_iter().collect();
        }
        if state.composer_preview {
            state.composer_preview = false;
            return Vec::new();
        }
        if state.is_editing_in(false) {
            state.exit_edit_mode(false);
            return cancel_mention_search_effect(state).into_iter().collect();
        }
        if !state.pending_attachments.is_empty() {
            state.pending_attachments.clear();
            state.set_info(rust_i18n::t!("attach.cleared").into_owned());
            return Vec::new();
        }
        if !state.composer.lines().join("\n").is_empty() {
            state.clear_composer();
            state.drafts.protected_channel_draft = None;
            let mut effects = sync_channel_draft(state);
            effects.extend(cancel_mention_search_effect(state));
            return effects;
        }
    }
    if state.thread.is_some() {
        return close_thread_with_draft_sync(state);
    }
    if state.is_previewing_channel() {
        return exit_channel_preview(state);
    }
    Vec::new()
}
