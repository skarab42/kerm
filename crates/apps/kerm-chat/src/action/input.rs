//! Keyboard and bracketed-paste input handlers across onboarding, overlays, and chat panes.

use crossterm::event::KeyEvent;
use kerm_chat_core::attachments::parse_dropped_file_path;
use kerm_tui::{CommonGlobalAction, DispatchOutcome};

pub(super) use super::messages_input::maybe_prefetch_older_posts;
use super::{
    Effect, SessionEffect,
    attach::attach_local_path,
    composer_input::handle_composer_key,
    dm::paste_dm_picker_input,
    drafts::{close_thread_with_draft_sync, flush_active_drafts, sync_channel_draft},
    drafts_view::{handle_drafts_list_escape, handle_drafts_list_key, open_drafts_view},
    focus::{
        focus_contextual_composer, focus_main_composer, focus_messages_pane, focus_pane,
        focus_thread_pane, handle_focus_cycle,
    },
    messages_input::handle_messages_key,
    mute::toggle_selected_sidebar_mute,
    onboarding::handle_onboarding_key,
    overlays::handle_overlay_key,
    remind_picker::paste_remind_picker_input,
    schedule_modal::paste_schedule_modal_input,
    search::{open_search_modal, paste_search_input},
    thread::{handle_thread_messages_dismiss, handle_thread_messages_key},
    thread_composer::{
        handle_thread_composer_escape, handle_thread_composer_key, handle_thread_paste,
    },
    threads_view::{handle_threads_list_escape, handle_threads_list_key, open_threads_view},
    workspace::open_selected_channel,
};
use crate::{
    keymap::{ChatGlobalAction, ChatSidebarAction},
    state::{AppState, CompletionVisibility, FocusPane, Overlay, QuickSwitcherState, Screen},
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
            sw.selected = 0;
        }
        Overlay::ReactionPicker(rp) => {
            kerm_tui::apply_line_paste(&mut rp.query, text, true);
            rp.selected = 0;
        }
        Overlay::DmPicker(_) => return paste_dm_picker_input(state, text),
        Overlay::Search(_) => paste_search_input(state, text),
        Overlay::ScheduleModal(_) => paste_schedule_modal_input(state, text),
        Overlay::RemindPicker(_) => paste_remind_picker_input(state, text),
        Overlay::None => handle_pane_paste(state, text),
        Overlay::Help
        | Overlay::ThemePicker(_)
        | Overlay::KeymapPicker(_)
        | Overlay::StatusPicker(_)
        | Overlay::WorkspacePicker(_)
        | Overlay::DeleteConfirm(_)
        | Overlay::MediaPreview(_)
        | Overlay::PostItemsPicker(_)
        | Overlay::NotifySettings(_)
        | Overlay::ChannelNotify(_)
        | Overlay::RemindersModal(_)
        | Overlay::Update(_)
        | Overlay::WhatsNew(_) => {}
    }
    Vec::new()
}

fn handle_pane_paste(state: &mut AppState, text: &str) {
    state.reconcile_narrow_thread_focus();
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
                return;
            }
            state.completion_visibility = CompletionVisibility::Visible;
            state.inline_cycle.clear();
            state.input_history.reset_navigation();
            kerm_tui::apply_composer_paste(&mut state.composer, text);
        }
        FocusPane::ThreadComposer => handle_thread_paste(state, text),
        _ => {
            if let Some(path) = parse_dropped_file_path(text) {
                let in_thread = state.focus == FocusPane::ThreadMessages && state.thread.is_some();
                attach_local_path(state, path, in_thread);
                state.focus = if in_thread {
                    FocusPane::ThreadComposer
                } else {
                    FocusPane::Composer
                };
                state.sync_composer_focus();
            }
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

fn active_pane_is_pending(state: &AppState) -> bool {
    match state.focus {
        FocusPane::Sidebar => state.keymap.sidebar.is_pending(),
        FocusPane::Messages | FocusPane::ThreadMessages => state.keymap.messages.is_pending(),
        FocusPane::ThreadsList | FocusPane::DraftsList => state.keymap.common.nav.is_pending(),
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
    match action {
        ChatGlobalAction::QuickSwitcher => {
            state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState::default()));
            Vec::new()
        }
        ChatGlobalAction::Search => open_search_modal(state, None),
        ChatGlobalAction::OpenThreads => open_threads_view(state, None),
        ChatGlobalAction::OpenDrafts => open_drafts_view(state, None),
        ChatGlobalAction::PrevChannel => {
            state.move_sidebar_channel(-1);
            open_selected_channel(state)
        }
        ChatGlobalAction::NextChannel => {
            state.move_sidebar_channel(1);
            open_selected_channel(state)
        }
        ChatGlobalAction::FocusSidebar => focus_pane(state, FocusPane::Sidebar),
        ChatGlobalAction::FocusMessages => focus_messages_pane(state),
        ChatGlobalAction::FocusComposer => focus_main_composer(state),
        ChatGlobalAction::FocusThreadMessages => {
            focus_thread_pane(state, FocusPane::ThreadMessages)
        }
        ChatGlobalAction::FocusThreadComposer => {
            focus_thread_pane(state, FocusPane::ThreadComposer)
        }
    }
}

fn handle_global_dismiss(state: &mut AppState) -> Vec<Effect> {
    state.keymap.reset_pending();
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
            return Vec::new();
        }
        if state.is_editing_in(false) {
            state.exit_edit_mode(false);
            return Vec::new();
        }
        if !state.pending_attachments.is_empty() {
            state.pending_attachments.clear();
            state.set_info(rust_i18n::t!("attach.cleared").into_owned());
            return Vec::new();
        }
        if !state.composer.lines().join("\n").is_empty() {
            state.clear_composer();
            state.drafts.protected_channel_draft = None;
            return sync_channel_draft(state);
        }
    }
    if state.thread.is_some() {
        return close_thread_with_draft_sync(state);
    }
    Vec::new()
}

fn handle_sidebar_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let DispatchOutcome::Matched(action) = state.keymap.sidebar.dispatch(key) else {
        return Vec::new();
    };
    match action {
        ChatSidebarAction::MoveUp => {
            state.move_sidebar(-1);
            Vec::new()
        }
        ChatSidebarAction::MoveDown => {
            state.move_sidebar(1);
            Vec::new()
        }
        ChatSidebarAction::MoveLeft => handle_sidebar_fold(state, true),
        ChatSidebarAction::MoveRight => handle_sidebar_fold(state, false),
        ChatSidebarAction::JumpTop => {
            state.jump_sidebar_edge(true);
            Vec::new()
        }
        ChatSidebarAction::JumpBottom => {
            state.jump_sidebar_edge(false);
            Vec::new()
        }
        ChatSidebarAction::ToggleSection => toggle_selected_header(state),
        ChatSidebarAction::Mute => toggle_selected_sidebar_mute(state),
        ChatSidebarAction::ChannelNotifications => {
            super::channel_notify::open_selected_sidebar_channel_notify(state)
        }
        ChatSidebarAction::Confirm => handle_sidebar_enter(state),
        ChatSidebarAction::SearchLocal => open_search_modal(state, None),
        ChatSidebarAction::FocusComposer => focus_contextual_composer(state),
    }
}

fn handle_sidebar_fold(state: &mut AppState, collapse: bool) -> Vec<Effect> {
    if let Some(section_id) = state.selected_section_id().map(str::to_owned) {
        return state
            .set_sidebar_section_collapsed(&section_id, collapse)
            .map_or_default(|saved| {
                vec![Effect::Session(SessionEffect::SaveCollapsedSections(saved))]
            });
    }
    if collapse {
        state.select_parent_sidebar_header();
        Vec::new()
    } else {
        focus_messages_pane(state)
    }
}

fn toggle_selected_header(state: &mut AppState) -> Vec<Effect> {
    state
        .selected_section_id()
        .map(str::to_owned)
        .and_then(|id| state.toggle_sidebar_section(&id))
        .map_or_default(|saved| vec![Effect::Session(SessionEffect::SaveCollapsedSections(saved))])
}

fn handle_sidebar_enter(state: &mut AppState) -> Vec<Effect> {
    if state.is_threads_view_selected() {
        return open_threads_view(state, None);
    }
    if state.is_drafts_view_selected() {
        return open_drafts_view(state, None);
    }
    if state.selected_section_id().is_some() {
        return toggle_selected_header(state);
    }
    let effects = open_selected_channel(state);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    effects
}
