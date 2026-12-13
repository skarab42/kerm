//! Room composer keyboard handling: slash completion, history recall, editing, and commands.

use crossterm::event::{KeyCode, KeyEvent};
use kerm_meet_rt::MeetCommand;
use kerm_tui::{
    CompletionVisibility, ComposerContext, ComposerKeyOutcome, ComposerStyle, SlashInput,
    ThemePreset, parse_slash_input,
};
use rust_i18n::t;

use super::{Effect, leave_room, notify, video};
use crate::state::{AppState, Overlay};

pub(super) fn handle_room_chat_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Esc {
        handle_composer_esc(state);
        return Vec::new();
    }
    let completions = state.slash_completions();
    let placeholder = AppState::composer_placeholder();
    let focused = state.is_composer_focused();
    let mut ctx = ComposerContext {
        textarea: &mut state.composer,
        history: &mut state.input_history,
        visibility: &mut state.completion_visibility,
        style: ComposerStyle::new(&state.theme, &placeholder, focused),
    };
    match kerm_tui::handle_composer_edit_key(&mut ctx, &completions, key) {
        ComposerKeyOutcome::Submit => submit_chat_input(state),
        ComposerKeyOutcome::Handled | ComposerKeyOutcome::Edited => Vec::new(),
    }
}

fn handle_composer_esc(state: &mut AppState) {
    if state.completion_visibility == CompletionVisibility::Visible
        && !state.slash_completions().is_empty()
    {
        state.completion_visibility = CompletionVisibility::Dismissed;
        return;
    }
    if state.banner.take().is_none() {
        state.input_history.reset_navigation();
        state.clear_composer();
    }
}

fn submit_chat_input(state: &mut AppState) -> Vec<Effect> {
    let raw = state.composer_text();
    let text = raw.trim().to_owned();
    state.clear_composer();
    if text.is_empty() {
        return Vec::new();
    }
    state.input_history.push(text.clone());
    match parse_slash_input(&text, crate::command::COMMAND_SPECS) {
        SlashInput::Message(body) => {
            state.clear_banner();
            state.pending_outgoing_chat = Some(body.clone());
            state.scroll_chat_to_bottom();
            vec![Effect::SendMeetCommand(MeetCommand::SendChat(body))]
        }
        SlashInput::Command { canonical, args } => handle_slash_command(state, canonical, args),
        SlashInput::Unknown(_) => {
            state.set_error_banner(t!("error.unknown_command").into_owned());
            Vec::new()
        }
    }
}

fn handle_slash_command(state: &mut AppState, canonical: &str, args: &str) -> Vec<Effect> {
    match canonical {
        "quit" => {
            state.should_quit = true;
            vec![Effect::DisconnectSession]
        }
        "leave" => leave_room(state),
        "help" => {
            state.overlay = Overlay::Help { scroll: 0 };
            state.sync_composer_focus();
            Vec::new()
        }
        "audio" => vec![Effect::LoadAudioDevices {
            generation: state.session_generation,
        }],
        "camera" => vec![Effect::LoadCameraDevices {
            generation: state.session_generation,
        }],
        "cam" => handle_cam_command(state, args),
        "video" => handle_video_command(state, args),
        "notify" => notify::cmd_notify(state, args),
        "theme" => handle_theme_command(state, args),
        _ => {
            state.set_error_banner(t!("error.unknown_command").into_owned());
            Vec::new()
        }
    }
}

fn parse_toggle_arg(arg: &str, current_enabled: bool) -> Option<bool> {
    if arg.is_empty() {
        return Some(!current_enabled);
    }
    match arg.to_ascii_lowercase().as_str() {
        "on" | "1" | "true" => Some(true),
        "off" | "0" | "false" => Some(false),
        _ => None,
    }
}

fn handle_cam_command(state: &mut AppState, arg: &str) -> Vec<Effect> {
    let Some(enabled) = parse_toggle_arg(arg, !state.local_media.video_muted) else {
        let usage = crate::command::command_usage("cam");
        state.set_error_banner(t!("error.invalid_toggle_arg", usage = usage).into_owned());
        return Vec::new();
    };
    video::set_local_camera_muted(state, !enabled)
}

fn handle_video_command(state: &mut AppState, arg: &str) -> Vec<Effect> {
    let Some(enabled) = parse_toggle_arg(arg, state.video_enabled) else {
        let usage = crate::command::command_usage("video");
        state.set_error_banner(t!("error.invalid_toggle_arg", usage = usage).into_owned());
        return Vec::new();
    };
    video::set_video_enabled(state, enabled)
}

fn handle_theme_command(state: &mut AppState, arg: &str) -> Vec<Effect> {
    if arg.is_empty() {
        state.open_theme_picker();
        return Vec::new();
    }
    if let Some(preset) = ThemePreset::parse_name(arg) {
        state.set_theme(preset);
        state.clear_banner();
        vec![Effect::SaveTheme(preset)]
    } else {
        state.set_error_banner(
            t!(
                "error.unknown_theme",
                themes = ThemePreset::available_names()
            )
            .into_owned(),
        );
        Vec::new()
    }
}
