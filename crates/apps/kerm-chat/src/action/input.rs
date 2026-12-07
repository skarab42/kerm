//! Keyboard and bracketed-paste input handlers across onboarding, overlays, and chat panes.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{
    Effect,
    commands::{attach_local_path, submit_composer_message},
    media::{open_selected_media, preview_selected_media, save_selected_media},
    overlays::{handle_onboarding_key, handle_overlay_key},
    thread::{
        handle_thread_composer_key, handle_thread_messages_key, handle_thread_paste,
        open_selected_post_thread,
    },
    workspace::{maybe_emit_read_receipt, open_selected_channel, open_thread_from_summary},
};
use crate::{
    attachments::parse_dropped_file_path,
    command::{ghost_suffix, next_completion, prev_completion},
    state::{
        AppState, CompletionVisibility, DeleteConfirmState, EditingPost, FocusPane,
        MAX_CHANNEL_POSTS_BUFFER, Overlay, PaginationState, QuickSwitcherState,
        ReactionPickerState, Screen,
    },
};

/// Distance from the top of the rendered stream (in lines) at which older posts are pre-fetched.
const PREFETCH_THRESHOLD_LINES: u16 = 15;

pub(super) fn handle_paste(state: &mut AppState, text: &str) -> Vec<Effect> {
    match &mut state.screen {
        Screen::Onboarding(onboarding) if !onboarding.verifying => {
            let cleaned: String = text.chars().filter(|c| !c.is_control()).collect();
            onboarding.token_input.push_str(cleaned.trim());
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
            let cleaned: String = text.chars().filter(|c| !c.is_control()).collect();
            sw.query.push_str(cleaned.trim());
            sw.selected = 0;
        }
        Overlay::ReactionPicker(rp) => {
            let cleaned: String = text.chars().filter(|c| !c.is_control()).collect();
            rp.query.push_str(cleaned.trim());
            rp.selected = 0;
        }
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
            state.composer.insert_str(text);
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
        | Overlay::MediaPreview(_) => {}
    }
}

pub(super) fn handle_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        state.should_quit = true;
        return Vec::new();
    }

    if matches!(state.screen, Screen::Onboarding(_)) {
        return handle_onboarding_key(state, key);
    }

    if state.overlay != Overlay::None {
        return handle_overlay_key(state, key);
    }

    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('k') {
        state.overlay = Overlay::QuickSwitcher(QuickSwitcherState::default());
        state.sync_composer_focus();
        return Vec::new();
    }

    if key.modifiers.contains(KeyModifiers::ALT) && matches!(key.code, KeyCode::Up | KeyCode::Down)
    {
        return handle_alt_key(state, key.code);
    }

    handle_chat_key(state, key)
}

fn handle_chat_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc
            if !matches!(
                state.focus,
                FocusPane::ThreadMessages | FocusPane::ThreadComposer
            ) =>
        {
            handle_chat_escape(state);
            Vec::new()
        }
        KeyCode::Tab => {
            if state.focus == FocusPane::Composer && try_autocomplete_slash(state, 1) {
                return Vec::new();
            }
            state.cycle_focus();
            state.sync_composer_focus();
            Vec::new()
        }
        KeyCode::BackTab => {
            if state.focus == FocusPane::Composer
                && state.completion_visibility == CompletionVisibility::Visible
                && try_autocomplete_slash(state, -1)
            {
                return Vec::new();
            }
            state.cycle_focus_reverse();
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

fn handle_chat_escape(state: &mut AppState) {
    if state.banner.is_some() {
        state.clear_banner();
        return;
    }
    if state.focus == FocusPane::Messages && state.selected_post_id.take().is_some() {
        return;
    }
    if state.focus == FocusPane::Composer {
        if state.editing_post.is_some_and(|e| !e.in_thread) {
            state.editing_post = None;
            state.clear_composer();
            return;
        }
        if state.completion_visibility == CompletionVisibility::Visible
            && !state.slash_completions().is_empty()
        {
            state.completion_visibility = CompletionVisibility::Dismissed;
            return;
        }
        if !state.pending_attachments.is_empty() {
            state.pending_attachments.clear();
            state.set_info(rust_i18n::t!("attach.cleared").into_owned());
            return;
        }
        if !state.composer.lines().join("\n").is_empty() {
            state.clear_composer();
            return;
        }
    }
    if state.thread.is_some() {
        state.close_thread();
    }
}

fn handle_composer_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Char('e')
        && key.modifiers == KeyModifiers::CONTROL
        && state.editing_post.is_none()
    {
        begin_edit_latest_own_post(state);
        return Vec::new();
    }

    if key.code == KeyCode::Char('v') && key.modifiers == KeyModifiers::CONTROL {
        return vec![Effect::ReadClipboardImage { in_thread: false }];
    }

    if key.code == KeyCode::Char('j') && key.modifiers == KeyModifiers::CONTROL {
        state.input_history.reset_navigation();
        state.composer.insert_newline();
        return Vec::new();
    }

    if key.code == KeyCode::Enter {
        let is_newline = key.modifiers.contains(KeyModifiers::SHIFT)
            || key.modifiers.contains(KeyModifiers::ALT);
        if is_newline {
            state.input_history.reset_navigation();
            state.composer.insert_newline();
            return Vec::new();
        }
        return submit_composer_message(state);
    }

    if key.code == KeyCode::Right
        && key.modifiers == KeyModifiers::NONE
        && try_accept_ghost_completion(state)
    {
        return Vec::new();
    }

    if try_navigate_history(state, key) {
        return Vec::new();
    }

    state.completion_visibility = CompletionVisibility::Visible;
    state.input_history.reset_navigation();
    state.composer.input(key);
    maybe_emit_typing(state, key)
}

fn try_autocomplete_slash(state: &mut AppState, direction: isize) -> bool {
    let completions = state.slash_completions();
    let current = state.composer.lines().join("\n");
    let replacement = if direction >= 0 {
        next_completion(&current, &completions)
    } else {
        prev_completion(&current, &completions)
    };
    let Some(replacement) = replacement else {
        return false;
    };
    let owned = replacement.to_owned();
    state.completion_visibility = CompletionVisibility::Visible;
    state.input_history.reset_navigation();
    state.replace_composer_text(&owned);
    true
}

fn try_accept_ghost_completion(state: &mut AppState) -> bool {
    if state.completion_visibility != CompletionVisibility::Visible
        || state.composer.lines().len() != 1
    {
        return false;
    }
    let line = state.composer.lines()[0].as_str();
    let col = state.composer.cursor().1;
    if col < line.chars().count() {
        return false;
    }
    let completions = state.slash_completions();
    if ghost_suffix(line, &completions).is_none() {
        return false;
    }
    let Some(first) = completions.first() else {
        return false;
    };
    let owned = first.insert.clone();
    state.input_history.reset_navigation();
    state.replace_composer_text(&owned);
    true
}

fn try_navigate_history(state: &mut AppState, key: KeyEvent) -> bool {
    if key.modifiers != KeyModifiers::NONE {
        return false;
    }
    let row = state.composer.cursor().0;
    match key.code {
        KeyCode::Up if row == 0 => {
            let current = state.composer.lines().join("\n");
            if let Some(entry) = state.input_history.older(&current) {
                state.replace_composer_text_at_start(&entry);
                return true;
            }
            false
        }
        KeyCode::Down
            if state.input_history.is_browsing()
                && row.saturating_add(1) >= state.composer.lines().len() =>
        {
            if let Some(entry) = state.input_history.newer() {
                state.replace_composer_text(&entry);
                return true;
            }
            false
        }
        _ => false,
    }
}

fn maybe_emit_typing(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let is_command = state
        .composer
        .lines()
        .first()
        .is_some_and(|line| line.trim_start().starts_with('/'));
    if !is_command
        && matches!(key.code, KeyCode::Char(_))
        && !key.modifiers.contains(KeyModifiers::CONTROL)
        && let (Some(channel_id), Some(me)) = (state.active_channel_id, state.me.as_ref())
    {
        let user_id = me.id;
        if state.should_emit_local_typing() {
            return vec![Effect::SendTyping {
                channel_id,
                user_id,
            }];
        }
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
        KeyCode::Enter => handle_sidebar_enter(state),
        _ => Vec::new(),
    }
}

fn handle_sidebar_fold(state: &mut AppState, collapse: bool) -> Vec<Effect> {
    if let Some(section_id) = state.selected_section_id().map(str::to_owned) {
        return state
            .set_sidebar_section_collapsed(&section_id, collapse)
            .map_or_default(|saved| vec![Effect::SaveCollapsedSections(saved)]);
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
        .map_or_default(|id| {
            vec![Effect::SaveCollapsedSections(
                state.toggle_sidebar_section(&id),
            )]
        })
}

fn handle_sidebar_enter(state: &mut AppState) -> Vec<Effect> {
    if state.selected_section_id().is_some() {
        return toggle_selected_header(state);
    }
    if let Some(summary) = state.selected_thread_summary().cloned() {
        return open_thread_from_summary(state, &summary);
    }
    let effects = open_selected_channel(state);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    effects
}

fn handle_messages_key(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    let max_scroll = state.last_max_scroll.get();
    let page_step = messages_page_step(state);
    match code {
        KeyCode::Up | KeyCode::Char('k') => {
            state.move_selected_post(-1);
            state.ensure_selected_post_visible();
            maybe_prefetch_older_posts(state)
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.move_selected_post(1);
            state.ensure_selected_post_visible();
            maybe_emit_read_receipt(state)
        }
        KeyCode::PageUp => {
            state.scroll_from_bottom = state
                .scroll_from_bottom
                .saturating_add(page_step)
                .min(max_scroll);
            maybe_prefetch_older_posts(state)
        }
        KeyCode::PageDown => {
            state.scroll_from_bottom = state
                .scroll_from_bottom
                .min(max_scroll)
                .saturating_sub(page_step);
            maybe_emit_read_receipt(state)
        }
        KeyCode::End | KeyCode::Char('G') => {
            state.scroll_from_bottom = 0;
            state.selected_post_id = None;
            maybe_emit_read_receipt(state)
        }
        KeyCode::Enter | KeyCode::Char('t') => open_selected_post_thread(state),
        KeyCode::Char('v') => preview_selected_media(state, false),
        KeyCode::Char('o') => open_selected_media(state, false),
        KeyCode::Char('s') => save_selected_media(state, false),
        other => {
            handle_messages_local_key(state, other);
            Vec::new()
        }
    }
}

fn handle_messages_local_key(state: &mut AppState, code: KeyCode) {
    match code {
        KeyCode::Left | KeyCode::Char('h') => {
            state.focus = FocusPane::Sidebar;
            state.sync_composer_focus();
        }
        KeyCode::Right | KeyCode::Char('l') if state.thread.is_some() => {
            state.focus = FocusPane::ThreadMessages;
            state.sync_composer_focus();
        }
        KeyCode::Char('e') => begin_edit_selected_post(state),
        KeyCode::Char('d') => open_delete_confirm_for_selected_post(state),
        KeyCode::Char('r') => open_reaction_picker_for_selected_post(state),
        _ => {}
    }
}

fn messages_page_step(state: &AppState) -> u16 {
    let stream_h = state.layout.get().messages_stream.height;
    if stream_h == 0 {
        10
    } else {
        stream_h.saturating_sub(2).max(1)
    }
}

fn open_reaction_picker_for_selected_post(state: &mut AppState) {
    if let Some(post_id) = state.selected_post_id {
        state.overlay = Overlay::ReactionPicker(ReactionPickerState {
            post_id,
            query: String::new(),
            selected: 0,
        });
        state.sync_composer_focus();
    }
}

fn begin_edit_selected_post(state: &mut AppState) {
    if state.selected_post_id.is_none() {
        return;
    }
    let Some(post) = state.selected_own_post() else {
        state.set_error(rust_i18n::t!("messages.edit_not_owner").into_owned());
        return;
    };
    let (id, ch_id, body) = (post.id, post.channel_id, post.message.clone());
    enter_edit_mode(state, id, ch_id, &body);
}

fn begin_edit_latest_own_post(state: &mut AppState) {
    let Some(post) = state.latest_own_post() else {
        return;
    };
    let (id, ch_id, body) = (post.id, post.channel_id, post.message.clone());
    enter_edit_mode(state, id, ch_id, &body);
}

fn enter_edit_mode(state: &mut AppState, post_id: uuid::Uuid, channel_id: uuid::Uuid, body: &str) {
    state.editing_post = Some(EditingPost {
        post_id,
        channel_id,
        in_thread: false,
    });
    state.focus = FocusPane::Composer;
    state.replace_composer_text(body);
    state.sync_composer_focus();
}

fn open_delete_confirm_for_selected_post(state: &mut AppState) {
    if state.selected_post_id.is_none() {
        return;
    }
    let Some(post) = state.selected_own_post() else {
        state.set_error(rust_i18n::t!("messages.delete_not_owner").into_owned());
        return;
    };
    let preview = crate::format::sanitize_terminal_text(&post.message);
    state.overlay = Overlay::DeleteConfirm(DeleteConfirmState {
        post_id: post.id,
        channel_id: post.channel_id,
        preview,
    });
    state.sync_composer_focus();
}

pub(super) fn maybe_prefetch_older_posts(state: &mut AppState) -> Vec<Effect> {
    if state.pagination != PaginationState::HasMore || state.posts.len() >= MAX_CHANNEL_POSTS_BUFFER
    {
        return Vec::new();
    }
    let distance_from_top = state
        .last_max_scroll
        .get()
        .saturating_sub(state.scroll_from_bottom);
    if distance_from_top > PREFETCH_THRESHOLD_LINES {
        return Vec::new();
    }
    let (Some(before), Some(channel_id), Some(server)) = (
        state.oldest_post_id,
        state.active_channel_id,
        state.active_server(),
    ) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    state.pagination = PaginationState::Loading;
    state.posts_revision = state.posts_revision.wrapping_add(1);
    let request_id = state.next_older_posts_request_id();

    vec![Effect::LoadOlderPosts {
        generation: state.workspace_generation,
        subdomain,
        channel_id,
        before,
        request_id,
    }]
}
