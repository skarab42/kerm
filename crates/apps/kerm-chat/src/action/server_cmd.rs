//! Server-side slash-command dispatch and response/error TEA reducers.

use kerm_chat_api::models::command::CommandResponse;
use kerm_chat_core::{
    command::is_execution_blocked_web_only, messages::build_ephemeral_command_post,
};
use kerm_tui::sanitize_terminal_text;
use rust_i18n::t;
use uuid::Uuid;

use super::{Effect, PostEffect, QueryEffect, WorkspaceAction, params::ExecuteCommandParams};
use crate::state::{AppState, MainView};

pub(super) fn handle_unknown_command(
    state: &mut AppState,
    target: Option<(Uuid, Option<Uuid>)>,
    trimmed: &str,
    cmd_token: String,
) -> Vec<Effect> {
    if cmd_token == "/" {
        state.set_error(t!("cmd.unknown", cmd = cmd_token.as_str()).into_owned());
        return Vec::new();
    }
    if is_execution_blocked_web_only(&cmd_token) {
        state.set_error(t!("cmd.web_only", cmd = cmd_token.as_str()).into_owned());
        return Vec::new();
    }
    if cmd_token.eq_ignore_ascii_case("/leave")
        && target.is_some_and(|(_, root_id)| root_id.is_some())
    {
        state.set_error(t!("cmd.leave_in_thread_unsupported").into_owned());
        return Vec::new();
    }
    let (Some((channel_id, root_id)), Some(server)) = (target, state.active_server()) else {
        return Vec::new();
    };
    vec![Effect::Post(PostEffect::ExecuteCommand(
        ExecuteCommandParams {
            generation: state.workspace_generation,
            subdomain: server.name.clone(),
            team_id: server.effective_team_id(),
            channel_id,
            root_id,
            command: trimmed.to_owned(),
            command_name: cmd_token,
        },
    ))]
}

pub(super) fn apply_command_executed(
    state: &mut AppState,
    generation: u64,
    target: (Uuid, Option<Uuid>),
    command_name: &str,
    response: &CommandResponse,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if is_command_target_visible(state, target) {
        apply_command_response(state, target, command_name, response);
    }

    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::Query(QueryEffect::RefreshChannels {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        team_id: server.effective_team_id(),
    })]
}

fn is_command_target_visible(
    state: &AppState,
    (channel_id, root_id): (Uuid, Option<Uuid>),
) -> bool {
    root_id.map_or_else(
        || state.main_view == MainView::Channel && state.active_channel_id == Some(channel_id),
        |root_post_id| {
            state.main_view != MainView::Drafts
                && state.thread.as_deref().is_some_and(|t| {
                    t.session.channel_id == channel_id && t.session.root_post_id == root_post_id
                })
        },
    )
}

fn apply_command_response(
    state: &mut AppState,
    (channel_id, root_id): (Uuid, Option<Uuid>),
    command_name: &str,
    response: &CommandResponse,
) {
    if let Some(post) = build_ephemeral_command_post(
        channel_id,
        root_id,
        response,
        crate::format::current_unix_ms(),
    ) {
        state.inject_ephemeral_post(post);
        return;
    }
    let clean_goto = sanitize_terminal_text(&response.goto_location);
    let goto = clean_goto.trim();
    let trigger = response.trigger_id.trim();
    if !goto.is_empty() {
        state.set_info(t!("cmd.server_goto", url = goto).into_owned());
    } else if !trigger.is_empty() {
        state.set_info(t!("cmd.server_dialog_unsupported", cmd = command_name).into_owned());
    }
}

pub(super) fn apply_command_failed(
    state: &mut AppState,
    generation: u64,
    command_name: &str,
    not_found: bool,
    message: &str,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    if not_found {
        state.set_error(t!("cmd.unknown", cmd = command_name).into_owned());
    } else {
        state.set_error(t!("cmd.server_failed", cmd = command_name, detail = message).into_owned());
    }
    Vec::new()
}

pub(super) fn reduce_server_cmd_or_config(
    state: &mut AppState,
    action: WorkspaceAction,
) -> Vec<Effect> {
    match action {
        WorkspaceAction::CommandExecuted {
            generation,
            channel_id,
            root_id,
            command_name,
            response,
        } => apply_command_executed(
            state,
            generation,
            (channel_id, root_id),
            &command_name,
            &response,
        ),
        WorkspaceAction::CommandFailed {
            generation,
            command_name,
            not_found,
            message,
        } => apply_command_failed(state, generation, &command_name, not_found, &message),
        other => super::status_cmd::apply_config_workspace_action(state, other),
    }
}
