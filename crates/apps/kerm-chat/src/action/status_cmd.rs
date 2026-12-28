//! `/status` slash command execution and presence / custom-status effect builders.

use kerm_chat_api::models::user::{CustomStatus, PresenceState, UserStatus};
use kerm_chat_core::lookup::{StatusCommandArg, parse_status_command_arg};
use kerm_tui::{
    AutoThemeArg, BannerKind, ThemeCommandArg, ThemeEditTargetError, ThemeFileOutcome,
    normalize_custom_theme_name, parse_theme_command_arg, resolve_theme_edit_target,
};
use rust_i18n::t;

use super::{Effect, SessionEffect, StatusEffect, WorkspaceAction, keymap_cmd};
use crate::{
    format::presence_label,
    state::{AppState, MouseCapture, Overlay, StatusPickerState, ThemePickerState},
};

pub(super) fn cmd_status(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    match parse_status_command_arg(arg.unwrap_or("")) {
        StatusCommandArg::OpenPicker => {
            let current = state.me.as_ref().and_then(|me| state.statuses.get(&me.id));
            state.open_overlay(Overlay::StatusPicker(StatusPickerState::open(current)));
            Vec::new()
        }
        StatusCommandArg::Presence(status) => emit_status_update(state, status),
        StatusCommandArg::ClearCustom => emit_clear_custom_status(state),
        StatusCommandArg::CustomUsage => {
            state.set_error(t!("cmd.custom_status_usage").into_owned());
            Vec::new()
        }
        StatusCommandArg::SetCustom(custom) => emit_set_custom_status(state, custom),
        StatusCommandArg::Unknown(trimmed) => {
            state.set_error(t!("cmd.status_unknown", status = trimmed).into_owned());
            Vec::new()
        }
    }
}

fn emit_set_custom_status(state: &AppState, status: CustomStatus) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::Status(StatusEffect::SetCustom {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        status,
    })]
}

pub(super) fn emit_clear_custom_status(state: &AppState) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::Status(StatusEffect::ClearCustom {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
    })]
}

pub(super) fn emit_status_update(state: &AppState, status: PresenceState) -> Vec<Effect> {
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    vec![Effect::Status(StatusEffect::Update {
        generation: state.workspace_generation,
        subdomain: server.name.clone(),
        user_id: me.id,
        status,
    })]
}

pub(super) fn cmd_theme(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    let raw = arg.unwrap_or("");
    match parse_theme_command_arg(raw) {
        ThemeCommandArg::Picker => {
            state.open_overlay(Overlay::ThemePicker(ThemePickerState::open(
                &state.theme_name,
                &state.theme_registry,
            )));
            Vec::new()
        }
        ThemeCommandArg::Reload => vec![Effect::Session(SessionEffect::ReloadThemes)],
        ThemeCommandArg::New(raw_name) => handle_theme_new_cmd(state, raw_name),
        ThemeCommandArg::Edit(explicit) => handle_theme_edit_cmd(state, explicit),
        ThemeCommandArg::Auto(auto_arg) => handle_theme_auto_cmd(state, auto_arg),
        ThemeCommandArg::Select(name) => handle_theme_select_cmd(state, name),
    }
}

fn handle_theme_select_cmd(state: &mut AppState, name: &str) -> Vec<Effect> {
    let Some(entry) = state.theme_registry.find(name) else {
        let avail = state.theme_registry.available_names();
        let msg = t!(
            "cmd.theme_unknown",
            theme = name,
            available = avail.as_str()
        );
        state.set_error(msg.into_owned());
        return Vec::new();
    };
    let canonical = entry.name.clone();
    apply_theme_name_cmd(state, &canonical)
}

fn handle_theme_new_cmd(state: &mut AppState, raw_name: Option<&str>) -> Vec<Effect> {
    let Some(raw_name) = raw_name else {
        state.set_error(t!("cmd.theme_new_usage").into_owned());
        return Vec::new();
    };
    let Some(name) = normalize_custom_theme_name(raw_name) else {
        state.set_error(t!("cmd.theme_edit_invalid", name = raw_name).into_owned());
        return Vec::new();
    };
    vec![Effect::Session(SessionEffect::CreateTheme {
        name,
        source: state.theme_registry.active_source_palette_for_scheme(
            &state.theme_name,
            state.theme_auto,
            state.detected_color_scheme,
        ),
    })]
}

fn handle_theme_edit_cmd(state: &mut AppState, explicit: Option<&str>) -> Vec<Effect> {
    match resolve_theme_edit_target(&state.theme_registry, &state.theme_name, explicit) {
        Ok(name) => vec![Effect::Session(SessionEffect::EditTheme { name })],
        Err(ThemeEditTargetError::BuiltInActive) => {
            let active = state.theme_name.as_str();
            state.set_error(t!("cmd.theme_edit_builtin", name = active).into_owned());
            Vec::new()
        }
        Err(ThemeEditTargetError::InvalidName(raw_name)) => {
            state.set_error(t!("cmd.theme_edit_invalid", name = raw_name).into_owned());
            Vec::new()
        }
    }
}

fn handle_theme_auto_cmd(state: &mut AppState, arg: AutoThemeArg<'_>) -> Vec<Effect> {
    let resolved = match state.theme_registry.apply_auto_arg(
        &state.theme_name,
        arg,
        &mut state.theme_auto,
        (state.detected_color_scheme, state.theme.monochrome),
    ) {
        Ok(resolved) => resolved,
        Err(raw) => {
            state.set_error(t!("cmd.theme_auto_invalid", arg = raw).into_owned());
            return Vec::new();
        }
    };
    state.set_resolved_theme(resolved);
    let key = if state.theme_auto {
        "cmd.theme_auto_on"
    } else {
        "cmd.theme_auto_off"
    };
    state.set_info(t!(key).into_owned());
    vec![Effect::Session(SessionEffect::SaveTheme {
        name: state.theme_name.clone(),
        auto: state.theme_auto,
    })]
}

pub(super) fn apply_theme_name_cmd(state: &mut AppState, name: &str) -> Vec<Effect> {
    let resolved = state.theme_registry.select_for_scheme(
        name,
        &mut state.theme_auto,
        state.detected_color_scheme,
        state.theme.monochrome,
    );
    state.set_resolved_theme(resolved);
    state.set_info(t!("cmd.theme_switched", theme = state.theme_name.as_str()).into_owned());
    vec![Effect::Session(SessionEffect::SaveTheme {
        name: state.theme_name.clone(),
        auto: state.theme_auto,
    })]
}

pub(super) fn apply_config_workspace_action(
    state: &mut AppState,
    action: WorkspaceAction,
) -> Vec<Effect> {
    match action {
        WorkspaceAction::KeymapsReloaded(registry) => {
            let count = registry.custom_count();
            state.reload_keymaps(registry);
            state.set_info(t!("cmd.keymap_reloaded", count = count).into_owned());
            Vec::new()
        }
        WorkspaceAction::KeymapFileResult(outcome) => {
            keymap_cmd::apply_keymap_file_result(state, outcome)
        }
        WorkspaceAction::ThemesReloaded(registry) => {
            let count = registry.custom_count();
            state.reload_themes(registry);
            state.set_info(t!("cmd.theme_reloaded", count = count).into_owned());
            Vec::new()
        }
        WorkspaceAction::ThemeFileResult(outcome) => apply_theme_file_result(state, outcome),
        WorkspaceAction::Update(event) => {
            let modal = match &mut state.overlay {
                Overlay::Update(m) => Some(m),
                _ => None,
            };
            kerm_tui::apply_update_event(
                state.update_check,
                &mut state.available_update_version,
                modal,
                event,
            );
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn apply_theme_file_result(state: &mut AppState, mut outcome: ThemeFileOutcome) -> Vec<Effect> {
    let activated = if let ThemeFileOutcome::Created { name, registry, .. } = &mut outcome {
        state.theme_registry =
            kerm_tui::ThemeRegistry::from_palette_registry(std::mem::take(registry));
        state.apply_theme_name(name);
        Some(state.theme_name.clone())
    } else {
        None
    };
    let (kind, suffix, val) = kerm_tui::theme_file_outcome_banner_parts(outcome);
    let key = format!("cmd.theme_{suffix}");
    let msg = t!(
        &key,
        path = val.as_str(),
        name = val.as_str(),
        detail = val.as_str()
    )
    .into_owned();
    if kind == BannerKind::Info {
        state.set_info(msg);
    } else {
        state.set_error(msg);
    }
    activated.map_or_else(Vec::new, |name| {
        vec![Effect::Session(SessionEffect::SaveTheme {
            name,
            auto: state.theme_auto,
        })]
    })
}

pub(super) fn cmd_mouse(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    let enabled = match arg.map(str::trim) {
        None | Some("") => !state.mouse_capture.is_enabled(),
        Some(raw) if raw.eq_ignore_ascii_case("on") => true,
        Some(raw) if raw.eq_ignore_ascii_case("off") => false,
        Some(_) => {
            state.set_error(t!("cmd.mouse_usage").into_owned());
            return Vec::new();
        }
    };
    state.mouse_capture = MouseCapture::from_bool(enabled);
    let notice = if enabled {
        t!("cmd.mouse_enabled")
    } else {
        t!("cmd.mouse_disabled")
    };
    state.set_info(notice.into_owned());
    vec![Effect::Session(SessionEffect::SetMouseCapture(enabled))]
}

pub(super) fn apply_status_updated(
    state: &mut AppState,
    generation: u64,
    updated: UserStatus,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let label = presence_label(&updated.status);
    state.statuses.insert(updated.user_id, updated.status);
    state.rebuild_sidebar();
    state.set_info(t!("cmd.status_updated", status = label.as_str()).into_owned());
    Vec::new()
}

pub(super) fn apply_custom_status_updated(
    state: &mut AppState,
    generation: u64,
    status: Option<CustomStatus>,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let msg = if status.is_some() {
        t!("cmd.custom_status_updated").into_owned()
    } else {
        t!("cmd.custom_status_cleared").into_owned()
    };
    state.my_custom_status = status;
    state.set_info(msg);
    Vec::new()
}
