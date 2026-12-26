//! Unified composer target resolution, message submission, and slash-command routing.

use kerm_chat_core::{
    PostLengthStatus,
    attachments::parse_dropped_file_path,
    check_post_length,
    scheduled::{ScheduleCommandArg, parse_schedule_command_arg_now},
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    DraftClearPolicy, Effect, PostEffect, SendAttachmentsParams, SessionEffect,
    attach::attach_local_path, commands::execute_slash_command,
    messages_input::jump_to_live_bottom,
};
use crate::{
    command::{DomainSlashCommand, ParsedInput, SlashCommand, parse_input},
    state::AppState,
};

/// Originating composer for submission and slash-command execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ComposerTarget {
    Channel,
    Thread {
        channel_id: Uuid,
        root_post_id: Uuid,
    },
}

impl ComposerTarget {
    pub(super) const fn in_thread(self) -> bool {
        matches!(self, Self::Thread { .. })
    }

    pub(super) const fn root_id(self) -> Option<Uuid> {
        match self {
            Self::Channel => None,
            Self::Thread { root_post_id, .. } => Some(root_post_id),
        }
    }

    pub(super) const fn channel_id(self, state: &AppState) -> Option<Uuid> {
        match self {
            Self::Channel => state.active_channel_id,
            Self::Thread { channel_id, .. } => Some(channel_id),
        }
    }

    pub(super) fn command_target(self, state: &AppState) -> Option<(Uuid, Option<Uuid>)> {
        self.channel_id(state).map(|ch| (ch, self.root_id()))
    }
}

/// Submits the main (`in_thread = false`) or open thread (`in_thread = true`) composer,
/// handling active edits, dropped files, local/server slash commands, and plain messages.
pub(super) fn submit_composer(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    let Some((target, raw, has_attachments)) = read_composer_submission(state, in_thread) else {
        return Vec::new();
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() && !has_attachments {
        return Vec::new();
    }
    if let Some(effects) = super::composer_input::try_submit_active_edit(state, in_thread, trimmed)
    {
        return effects;
    }
    if trimmed.is_empty() {
        return send_empty_with_attachments(state, target);
    }
    if let Some(path) = parse_dropped_file_path(trimmed) {
        if state.is_composer_read_only(in_thread) {
            state.set_error(t!("composer.deactivated_dm_blocked").into_owned());
            return Vec::new();
        }
        clear_composer_for(state, in_thread);
        attach_local_path(state, path, in_thread);
        return Vec::new();
    }
    dispatch_parsed_input(state, target, trimmed)
}

fn read_composer_submission(
    state: &AppState,
    in_thread: bool,
) -> Option<(ComposerTarget, String, bool)> {
    if in_thread {
        let thread = state.thread.as_deref()?;
        Some((
            ComposerTarget::Thread {
                channel_id: thread.session.channel_id,
                root_post_id: thread.session.root_post_id,
            },
            thread.composer.lines().join("\n"),
            !thread.session.pending_attachments.is_empty(),
        ))
    } else {
        Some((
            ComposerTarget::Channel,
            state.composer.lines().join("\n"),
            !state.pending_attachments.is_empty(),
        ))
    }
}

fn clear_composer_for(state: &mut AppState, in_thread: bool) {
    if in_thread {
        state.clear_thread_composer();
    } else {
        state.clear_composer();
    }
}

fn reject_if_deactivated_dm(state: &mut AppState, channel_id: Option<Uuid>) -> bool {
    let blocked = channel_id.is_some_and(|id| state.is_channel_deactivated_dm(id));
    if blocked {
        state.set_error(t!("composer.deactivated_dm_blocked").into_owned());
    }
    blocked
}

fn send_empty_with_attachments(state: &mut AppState, target: ComposerTarget) -> Vec<Effect> {
    if reject_if_deactivated_dm(state, target.channel_id(state)) {
        return Vec::new();
    }
    match target {
        ComposerTarget::Channel => {
            state.clear_composer();
            state.clear_banner();
            send_chat_message(state, String::new(), true)
        }
        ComposerTarget::Thread {
            channel_id,
            root_post_id,
        } => super::thread_composer::send_thread_reply(
            state,
            (channel_id, root_post_id),
            String::new(),
            String::new(),
            true,
        ),
    }
}

fn dispatch_parsed_input(
    state: &mut AppState,
    target: ComposerTarget,
    trimmed: &str,
) -> Vec<Effect> {
    let parsed = parse_input(trimmed);
    if let ParsedInput::Message(message) = parsed {
        return dispatch_plain_message(state, target, trimmed, message);
    }
    if !validate_slash_post_length(state, &parsed) {
        return Vec::new();
    }
    let save_command = matches!(&parsed, ParsedInput::Command(cmd) if cmd.is_persistable());
    if target.in_thread()
        && let Some(thread) = state.thread.as_deref_mut()
    {
        thread.input_history.push(trimmed.to_owned());
    }
    if !target.in_thread() || save_command {
        state.input_history.push(trimmed.to_owned());
    }
    clear_composer_for(state, target.in_thread());
    state.clear_banner();

    let mut effects = match parsed {
        ParsedInput::Command(cmd) => execute_slash_command(state, target, cmd),
        ParsedInput::UnknownCommand(cmd) => super::server_cmd::handle_unknown_command(
            state,
            target.command_target(state),
            trimmed,
            cmd,
        ),
        ParsedInput::Message(_) => Vec::new(),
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

/// Validates that `text` does not exceed the workspace `MaxPostSize` limit, setting a localized
/// error banner and returning `false` when exceeded.
pub(super) fn ensure_post_length_within_limit(state: &mut AppState, text: &str) -> bool {
    if let PostLengthStatus::Exceeded {
        current,
        max,
        over_by,
    } = check_post_length(text, state.max_post_size)
    {
        let msg = t!(
            "composer.length_exceeded_error",
            current = current,
            max = max,
            over_by = over_by
        );
        state.set_error(msg.into_owned());
        return false;
    }
    true
}

fn validate_slash_post_length(state: &mut AppState, parsed: &ParsedInput) -> bool {
    let ParsedInput::Command(SlashCommand::Domain(cmd)) = parsed else {
        return true;
    };
    match cmd {
        DomainSlashCommand::Schedule(Some(arg)) => match parse_schedule_command_arg_now(arg) {
            Ok(ScheduleCommandArg::TimeAndMessage { message, .. }) => {
                ensure_post_length_within_limit(state, &message)
            }
            _ => true,
        },
        DomainSlashCommand::Me(Some(action)) if !action.is_empty() => {
            ensure_post_length_within_limit(state, &format!("_{action}_"))
        }
        DomainSlashCommand::Msg {
            text: Some(text), ..
        } => ensure_post_length_within_limit(state, text),
        _ => true,
    }
}

fn dispatch_plain_message(
    state: &mut AppState,
    target: ComposerTarget,
    raw_trimmed: &str,
    message: String,
) -> Vec<Effect> {
    if reject_if_deactivated_dm(state, target.channel_id(state))
        || !ensure_post_length_within_limit(state, &message)
    {
        return Vec::new();
    }
    if let Some(effects) = super::broadcast_confirm::maybe_intercept_broadcast_send(
        state,
        target,
        raw_trimmed,
        &message,
    ) {
        return effects;
    }
    execute_plain_message_send(state, target, raw_trimmed, message)
}

pub(super) fn execute_plain_message_send(
    state: &mut AppState,
    target: ComposerTarget,
    raw_trimmed: &str,
    message: String,
) -> Vec<Effect> {
    match target {
        ComposerTarget::Channel => {
            state.input_history.push(raw_trimmed.to_owned());
            state.clear_composer();
            state.clear_banner();
            send_chat_message(state, message, true)
        }
        ComposerTarget::Thread {
            channel_id,
            root_post_id,
        } => super::thread_composer::send_thread_reply(
            state,
            (channel_id, root_post_id),
            message,
            raw_trimmed.to_owned(),
            true,
        ),
    }
}

pub(super) fn send_chat_message(
    state: &mut AppState,
    message: String,
    clears_draft: bool,
) -> Vec<Effect> {
    let (Some(channel_id), Some(subdomain)) = (
        state.active_channel_id,
        state.active_server().map(|s| s.name.clone()),
    ) else {
        return Vec::new();
    };
    if reject_if_deactivated_dm(state, Some(channel_id))
        || !ensure_post_length_within_limit(state, &message)
    {
        return Vec::new();
    }
    state.clear_unread_divider();
    let mut effects = if state.is_detached_from_live_tail() {
        jump_to_live_bottom(state)
    } else {
        state.stream.scroll_from_bottom.set(0);
        Vec::new()
    };

    let draft_policy = channel_draft_clear_policy(state, channel_id, clears_draft);
    let priority = std::mem::take(&mut state.composer_priority).to_api_priority();
    let attachments = std::mem::take(&mut state.pending_attachments);
    let generation = state.workspace_generation;
    let send = if attachments.is_empty() {
        PostEffect::SendMessage {
            generation,
            subdomain,
            channel_id,
            message,
            priority,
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
            priority,
            draft_policy,
        })
    };
    effects.push(Effect::Post(send));
    effects
}

fn channel_draft_clear_policy(
    state: &mut AppState,
    channel_id: Uuid,
    clears_draft: bool,
) -> DraftClearPolicy {
    if !clears_draft {
        return DraftClearPolicy::Keep;
    }
    let snapshot = state.draft_message(channel_id, None).map(str::to_owned);
    if snapshot.is_some() {
        state.drafts.protected_channel_draft = Some(channel_id);
    }
    DraftClearPolicy::IfUnchanged(snapshot)
}
