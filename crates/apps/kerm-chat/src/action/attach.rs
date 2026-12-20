//! Composer attachment queueing and OS clipboard image attachment handlers.

use std::path::PathBuf;

use kerm_chat_core::attachments::{PendingAttachment, expand_tilde_path, strip_matching_quotes};
use rust_i18n::t;

use super::{ClipboardTarget, Effect, MediaEffect, composer_submit::ComposerTarget};
use crate::state::AppState;

/// Executes `/attach <path|clipboard>` (alias `/upload`) for the originating composer.
pub(super) fn cmd_attach(
    state: &mut AppState,
    target: ComposerTarget,
    arg: Option<String>,
) -> Vec<Effect> {
    let Some(raw) = arg else {
        state.set_error(t!("attach.usage").into_owned());
        return Vec::new();
    };
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("clipboard") || trimmed.eq_ignore_ascii_case("clip") {
        return clipboard_read_effect(state, target.in_thread());
    }
    let path = expand_tilde_path(strip_matching_quotes(trimmed));
    attach_local_path(state, path, target.in_thread());
    Vec::new()
}

pub(super) fn attach_local_path(state: &mut AppState, path: PathBuf, in_thread: bool) {
    if state.is_composer_read_only(in_thread) {
        state.set_error(t!("composer.deactivated_dm_blocked").into_owned());
        return;
    }
    match PendingAttachment::from_path(path) {
        Ok(attachment) => queue_attachment(state, attachment, in_thread),
        Err(err) => state.set_error(crate::i18n::format_attachment_error(&err)),
    }
}

pub(super) fn clipboard_read_effect(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    if state.is_composer_read_only(in_thread) {
        state.set_error(t!("composer.deactivated_dm_blocked").into_owned());
        return Vec::new();
    }
    let target = if in_thread {
        state.thread.as_deref().map(|t| ClipboardTarget {
            generation: state.workspace_generation,
            channel_id: t.session.channel_id,
            root_post_id: Some(t.session.root_post_id),
        })
    } else {
        state.active_channel_id.map(|channel_id| ClipboardTarget {
            generation: state.workspace_generation,
            channel_id,
            root_post_id: None,
        })
    };
    target
        .map(|target| Effect::Media(MediaEffect::ReadClipboardImage(target)))
        .into_iter()
        .collect()
}

fn is_clipboard_target_active(state: &AppState, target: ClipboardTarget) -> bool {
    if target.generation != state.workspace_generation {
        return false;
    }
    if let Some(root_post_id) = target.root_post_id {
        return state.thread.as_deref().is_some_and(|t| {
            t.session.channel_id == target.channel_id && t.session.root_post_id == root_post_id
        });
    }
    state.active_channel_id == Some(target.channel_id)
}

pub(super) fn handle_clipboard_image_read(
    state: &mut AppState,
    target: ClipboardTarget,
    result: Result<Option<PendingAttachment>, String>,
) -> Vec<Effect> {
    if !is_clipboard_target_active(state, target) {
        return Vec::new();
    }
    let in_thread = target.root_post_id.is_some();
    match result {
        Ok(Some(attachment)) => queue_attachment(state, attachment, in_thread),
        Ok(None) => state.set_info(t!("attach.clipboard_empty").into_owned()),
        Err(err) => state.set_error(err),
    }
    Vec::new()
}

fn queue_attachment(state: &mut AppState, attachment: PendingAttachment, in_thread: bool) {
    let name = attachment.filename.clone();
    let size = crate::i18n::format_byte_size(attachment.size);
    if in_thread {
        let Some(thread) = state.thread.as_deref_mut() else {
            return;
        };
        thread.session.pending_attachments.push(attachment);
    } else {
        state.pending_attachments.push(attachment);
    }
    state.set_info(
        t!(
            "attach.attached",
            name = name.as_str(),
            size = size.as_str()
        )
        .into_owned(),
    );
}
