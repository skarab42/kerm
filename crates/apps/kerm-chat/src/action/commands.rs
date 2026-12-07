//! Composer submission and IRC slash-command execution.

use std::path::PathBuf;

use kerm_chat_api::models::user::PresenceState;
use kerm_tui::ThemePreset;
use rust_i18n::t;

use super::{Effect, workspace::open_selected_channel};
use crate::{
    attachments::{
        PendingAttachment, expand_tilde_path, format_byte_size, parse_dropped_file_path,
        strip_matching_quotes,
    },
    command::{ParsedInput, SlashCommand, parse_input},
    state::{
        AppState, FocusPane, LoadStatus, Overlay, StatusPickerState, ThemePickerState,
        WorkspacePickerState,
    },
};

pub(super) fn submit_composer_message(state: &mut AppState) -> Vec<Effect> {
    let raw = state.composer.lines().join("\n");
    let trimmed = raw.trim();
    if trimmed.is_empty() && state.pending_attachments.is_empty() {
        return Vec::new();
    }
    if state.editing_post.as_ref().is_some_and(|e| !e.in_thread)
        && let Some(editing) = state.editing_post.take()
    {
        return submit_composer_edit(state, editing, trimmed);
    }
    if trimmed.is_empty() {
        state.clear_composer();
        state.clear_banner();
        return send_chat_message(state, String::new());
    }
    if let Some(path) = parse_dropped_file_path(trimmed) {
        state.clear_composer();
        attach_local_path(state, path, false);
        return Vec::new();
    }
    let parsed = parse_input(trimmed);
    let save_command = matches!(parsed, ParsedInput::Command(_));
    state.input_history.push(trimmed.to_owned());
    state.clear_composer();
    state.clear_banner();

    let mut effects = match parsed {
        ParsedInput::Message(message) => send_chat_message(state, message),
        ParsedInput::Command(cmd) => execute_slash_command(state, cmd),
        ParsedInput::UnknownCommand(cmd) => {
            state.set_error(t!("cmd.unknown", cmd = cmd.as_str()).into_owned());
            Vec::new()
        }
    };
    if save_command {
        effects.push(Effect::SaveCommandHistory(
            state.input_history.persistable_commands(),
        ));
    }
    effects
}

fn submit_composer_edit(
    state: &mut AppState,
    editing: crate::state::EditingPost,
    trimmed: &str,
) -> Vec<Effect> {
    if trimmed.is_empty() {
        state.editing_post = Some(editing);
        return Vec::new();
    }
    let message = trimmed.to_owned();
    state.clear_composer();
    state.clear_banner();
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::EditPost {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        post_id: editing.post_id,
        message,
    }]
}

fn send_chat_message(state: &mut AppState, message: String) -> Vec<Effect> {
    let Some(channel_id) = state.active_channel_id else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    state.scroll_from_bottom = 0;

    let attachments = std::mem::take(&mut state.pending_attachments);
    if !attachments.is_empty() {
        return vec![Effect::SendMessageWithAttachments {
            generation: state.workspace_generation,
            subdomain,
            channel_id,
            root_post_id: None,
            message,
            attachments,
        }];
    }

    vec![Effect::SendMessage {
        generation: state.workspace_generation,
        subdomain,
        channel_id,
        message,
    }]
}

fn execute_slash_command(state: &mut AppState, cmd: SlashCommand) -> Vec<Effect> {
    match cmd {
        SlashCommand::Join(arg) => cmd_join(state, arg),
        SlashCommand::Msg { target, text } => cmd_msg(state, target, text),
        SlashCommand::Me(arg) => cmd_me(state, arg),
        SlashCommand::Attach(arg) => cmd_attach(state, arg),
        SlashCommand::Workspace(arg) => cmd_workspace(state, arg),
        SlashCommand::Theme(arg) => cmd_theme(state, arg),
        SlashCommand::Status(arg) => cmd_status(state, arg),
        SlashCommand::Clear => {
            state.clear_local_posts();
            state.set_info(t!("cmd.cleared").into_owned());
            Vec::new()
        }
        SlashCommand::Help => {
            state.overlay = Overlay::Help;
            state.sync_composer_focus();
            Vec::new()
        }
        SlashCommand::Quit => {
            state.should_quit = true;
            Vec::new()
        }
    }
}

fn cmd_join(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(query) = arg else {
        state.set_error(t!("cmd.join_usage").into_owned());
        return Vec::new();
    };
    let Some(channel_id) = state.find_channel_by_query(&query) else {
        state.set_error(t!("cmd.join_not_found", query = query.as_str()).into_owned());
        return Vec::new();
    };
    state.select_channel_by_id(channel_id);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    open_selected_channel(state)
}

fn cmd_msg(state: &mut AppState, target: Option<String>, text: Option<String>) -> Vec<Effect> {
    let Some(user) = target else {
        state.set_error(t!("cmd.msg_usage").into_owned());
        return Vec::new();
    };
    let Some(dm_id) = state.find_dm_by_user(&user) else {
        state.set_error(t!("cmd.msg_not_found", user = user.as_str()).into_owned());
        return Vec::new();
    };
    state.select_channel_by_id(dm_id);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    let mut effects = open_selected_channel(state);
    if let (Some(message), Some(server)) = (text, state.active_server()) {
        effects.push(Effect::SendMessage {
            generation: state.workspace_generation,
            subdomain: server.name.clone(),
            channel_id: dm_id,
            message,
        });
    }
    effects
}

fn cmd_me(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(action) = arg else {
        state.set_error(t!("cmd.me_usage").into_owned());
        return Vec::new();
    };
    send_chat_message(state, format!("_{action}_"))
}

fn cmd_attach(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(raw) = arg else {
        state.set_error(t!("attach.usage").into_owned());
        return Vec::new();
    };
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("clipboard") || trimmed.eq_ignore_ascii_case("clip") {
        return vec![Effect::ReadClipboardImage { in_thread: false }];
    }
    let path = expand_tilde_path(strip_matching_quotes(trimmed));
    attach_local_path(state, path, false);
    Vec::new()
}

pub(super) fn attach_local_path(state: &mut AppState, path: PathBuf, in_thread: bool) {
    match PendingAttachment::from_path(path) {
        Ok(attachment) => queue_attachment(state, attachment, in_thread),
        Err(err) => state.set_error(err),
    }
}

pub(super) fn handle_clipboard_image_read(
    state: &mut AppState,
    in_thread: bool,
    result: Result<Option<PendingAttachment>, String>,
) -> Vec<Effect> {
    match result {
        Ok(Some(attachment)) => queue_attachment(state, attachment, in_thread),
        Ok(None) => state.set_info(t!("attach.clipboard_empty").into_owned()),
        Err(err) => state.set_error(err),
    }
    Vec::new()
}

fn queue_attachment(state: &mut AppState, attachment: PendingAttachment, in_thread: bool) {
    let name = attachment.filename.clone();
    let size = format_byte_size(attachment.size);
    if in_thread && let Some(thread) = state.thread.as_deref_mut() {
        thread.pending_attachments.push(attachment);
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
        state.overlay = Overlay::WorkspacePicker(WorkspacePickerState { selected });
        state.sync_composer_focus();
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

pub(super) fn switch_to_workspace(
    state: &mut AppState,
    subdomain: kerm_chat_api::Subdomain,
    display_name: &str,
) -> Vec<Effect> {
    if state
        .active_server()
        .is_some_and(|active| active.name == subdomain)
    {
        state.set_info(t!("cmd.ws_already_active", name = display_name).into_owned());
        return Vec::new();
    }

    let generation = state.next_workspace_generation();
    state.load_status = LoadStatus::LoadingWorkspace;
    state.clear_local_posts();
    state.set_info(t!("cmd.ws_switching", name = display_name).into_owned());
    vec![Effect::SwitchWorkspace {
        subdomain,
        generation,
    }]
}

fn cmd_theme(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(name) = arg else {
        state.overlay = Overlay::ThemePicker(ThemePickerState::open(state.theme_preset));
        state.sync_composer_focus();
        return Vec::new();
    };
    let available = ThemePreset::available_names();
    let Some(preset) = ThemePreset::parse_name(&name) else {
        state.set_error(
            t!(
                "cmd.theme_unknown",
                theme = name.as_str(),
                available = available.as_str()
            )
            .into_owned(),
        );
        return Vec::new();
    };
    state.apply_theme(preset);
    state.set_info(t!("cmd.theme_switched", theme = preset.as_str()).into_owned());
    vec![Effect::SaveTheme(preset)]
}

fn cmd_status(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(raw) = arg else {
        let current = state.me.as_ref().and_then(|me| state.statuses.get(&me.id));
        state.overlay = Overlay::StatusPicker(StatusPickerState::open(current));
        state.sync_composer_focus();
        return Vec::new();
    };
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("clear") {
        return emit_clear_custom_status(state);
    }
    if let Some(status) = PresenceState::parse_standard(trimmed) {
        return emit_status_update(state, status);
    }
    if let Some(custom) = parse_custom_status_arg(trimmed) {
        if custom.is_empty() {
            state.set_error(t!("cmd.custom_status_usage").into_owned());
            return Vec::new();
        }
        return emit_set_custom_status(state, custom);
    }
    state.set_error(t!("cmd.status_unknown", status = trimmed).into_owned());
    Vec::new()
}

fn parse_custom_status_arg(raw: &str) -> Option<kerm_chat_api::models::user::CustomStatus> {
    let body = if let Some(rest) = raw
        .strip_prefix("custom")
        .filter(|r| r.is_empty() || r.starts_with(char::is_whitespace))
    {
        rest.trim()
    } else if raw.starts_with(':') {
        raw
    } else {
        return None;
    };

    if let Some(after_open) = body.strip_prefix(':')
        && let Some((code, rest)) = after_open.split_once(':')
        && !code.is_empty()
        && !code.contains(char::is_whitespace)
    {
        return Some(kerm_chat_api::models::user::CustomStatus {
            emoji: code.to_owned(),
            text: rest.trim().to_owned(),
        });
    }

    Some(kerm_chat_api::models::user::CustomStatus {
        emoji: "speech_balloon".to_owned(),
        text: body.to_owned(),
    })
}

fn emit_set_custom_status(
    state: &AppState,
    status: kerm_chat_api::models::user::CustomStatus,
) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::SetCustomStatus {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        status,
    }]
}

pub(super) fn emit_clear_custom_status(state: &AppState) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::ClearCustomStatus {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
    }]
}

pub(super) fn emit_status_update(state: &AppState, status: PresenceState) -> Vec<Effect> {
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    vec![Effect::UpdateStatus {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        user_id: me.id,
        status,
    }]
}
