//! `/keymap` slash command dispatch, custom keymap target resolution, and file result handling.

use kerm_tui::{
    BannerKind, KeymapCommandArg, KeymapFileOutcome, KeymapTargetError,
    normalize_custom_keymap_name, parse_keymap_command_arg, resolve_keymap_custom_target,
};
use rust_i18n::t;

use super::{Effect, SessionEffect};
use crate::state::{AppState, KeymapPickerState, Overlay};

pub(super) fn cmd_keymap(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    let raw = arg.unwrap_or("");
    match parse_keymap_command_arg(raw) {
        KeymapCommandArg::Picker => {
            state.open_overlay(Overlay::KeymapPicker(KeymapPickerState::open(
                &state.keymap_name,
                &state.keymap_registry,
            )));
            Vec::new()
        }
        KeymapCommandArg::Reload => vec![Effect::Session(SessionEffect::ReloadKeymaps)],
        KeymapCommandArg::New(raw_name) => handle_keymap_new_cmd(state, raw_name),
        KeymapCommandArg::Edit(explicit) => handle_keymap_target_cmd(state, explicit, false),
        KeymapCommandArg::Update(explicit) => handle_keymap_target_cmd(state, explicit, true),
        KeymapCommandArg::Select(name) => {
            let Some(entry) = state.keymap_registry.find(name) else {
                let avail = state.keymap_registry.available_names();
                let msg = t!(
                    "cmd.keymap_unknown",
                    keymap = name,
                    available = avail.as_str()
                );
                state.set_error(msg.into_owned());
                return Vec::new();
            };
            let canonical = entry.name.clone();
            apply_keymap_name_cmd(state, &canonical)
        }
    }
}

fn handle_keymap_new_cmd(state: &mut AppState, raw_name: Option<&str>) -> Vec<Effect> {
    let Some(raw_name) = raw_name else {
        state.set_error(t!("cmd.keymap_new_usage").into_owned());
        return Vec::new();
    };
    let Some(name) = normalize_custom_keymap_name(raw_name) else {
        state.set_error(t!("cmd.keymap_edit_invalid", name = raw_name).into_owned());
        return Vec::new();
    };
    let active_entry = state.keymap_registry.find(&state.keymap_name);
    let base = active_entry.map_or(state.keymap.preset, |entry| entry.base);
    let source_overrides = active_entry
        .filter(|entry| entry.is_custom)
        .map(|entry| entry.file.clone());
    vec![Effect::Session(SessionEffect::CreateKeymap {
        name,
        base,
        source_overrides,
    })]
}

fn handle_keymap_target_cmd(
    state: &mut AppState,
    explicit: Option<&str>,
    is_update: bool,
) -> Vec<Effect> {
    match resolve_keymap_custom_target(&state.keymap_registry, &state.keymap_name, explicit) {
        Ok(name) => {
            let eff = if is_update {
                SessionEffect::UpdateKeymap { name }
            } else {
                SessionEffect::EditKeymap { name }
            };
            vec![Effect::Session(eff)]
        }
        Err(KeymapTargetError::BuiltInActive) => {
            let key = if is_update {
                "cmd.keymap_update_builtin"
            } else {
                "cmd.keymap_edit_builtin"
            };
            let active = state.keymap_name.as_str();
            state.set_error(t!(key, name = active).into_owned());
            Vec::new()
        }
        Err(KeymapTargetError::BuiltInExplicit(raw)) => {
            let key = if is_update {
                "cmd.keymap_update_builtin"
            } else {
                "cmd.keymap_edit_builtin"
            };
            state.set_error(t!(key, name = raw).into_owned());
            Vec::new()
        }
        Err(KeymapTargetError::InvalidName(raw_name)) => {
            state.set_error(t!("cmd.keymap_edit_invalid", name = raw_name).into_owned());
            Vec::new()
        }
    }
}

pub(super) fn apply_keymap_name_cmd(state: &mut AppState, name: &str) -> Vec<Effect> {
    state.apply_keymap_name(name);
    let msg = t!("cmd.keymap_switched", keymap = state.keymap_name.as_str());
    state.set_info(msg.into_owned());
    vec![Effect::Session(SessionEffect::SaveKeymap(
        state.keymap_name.clone(),
    ))]
}

pub(super) fn apply_keymap_file_result(
    state: &mut AppState,
    outcome: KeymapFileOutcome,
) -> Vec<Effect> {
    let mut activated = None;
    let banner = kerm_tui::apply_keymap_file_outcome(outcome, |name, registry| {
        state.keymap_registry = registry;
        state.apply_keymap_name(&name);
        activated = Some(state.keymap_name.clone());
    });
    let detail = if banner.detail.is_empty() {
        banner.value.as_str()
    } else {
        banner.detail.as_str()
    };
    let key = format!("cmd.keymap_{}", banner.suffix);
    let msg = t!(
        &key,
        path = banner.value.as_str(),
        name = banner.value.as_str(),
        items = banner.detail.as_str(),
        sections = banner.detail.as_str(),
        detail = detail,
        count = banner.count
    )
    .into_owned();
    if banner.kind == BannerKind::Info {
        state.set_info(msg);
    } else {
        state.set_error(msg);
    }
    activated.map_or_else(Vec::new, |name| {
        vec![Effect::Session(SessionEffect::SaveKeymap(name))]
    })
}
