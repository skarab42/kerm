//! `/status` slash command execution and presence / custom-status effect builders.

use kerm_chat_api::models::user::{CustomStatus, PresenceState};
use kerm_tui::{KeymapPreset, ThemePreset};
use rust_i18n::t;

use super::{Effect, SessionEffect, StatusEffect};
use crate::state::{
    AppState, KeymapPickerState, MouseCapture, Overlay, StatusPickerState, ThemePickerState,
};

pub(super) fn cmd_status(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(raw) = arg else {
        let current = state.me.as_ref().and_then(|me| state.statuses.get(&me.id));
        state.open_overlay(Overlay::StatusPicker(StatusPickerState::open(current)));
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

fn parse_custom_status_arg(raw: &str) -> Option<CustomStatus> {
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
        return Some(CustomStatus {
            emoji: code.to_owned(),
            text: rest.trim().to_owned(),
        });
    }

    Some(CustomStatus {
        emoji: "speech_balloon".to_owned(),
        text: body.to_owned(),
    })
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

pub(super) fn cmd_theme(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(name) = arg else {
        state.open_overlay(Overlay::ThemePicker(ThemePickerState::open(
            state.theme_preset,
        )));
        return Vec::new();
    };
    let avail = ThemePreset::available_names();
    let Some(preset) = ThemePreset::parse_name(&name) else {
        let msg = t!(
            "cmd.theme_unknown",
            theme = name.as_str(),
            available = avail.as_str()
        );
        state.set_error(msg.into_owned());
        return Vec::new();
    };
    apply_theme_preset(state, preset)
}

pub(super) fn apply_theme_preset(state: &mut AppState, preset: ThemePreset) -> Vec<Effect> {
    state.apply_theme(preset);
    state.set_info(t!("cmd.theme_switched", theme = preset.as_str()).into_owned());
    vec![Effect::Session(SessionEffect::SaveTheme(preset))]
}

pub(super) fn cmd_keymap(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(raw) = arg else {
        state.open_overlay(Overlay::KeymapPicker(KeymapPickerState::open(
            state.keymap.preset,
        )));
        return Vec::new();
    };
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("edit") {
        return vec![Effect::Session(SessionEffect::EditKeymap)];
    }
    if trimmed.eq_ignore_ascii_case("reload") {
        return vec![Effect::Session(SessionEffect::ReloadKeymap)];
    }
    let avail = KeymapPreset::available_names();
    let Some(preset) = KeymapPreset::parse_name(trimmed) else {
        let msg = t!(
            "cmd.keymap_unknown",
            keymap = trimmed,
            available = avail.as_str()
        );
        state.set_error(msg.into_owned());
        return Vec::new();
    };
    apply_keymap_preset(state, preset)
}

pub(super) fn apply_keymap_preset(state: &mut AppState, preset: KeymapPreset) -> Vec<Effect> {
    state.apply_keymap(preset);
    state.set_info(t!("cmd.keymap_switched", keymap = preset.as_str()).into_owned());
    vec![Effect::Session(SessionEffect::SaveKeymap(preset))]
}

pub(super) fn apply_keymap_edit_result(
    state: &mut AppState,
    result: Result<std::path::PathBuf, String>,
) -> Vec<Effect> {
    match result {
        Ok(path) => {
            let raw = path.display().to_string();
            let display = kerm_tui::shorten_path_display(&raw, 48);
            state.set_info(t!("cmd.keymap_opened", path = display.as_str()).into_owned());
        }
        Err(detail) => {
            state.set_error(t!("cmd.keymap_open_failed", detail = detail.as_str()).into_owned());
        }
    }
    Vec::new()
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
