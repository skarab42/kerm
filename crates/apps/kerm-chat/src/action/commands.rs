//! Composer submission and IRC slash-command execution.

use std::path::PathBuf;

use kerm_chat_core::attachments::{
    PendingAttachment, expand_tilde_path, parse_dropped_file_path, strip_matching_quotes,
};
use rust_i18n::t;

use super::{
    ClipboardTarget, DraftClearPolicy, Effect, MediaEffect, PostEffect, SendAttachmentsParams,
    SessionEffect,
    dm::cmd_msg,
    drafts::sync_thread_draft,
    keymap_cmd::cmd_keymap,
    meet::cmd_meet,
    messages_input::jump_to_live_bottom,
    mute::cmd_mute,
    notify::cmd_notify,
    search::{open_saved_modal, open_search_modal},
    status_cmd::{cmd_mouse, cmd_status, cmd_theme},
    workspace::{open_channel_by_id, switch_to_workspace},
};
use crate::{
    command::{DomainSlashCommand, ParsedInput, SlashCommand, parse_input},
    state::{AppState, FocusPane, Overlay, WorkspacePickerState},
};

pub(super) fn submit_composer_message(state: &mut AppState) -> Vec<Effect> {
    let raw = state.composer.lines().join("\n");
    let trimmed = raw.trim();
    if trimmed.is_empty() && state.pending_attachments.is_empty() {
        return Vec::new();
    }
    if let Some(editing) = state.editing_post.filter(|e| !e.in_thread) {
        return submit_post_edit(state, editing, trimmed);
    }
    if trimmed.is_empty() {
        state.clear_composer();
        state.clear_banner();
        return send_chat_message(state, String::new(), true);
    }
    if let Some(path) = parse_dropped_file_path(trimmed) {
        state.clear_composer();
        attach_local_path(state, path, false);
        return Vec::new();
    }
    let parsed = parse_input(trimmed);
    let save_command = matches!(&parsed, ParsedInput::Command(cmd) if cmd.is_persistable());
    state.input_history.push(trimmed.to_owned());
    state.clear_composer();
    state.clear_banner();

    let mut effects = match parsed {
        ParsedInput::Message(message) => send_chat_message(state, message, true),
        ParsedInput::Command(cmd) => execute_slash_command(state, cmd),
        ParsedInput::UnknownCommand(cmd) => {
            state.set_error(t!("cmd.unknown", cmd = cmd.as_str()).into_owned());
            Vec::new()
        }
    };
    if save_command {
        effects.push(Effect::Session(SessionEffect::SaveCommandHistory(
            state
                .input_history
                .persistable_commands_matching(crate::command::is_persistable_command),
        )));
    }
    effects
}

pub(super) fn submit_post_edit(
    state: &mut AppState,
    editing: crate::state::EditingPost,
    trimmed: &str,
) -> Vec<Effect> {
    if trimmed.is_empty() {
        return Vec::new();
    }
    let message = trimmed.to_owned();
    state.exit_edit_mode(editing.in_thread);
    state.clear_banner();
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::Post(PostEffect::EditPost {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        post_id: editing.post_id,
        message,
    })]
}

fn send_chat_message(state: &mut AppState, message: String, clears_draft: bool) -> Vec<Effect> {
    let (Some(channel_id), Some(server)) = (state.active_channel_id, state.active_server()) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    state.clear_unread_divider();
    let mut effects = if state.is_detached_from_live_tail() {
        jump_to_live_bottom(state)
    } else {
        state.stream.scroll_from_bottom.set(0);
        Vec::new()
    };

    let draft_policy = if clears_draft {
        let snapshot = state.draft_message(channel_id, None).map(str::to_owned);
        if snapshot.is_some() {
            state.drafts.protected_channel_draft = Some(channel_id);
        }
        DraftClearPolicy::IfUnchanged(snapshot)
    } else {
        DraftClearPolicy::Keep
    };
    let attachments = std::mem::take(&mut state.pending_attachments);
    let generation = state.workspace_generation;
    let send = if attachments.is_empty() {
        PostEffect::SendMessage {
            generation,
            subdomain,
            channel_id,
            message,
            draft_policy,
        }
    } else {
        PostEffect::SendMessageWithAttachments(SendAttachmentsParams {
            generation,
            subdomain,
            sender_user_id: state.me.as_ref().map(|m| m.id),
            channel_id,
            root_post_id: None,
            message,
            attachments,
            draft_policy,
        })
    };
    effects.push(Effect::Post(send));
    effects
}

fn execute_slash_command(state: &mut AppState, cmd: SlashCommand) -> Vec<Effect> {
    match cmd {
        SlashCommand::Theme(arg) => cmd_theme(state, arg.as_deref()),
        SlashCommand::Keymap(arg) => cmd_keymap(state, arg.as_deref()),
        SlashCommand::Mouse(arg) => cmd_mouse(state, arg.as_deref()),
        SlashCommand::Domain(domain) => execute_domain_command(state, domain),
    }
}

fn execute_domain_command(state: &mut AppState, cmd: DomainSlashCommand) -> Vec<Effect> {
    match cmd {
        DomainSlashCommand::Join(arg) => cmd_join(state, arg),
        DomainSlashCommand::Msg { target, text } => cmd_msg(state, target.as_deref(), text),
        DomainSlashCommand::Meet(arg) => cmd_meet(state, arg.as_deref()),
        DomainSlashCommand::Me(arg) => cmd_me(state, arg),
        DomainSlashCommand::Mute(arg) => cmd_mute(state, arg, true),
        DomainSlashCommand::Unmute(arg) => cmd_mute(state, arg, false),
        DomainSlashCommand::Search(arg) => open_search_modal(state, arg),
        DomainSlashCommand::Saved => open_saved_modal(state),
        DomainSlashCommand::Threads(arg) => super::threads_view::cmd_threads(state, arg.as_deref()),
        DomainSlashCommand::Attach(arg) => cmd_attach(state, arg),
        DomainSlashCommand::Workspace(arg) => cmd_workspace(state, arg),
        DomainSlashCommand::Notify(arg) => cmd_notify(state, arg.as_deref()),
        DomainSlashCommand::Update(arg) => super::update::cmd_update(state, arg.as_deref()),
        DomainSlashCommand::Status(arg) => cmd_status(state, arg),
        DomainSlashCommand::Clear => {
            let effects = sync_thread_draft(state);
            state.reset_active_channel_state();
            state.set_info(t!("cmd.cleared").into_owned());
            effects
        }
        DomainSlashCommand::Help => {
            state.open_overlay(Overlay::Help);
            Vec::new()
        }
        DomainSlashCommand::Logout => {
            vec![Effect::Session(SessionEffect::Logout {
                generation: state.workspace_generation,
            })]
        }
        DomainSlashCommand::Quit => {
            state.should_quit = true;
            sync_thread_draft(state)
        }
    }
}

fn cmd_join(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(query) = arg else {
        return err_empty(state, t!("cmd.join_usage").into_owned());
    };
    let Some(channel_id) = state.find_channel_by_query(&query) else {
        return err_empty(
            state,
            t!("cmd.join_not_found", query = query.as_str()).into_owned(),
        );
    };
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    open_channel_by_id(state, channel_id)
}

fn cmd_me(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(action) = arg else {
        return err_empty(state, t!("cmd.me_usage").into_owned());
    };
    send_chat_message(state, format!("_{action}_"), false)
}

fn cmd_attach(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(raw) = arg else {
        return err_empty(state, t!("attach.usage").into_owned());
    };
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("clipboard") || trimmed.eq_ignore_ascii_case("clip") {
        return clipboard_read_effect(state, false);
    }
    let path = expand_tilde_path(strip_matching_quotes(trimmed));
    attach_local_path(state, path, false);
    Vec::new()
}

fn err_empty(state: &mut AppState, msg: String) -> Vec<Effect> {
    state.set_error(msg);
    Vec::new()
}

pub(super) fn attach_local_path(state: &mut AppState, path: PathBuf, in_thread: bool) {
    match PendingAttachment::from_path(path) {
        Ok(attachment) => queue_attachment(state, attachment, in_thread),
        Err(err) => state.set_error(crate::i18n::format_attachment_error(&err)),
    }
}

pub(super) fn clipboard_read_effect(state: &AppState, in_thread: bool) -> Vec<Effect> {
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

fn cmd_workspace(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(query) = arg else {
        if state.servers.is_empty() {
            return Vec::new();
        }
        let selected = state
            .active_server_idx
            .min(state.servers.len().saturating_sub(1));
        state.open_overlay(Overlay::WorkspacePicker(WorkspacePickerState { selected }));
        return Vec::new();
    };

    let Some(target) = state.find_server_by_query(&query) else {
        state.set_error(t!("cmd.ws_not_found", query = query.as_str()).into_owned());
        return Vec::new();
    };
    let subdomain = target.name.clone();
    let display_name = target.display_name.clone();
    switch_to_workspace(state, subdomain, &display_name)
}
