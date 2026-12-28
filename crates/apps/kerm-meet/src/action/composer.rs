//! Room composer keyboard handling: slash completion, history recall, editing, and commands.

use kerm_meet_rt::MeetCommand;
use kerm_tui::{
    CommonComposerAction, CompletionVisibility, ComposerContext, ComposerStyle, DispatchOutcome,
    SlashInput, event::KeyEvent, parse_slash_input,
};
use rust_i18n::t;

use super::{Effect, leave_room, notify, video};
use crate::state::{AppState, Overlay};

pub(super) fn handle_room_chat_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let outcome = state.keymap.composer.dispatch(key);
    match outcome {
        DispatchOutcome::Pending(_) => Vec::new(),
        DispatchOutcome::Unmatched => apply_composer_edit(state, key),
        DispatchOutcome::Matched(CommonComposerAction::Send) => submit_chat_input(state),
        DispatchOutcome::Matched(CommonComposerAction::Newline) => {
            state.input_history.reset_navigation();
            state.composer.insert_newline();
            Vec::new()
        }
        DispatchOutcome::Matched(CommonComposerAction::ClearInput) => {
            state.input_history.reset_navigation();
            state.clear_composer();
            Vec::new()
        }
        DispatchOutcome::Matched(CommonComposerAction::HistoryPrev) => {
            step_composer_history(state, true, key)
        }
        DispatchOutcome::Matched(CommonComposerAction::HistoryNext) => {
            step_composer_history(state, false, key)
        }
    }
}

fn with_composer_ctx<R>(
    state: &mut AppState,
    f: impl FnOnce(&mut ComposerContext<'_, '_>) -> R,
) -> R {
    let placeholder = AppState::composer_placeholder();
    let style = ComposerStyle::new(&state.theme, &placeholder, state.is_composer_focused());
    let mut ctx = ComposerContext::new(
        &mut state.composer,
        &mut state.input_history,
        &mut state.completion_visibility,
        style,
    );
    f(&mut ctx)
}

fn step_composer_history(state: &mut AppState, older: bool, key: KeyEvent) -> Vec<Effect> {
    if with_composer_ctx(state, |ctx| kerm_tui::step_composer_history(ctx, older)) {
        Vec::new()
    } else {
        apply_composer_edit(state, key)
    }
}

fn apply_composer_edit(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let completions = state.slash_completions();
    with_composer_ctx(state, |ctx| {
        kerm_tui::apply_composer_fallback_key(ctx, &completions, key);
    });
    Vec::new()
}

pub(super) fn handle_composer_esc(state: &mut AppState) {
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
            state.keymap.reset_pending();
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
        "keymap" => handle_keymap_command(state, args),
        "update" => super::update::cmd_update(state, args),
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
    match kerm_tui::parse_theme_command_arg(arg) {
        kerm_tui::ThemeCommandArg::Picker => {
            state.open_theme_picker();
            Vec::new()
        }
        kerm_tui::ThemeCommandArg::Reload => vec![Effect::ReloadThemes],
        kerm_tui::ThemeCommandArg::New(raw_name) => handle_theme_new(state, raw_name),
        kerm_tui::ThemeCommandArg::Edit(explicit) => handle_theme_edit(state, explicit),
        kerm_tui::ThemeCommandArg::Auto(_) => Vec::new(),
        kerm_tui::ThemeCommandArg::Select(name) => {
            if let Some(entry) = state.theme_registry.find(name) {
                let canonical = entry.name.clone();
                state.apply_theme_name(&canonical);
                state
                    .set_info_banner(t!("theme.switched", theme = canonical.as_str()).into_owned());
                vec![Effect::SaveTheme(canonical)]
            } else {
                state.set_error_banner(
                    t!(
                        "error.unknown_theme",
                        themes = state.theme_registry.available_names()
                    )
                    .into_owned(),
                );
                Vec::new()
            }
        }
    }
}

fn handle_theme_new(state: &mut AppState, raw_name: Option<&str>) -> Vec<Effect> {
    let Some(raw_name) = raw_name else {
        state.set_error_banner(t!("theme.new_usage").into_owned());
        return Vec::new();
    };
    let Some(name) = kerm_tui::normalize_custom_theme_name(raw_name) else {
        state.set_error_banner(t!("theme.edit_invalid", name = raw_name).into_owned());
        return Vec::new();
    };
    vec![Effect::CreateTheme {
        name,
        source: state
            .theme_registry
            .active_source_palette(&state.theme_name),
    }]
}

fn handle_theme_edit(state: &mut AppState, explicit: Option<&str>) -> Vec<Effect> {
    match kerm_tui::resolve_theme_edit_target(&state.theme_registry, &state.theme_name, explicit) {
        Ok(name) => vec![Effect::EditTheme { name }],
        Err(kerm_tui::ThemeEditTargetError::BuiltInActive) => {
            let active = state.theme_name.as_str();
            state.set_error_banner(t!("theme.edit_builtin", name = active).into_owned());
            Vec::new()
        }
        Err(kerm_tui::ThemeEditTargetError::InvalidName(raw_name)) => {
            state.set_error_banner(t!("theme.edit_invalid", name = raw_name).into_owned());
            Vec::new()
        }
    }
}

fn handle_keymap_command(state: &mut AppState, arg: &str) -> Vec<Effect> {
    match kerm_tui::parse_keymap_command_arg(arg) {
        kerm_tui::KeymapCommandArg::Picker => {
            state.open_keymap_picker();
            Vec::new()
        }
        kerm_tui::KeymapCommandArg::Reload => vec![Effect::ReloadKeymaps],
        kerm_tui::KeymapCommandArg::New(raw_name) => handle_keymap_new(state, raw_name),
        kerm_tui::KeymapCommandArg::Edit(explicit) => handle_keymap_target(state, explicit, false),
        kerm_tui::KeymapCommandArg::Update(explicit) => handle_keymap_target(state, explicit, true),
        kerm_tui::KeymapCommandArg::Select(name) => {
            if let Some(entry) = state.keymap_registry.find(name) {
                let canonical = entry.name.clone();
                apply_keymap_name(state, &canonical)
            } else {
                let avail = state.keymap_registry.available_names();
                state.set_error_banner(
                    t!("keymap.unknown", keymap = name, available = avail.as_str()).into_owned(),
                );
                Vec::new()
            }
        }
    }
}

fn handle_keymap_new(state: &mut AppState, raw_name: Option<&str>) -> Vec<Effect> {
    let Some(raw_name) = raw_name else {
        state.set_error_banner(t!("keymap.new_usage").into_owned());
        return Vec::new();
    };
    let Some(name) = kerm_tui::normalize_custom_keymap_name(raw_name) else {
        state.set_error_banner(t!("keymap.edit_invalid", name = raw_name).into_owned());
        return Vec::new();
    };
    let active_entry = state.keymap_registry.find(&state.keymap_name);
    let base = active_entry.map_or(state.keymap.preset, |entry| entry.base);
    let source_overrides = active_entry
        .filter(|entry| entry.is_custom)
        .map(|entry| entry.file.clone());
    vec![Effect::CreateKeymap {
        name,
        base,
        source_overrides,
    }]
}

fn handle_keymap_target(
    state: &mut AppState,
    explicit: Option<&str>,
    is_update: bool,
) -> Vec<Effect> {
    match kerm_tui::resolve_keymap_custom_target(
        &state.keymap_registry,
        &state.keymap_name,
        explicit,
    ) {
        Ok(name) => vec![if is_update {
            Effect::UpdateKeymap { name }
        } else {
            Effect::EditKeymap { name }
        }],
        Err(kerm_tui::KeymapTargetError::BuiltInActive) => {
            let key = if is_update {
                "keymap.update_builtin"
            } else {
                "keymap.edit_builtin"
            };
            let active = state.keymap_name.as_str();
            state.set_error_banner(t!(key, name = active).into_owned());
            Vec::new()
        }
        Err(kerm_tui::KeymapTargetError::BuiltInExplicit(raw)) => {
            let key = if is_update {
                "keymap.update_builtin"
            } else {
                "keymap.edit_builtin"
            };
            state.set_error_banner(t!(key, name = raw).into_owned());
            Vec::new()
        }
        Err(kerm_tui::KeymapTargetError::InvalidName(raw_name)) => {
            state.set_error_banner(t!("keymap.edit_invalid", name = raw_name).into_owned());
            Vec::new()
        }
    }
}

pub(super) fn apply_keymap_name(state: &mut AppState, name: &str) -> Vec<Effect> {
    state.apply_keymap_name(name);
    state.set_info_banner(t!("keymap.switched", keymap = state.keymap_name.as_str()).into_owned());
    vec![Effect::SaveKeymap(state.keymap_name.clone())]
}
