//! Keyboard and bracketed-paste input handlers across onboarding, overlays, and chat panes.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_tui::{ComposerContext, ComposerStyle};

pub(super) use super::messages_input::maybe_prefetch_older_posts;
use super::{
    Effect, SessionEffect,
    commands::attach_local_path,
    composer_input::handle_composer_key,
    drafts::{
        close_thread_with_draft_sync, delete_selected_draft, flush_active_drafts, open_draft_entry,
        sync_channel_draft,
    },
    messages_input::handle_messages_key,
    mute::toggle_selected_sidebar_mute,
    onboarding::handle_onboarding_key,
    overlays::handle_overlay_key,
    search::{open_search_modal, paste_search_input},
    thread::handle_thread_messages_key,
    thread_composer::{handle_thread_composer_key, handle_thread_paste},
    workspace::{open_selected_channel, open_thread_from_summary},
};
use crate::{
    attachments::parse_dropped_file_path,
    state::{AppState, CompletionVisibility, FocusPane, Overlay, QuickSwitcherState, Screen},
};

pub(super) fn handle_paste(state: &mut AppState, text: &str) -> Vec<Effect> {
    match &mut state.screen {
        Screen::Onboarding(onboarding) if !onboarding.verifying => {
            kerm_tui::apply_line_paste(&mut onboarding.token_input, text, true);
            onboarding.error = None;
        }
        Screen::Chat => handle_chat_paste(state, text),
        Screen::Onboarding(_) => {}
    }
    Vec::new()
}

fn handle_chat_paste(state: &mut AppState, text: &str) {
    match &mut state.overlay {
        Overlay::QuickSwitcher(sw) => {
            kerm_tui::apply_line_paste(&mut sw.query, text, true);
            sw.selected = 0;
        }
        Overlay::ReactionPicker(rp) => {
            kerm_tui::apply_line_paste(&mut rp.query, text, true);
            rp.selected = 0;
        }
        Overlay::Search(_) => paste_search_input(state, text),
        Overlay::None if state.focus == FocusPane::Composer => {
            if let Some(path) = parse_dropped_file_path(text) {
                let current = state.composer.lines().join("\n");
                let cmd_only = current.trim().to_ascii_lowercase();
                if matches!(cmd_only.as_str(), "/attach" | "/upload") {
                    state.clear_composer();
                }
                attach_local_path(state, path, false);
                return;
            }
            state.completion_visibility = CompletionVisibility::Visible;
            state.input_history.reset_navigation();
            kerm_tui::apply_composer_paste(&mut state.composer, text);
        }
        Overlay::None if state.focus == FocusPane::ThreadComposer => {
            handle_thread_paste(state, text);
        }
        Overlay::None => {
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
        Overlay::Help
        | Overlay::ThemePicker(_)
        | Overlay::StatusPicker(_)
        | Overlay::WorkspacePicker(_)
        | Overlay::DeleteConfirm(_)
        | Overlay::MediaPreview(_)
        | Overlay::NotifySettings(_) => {}
    }
}

pub(super) fn handle_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        state.should_quit = true;
        return flush_active_drafts(state);
    }

    if matches!(state.screen, Screen::Onboarding(_)) {
        return handle_onboarding_key(state, key);
    }

    if state.overlay != Overlay::None {
        return handle_overlay_key(state, key);
    }

    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('k') {
        state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState::default()));
        return Vec::new();
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('f') {
        return open_search_modal(state, None);
    }

    if key.modifiers.contains(KeyModifiers::ALT) && matches!(key.code, KeyCode::Up | KeyCode::Down)
    {
        return handle_alt_key(state, key.code);
    }

    handle_chat_key(state, key)
}

fn handle_chat_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc if state.banner.is_some() => {
            state.clear_banner();
            Vec::new()
        }
        KeyCode::Esc
            if !matches!(
                state.focus,
                FocusPane::ThreadMessages | FocusPane::ThreadComposer
            ) =>
        {
            handle_chat_escape(state)
        }
        KeyCode::Tab | KeyCode::BackTab => {
            let reverse = key.code == KeyCode::BackTab;
            if state.focus == FocusPane::Composer {
                let completions = state.slash_completions();
                let placeholder = state.composer_placeholder();
                let focused = state.is_composer_focused();
                let mut ctx = ComposerContext {
                    textarea: &mut state.composer,
                    history: &mut state.input_history,
                    visibility: &mut state.completion_visibility,
                    style: ComposerStyle::new(&state.theme, &placeholder, focused),
                };
                if kerm_tui::handle_composer_tab_key(&mut ctx, &completions, reverse) {
                    return Vec::new();
                }
            }
            if reverse {
                state.cycle_focus_reverse();
            } else {
                state.cycle_focus();
            }
            state.sync_composer_focus();
            Vec::new()
        }
        _ => match state.focus {
            FocusPane::Composer => handle_composer_key(state, key),
            FocusPane::Sidebar => handle_sidebar_key(state, key.code),
            FocusPane::Messages => handle_messages_key(state, key.code),
            FocusPane::ThreadMessages => handle_thread_messages_key(state, key),
            FocusPane::ThreadComposer => handle_thread_composer_key(state, key),
        },
    }
}

fn handle_chat_escape(state: &mut AppState) -> Vec<Effect> {
    if state.focus == FocusPane::Messages && state.stream.selected_post_id.take().is_some() {
        return Vec::new();
    }
    if state.focus == FocusPane::Composer {
        if state.editing_post.is_some_and(|e| !e.in_thread) {
            state.exit_edit_mode(false);
            return Vec::new();
        }
        if state.completion_visibility == CompletionVisibility::Visible
            && !state.slash_completions().is_empty()
        {
            state.completion_visibility = CompletionVisibility::Dismissed;
            return Vec::new();
        }
        if !state.pending_attachments.is_empty() {
            state.pending_attachments.clear();
            state.set_info(rust_i18n::t!("attach.cleared").into_owned());
            return Vec::new();
        }
        if !state.composer.lines().join("\n").is_empty() {
            state.clear_composer();
            state.protected_channel_draft = None;
            return sync_channel_draft(state);
        }
    }
    if state.thread.is_some() {
        return close_thread_with_draft_sync(state);
    }
    Vec::new()
}

fn handle_alt_key(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    match code {
        KeyCode::Up => {
            state.move_sidebar_channel(-1);
            open_selected_channel(state)
        }
        KeyCode::Down => {
            state.move_sidebar_channel(1);
            open_selected_channel(state)
        }
        _ => Vec::new(),
    }
}

fn handle_sidebar_key(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    match code {
        KeyCode::Up | KeyCode::Char('k') => {
            state.move_sidebar(-1);
            Vec::new()
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.move_sidebar(1);
            Vec::new()
        }
        KeyCode::Left | KeyCode::Char('h') => handle_sidebar_fold(state, true),
        KeyCode::Right | KeyCode::Char('l') => handle_sidebar_fold(state, false),
        KeyCode::Char(' ') => toggle_selected_header(state),
        KeyCode::Char('m') => toggle_selected_sidebar_mute(state),
        KeyCode::Char('d') if state.selected_draft_entry().is_some() => {
            delete_selected_draft(state)
        }
        KeyCode::Enter => handle_sidebar_enter(state),
        _ => Vec::new(),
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
    } else {
        state.focus = if state.is_narrow_thread_only() {
            FocusPane::ThreadMessages
        } else {
            FocusPane::Messages
        };
        state.sync_composer_focus();
    }
    Vec::new()
}

fn toggle_selected_header(state: &mut AppState) -> Vec<Effect> {
    state
        .selected_section_id()
        .map(str::to_owned)
        .and_then(|id| state.toggle_sidebar_section(&id))
        .map_or_default(|saved| vec![Effect::Session(SessionEffect::SaveCollapsedSections(saved))])
}

fn handle_sidebar_enter(state: &mut AppState) -> Vec<Effect> {
    if state.selected_section_id().is_some() {
        return toggle_selected_header(state);
    }
    if let Some(draft) = state.selected_draft_entry().cloned() {
        return open_draft_entry(state, &draft);
    }
    if let Some(summary) = state.selected_thread_summary().cloned() {
        return open_thread_from_summary(state, &summary);
    }
    let effects = open_selected_channel(state);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    effects
}
