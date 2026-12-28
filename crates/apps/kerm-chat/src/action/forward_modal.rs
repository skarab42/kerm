//! Forward Post modal (`F` / `Shift+F` on a selected message): trigger and keyboard/paste/mouse
//! input handling.

mod submit;

use kerm_chat_core::{
    attachments::first_post_file,
    channel_lifecycle::channel_display_name,
    forward::{
        ForwardBlockReason, ForwardEligibility, ForwardPrivacy, build_forward_preview_summary,
        check_forward_eligibility, filtered_forward_targets,
    },
    messages::resolve_author,
};
use kerm_tui::{
    ListPickerAction,
    event::{KeyCode, KeyEvent, Modifiers},
    handle_filterable_picker_key, wrap_index,
};
use rust_i18n::t;

pub(super) use self::submit::{reduce_forward_action, submit_forward_post};
use super::Effect;
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ForwardModalFocus, ForwardPostModalState, ForwardPostPreview, Overlay},
};

/// Opens `Overlay::ForwardPost` for the selected post in the channel or thread stream, or shows a
/// localized info banner if the post is ineligible for forwarding.
pub(super) fn open_forward_modal_for_selected_post(state: &mut AppState, in_thread: bool) {
    let Some(stream) = state.stream_ref(in_thread) else {
        return;
    };
    let Some(target_id) = stream.selected_post_id else {
        return;
    };
    let Some(post) = stream.buffer.posts.iter().find(|p| p.id == target_id) else {
        return;
    };
    let source_channel = state.channel_or_preview(post.channel_id);
    let subdomain = state.active_server().map_or("", |s| s.name.as_str());
    match check_forward_eligibility(post, source_channel, subdomain) {
        ForwardEligibility::Blocked(reason) => {
            state.set_info(forward_block_reason_message(reason));
        }
        ForwardEligibility::Allowed { privacy, permalink } => {
            let post_id = post.id;
            let preview = build_preview_snapshot(state, post, &privacy, source_channel);
            let request_id = state.next_forward_post_request_id();
            let modal = ForwardPostModalState::open(
                (post_id, request_id),
                (privacy, permalink),
                preview,
                &state.theme,
            );
            state.open_overlay(Overlay::ForwardPost(Box::new(modal)));
        }
    }
}

fn forward_block_reason_message(reason: ForwardBlockReason) -> String {
    match reason {
        ForwardBlockReason::EphemeralPost => t!("messages.ephemeral_action_unsupported"),
        ForwardBlockReason::SystemPost => t!("forward.blocked_system"),
        ForwardBlockReason::DeletedPost => t!("forward.blocked_deleted"),
        ForwardBlockReason::DirectOrGroupChannel => t!("forward.blocked_dm_gm"),
        ForwardBlockReason::ArchivedPrivateChannel => t!("forward.blocked_archived_private"),
        ForwardBlockReason::ChannelUnavailable | ForwardBlockReason::MissingWorkspace => {
            t!("forward.blocked_unavailable")
        }
    }
    .into_owned()
}

fn build_preview_snapshot(
    state: &AppState,
    post: &kerm_chat_api::models::post::Post,
    privacy: &ForwardPrivacy,
    source_channel: Option<&kerm_chat_api::models::channel::Channel>,
) -> ForwardPostPreview {
    let resolved = resolve_author(post, state.me.as_ref(), &state.users);
    let author_raw = resolved
        .name
        .unwrap_or_else(|| t!("messages.unknown_author").into_owned());
    let author_name = sanitize_terminal_text(&author_raw);
    let source_is_private = matches!(privacy, ForwardPrivacy::PrivateChannel { .. });
    let raw_channel_name = match privacy {
        ForwardPrivacy::PrivateChannel { channel_name, .. } => channel_name.as_str(),
        ForwardPrivacy::Public => source_channel.map_or("", channel_display_name),
    };
    let clean_channel = sanitize_terminal_text(raw_channel_name);
    let source_channel_label = if source_is_private {
        format!("🔒 {clean_channel}")
    } else {
        format!("#{clean_channel}")
    };

    ForwardPostPreview {
        author_name,
        author_kind: resolved.kind,
        timestamp: post.create_at,
        source_channel_label,
        preview_summary: build_preview_text(post),
    }
}

fn build_preview_text(post: &kerm_chat_api::models::post::Post) -> String {
    let core_summary = build_forward_preview_summary(post);
    if !core_summary.is_empty() {
        return core_summary;
    }
    let file_count = post
        .metadata
        .as_ref()
        .map_or(0, |meta| meta.files.len())
        .max(post.file_ids.len());
    match file_count {
        0 => String::new(),
        1 => first_post_file(post).map_or_else(
            || t!("messages.permalink_file_one").into_owned(),
            |f| f.name.clone(),
        ),
        _ => t!("messages.permalink_files_many", count = file_count).into_owned(),
    }
}

/// Handles keyboard input inside `Overlay::ForwardPost`.
pub(super) fn handle_forward_modal_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Escape {
        state.dismiss_overlay();
        return Vec::new();
    }
    let (focus, submitting) = match &state.overlay {
        Overlay::ForwardPost(modal) => (modal.focus, modal.submitting),
        _ => return Vec::new(),
    };
    if submitting {
        return Vec::new();
    }
    if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
        let theme = state.theme;
        if let Overlay::ForwardPost(modal) = &mut state.overlay {
            modal.toggle_focus(&theme);
        }
        return Vec::new();
    }
    match focus {
        ForwardModalFocus::Target => handle_target_key(state, key),
        ForwardModalFocus::Comment => handle_comment_key(state, key),
    }
}

fn handle_target_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let Overlay::ForwardPost(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let action = handle_filterable_picker_key(&mut state.keymap.common, &mut modal.query, key);
    match action {
        ListPickerAction::Cancel => {
            state.dismiss_overlay();
            Vec::new()
        }
        ListPickerAction::Confirm => submit_forward_post(state),
        ListPickerAction::Move(delta) => {
            move_forward_modal_target(state, delta);
            Vec::new()
        }
        ListPickerAction::QueryChanged => {
            if let Overlay::ForwardPost(modal) = &mut state.overlay {
                modal.selected = 0;
                modal.error = None;
            }
            Vec::new()
        }
        ListPickerAction::Unhandled => Vec::new(),
    }
}

fn handle_comment_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Enter && key.modifiers == Modifiers::NONE {
        return submit_forward_post(state);
    }
    let is_newline = (key.code == KeyCode::Enter
        && (key.modifiers.contains(Modifiers::SHIFT) || key.modifiers.contains(Modifiers::ALT)))
        || (key.code == KeyCode::Char('j') && key.modifiers == Modifiers::CONTROL);
    if is_newline {
        if let Overlay::ForwardPost(modal) = &mut state.overlay {
            modal.comment.insert_newline();
            modal.error = None;
        }
        return Vec::new();
    }
    if let Overlay::ForwardPost(modal) = &mut state.overlay {
        let before = modal.comment_text();
        kerm_tui::apply_composer_key(&mut modal.comment, key);
        if modal.comment_text() != before {
            modal.error = None;
        }
    }
    Vec::new()
}

/// Handles bracketed paste while `Overlay::ForwardPost` is open.
pub(super) fn paste_forward_modal_input(state: &mut AppState, text: &str) {
    let Overlay::ForwardPost(modal) = &mut state.overlay else {
        return;
    };
    if modal.submitting {
        return;
    }
    match modal.focus {
        ForwardModalFocus::Target => {
            kerm_tui::apply_line_paste(&mut modal.query, text, true);
            modal.selected = 0;
            modal.error = None;
        }
        ForwardModalFocus::Comment => {
            kerm_tui::apply_composer_paste(&mut modal.comment, text);
            modal.error = None;
        }
    }
}

/// Returns the number of matching forward targets for the active `ForwardPost` modal.
pub(super) fn forward_modal_target_len(state: &AppState) -> usize {
    let Overlay::ForwardPost(modal) = &state.overlay else {
        return 0;
    };
    if !matches!(modal.privacy, ForwardPrivacy::Public) {
        return 0;
    }
    let me_id = state.me.as_ref().map(|m| m.id);
    filtered_forward_targets(
        &modal.privacy,
        &state.channel_entries,
        &state.users,
        me_id,
        &modal.query,
    )
    .len()
}

/// Moves the highlighted target row in `Overlay::ForwardPost` by `delta` with wrapping.
pub(super) fn move_forward_modal_target(state: &mut AppState, delta: isize) {
    let len = forward_modal_target_len(state);
    if len == 0 {
        return;
    }
    if let Overlay::ForwardPost(modal) = &mut state.overlay
        && !modal.submitting
        && let Some(next) = wrap_index(modal.selected, delta, len)
    {
        modal.selected = next;
        modal.error = None;
    }
}

/// Selects target row `idx` in `Overlay::ForwardPost` (used by mouse click).
pub(super) fn click_forward_modal_target(state: &mut AppState, idx: usize) {
    let len = forward_modal_target_len(state);
    let theme = state.theme;
    if let Overlay::ForwardPost(modal) = &mut state.overlay
        && !modal.submitting
        && idx < len
    {
        modal.focus_target(&theme);
        modal.selected = idx;
        modal.error = None;
    }
}
