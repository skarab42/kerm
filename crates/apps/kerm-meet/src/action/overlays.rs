//! Overlay modal key handlers for `/help`, `/theme`, `/keymap`, `/audio`, and `/camera`.

use kerm_meet_media::{AudioDevices, CameraDeviceInfo, CameraDeviceStatus, VoiceCommand};
use kerm_tui::{
    CommonGlobalAction, DispatchOutcome, HelpModalOutcome, KeymapPickerOutcome, ListPickerAction,
    ThemePickerOutcome, event::KeyEvent, handle_help_modal_key, handle_list_picker_key, wrap_index,
};

use super::{Effect, composer, notify};
use crate::state::{
    AppState, AudioPickerSection, AudioPickerState, CameraPickerState, Overlay, Screen,
};

pub(super) fn handle_overlay_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    if matches!(common_outcome, DispatchOutcome::Pending(_)) {
        return Vec::new();
    }
    if matches!(
        common_outcome,
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss)
    ) {
        dismiss_or_cancel_pending(state);
        return Vec::new();
    }
    let overlay = std::mem::replace(&mut state.overlay, Overlay::None);
    let effects = match overlay {
        Overlay::None => Vec::new(),
        Overlay::Help { scroll } => handle_help_key(state, scroll, key),
        Overlay::ThemePicker(picker) => handle_theme_picker_key(state, picker, key, common_outcome),
        Overlay::KeymapPicker(picker) => {
            handle_keymap_picker_key(state, picker, key, common_outcome)
        }
        Overlay::AudioPicker(picker) => handle_audio_picker_key(state, picker, key, common_outcome),
        Overlay::CameraPicker(picker) => {
            handle_camera_picker_key(state, picker, key, common_outcome)
        }
        Overlay::NotifySettings(modal) => notify::handle_notify_settings_key(state, modal, key),
        Overlay::Update(modal) => {
            super::update::handle_update_key(state, modal, key, common_outcome)
        }
        Overlay::WhatsNew(modal) => {
            super::update::handle_whats_new_key(state, modal, key, common_outcome)
        }
    };
    if state.overlay == Overlay::None {
        state.keymap.reset_pending();
    }
    state.sync_composer_focus();
    effects
}

fn dismiss_or_cancel_pending(state: &mut AppState) {
    if state.keymap.pending_prefix().is_some() {
        state.keymap.reset_pending();
        return;
    }
    if let Overlay::ThemePicker(picker) = std::mem::replace(&mut state.overlay, Overlay::None) {
        state.apply_theme_name(&picker.original);
    }
    state.keymap.reset_pending();
    state.sync_composer_focus();
}

fn handle_help_key(state: &mut AppState, scroll: u16, key: KeyEvent) -> Vec<Effect> {
    let max_scroll = state.layout.get().help_max_scroll;
    let next_scroll =
        match handle_help_modal_key(&mut state.keymap.common.nav, scroll, max_scroll, key) {
            HelpModalOutcome::Close => return Vec::new(),
            HelpModalOutcome::Scroll(next) => next,
            HelpModalOutcome::Unhandled => scroll,
        };
    state.overlay = Overlay::Help {
        scroll: next_scroll,
    };
    Vec::new()
}

fn handle_theme_picker_key(
    state: &mut AppState,
    mut picker: kerm_tui::ThemePickerState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    match picker.handle_key(
        &mut state.keymap.common.nav,
        common_outcome,
        key,
        &state.theme_registry,
    ) {
        ThemePickerOutcome::Cancel(original) => {
            cancel_theme_picker(state, &original);
            return Vec::new();
        }
        ThemePickerOutcome::Apply(name) => return apply_theme_picker(state, &name),
        ThemePickerOutcome::Preview(name) => state.apply_theme_preview(&name),
        ThemePickerOutcome::ToggleAuto => {
            state.theme_auto = !state.theme_auto;
            state.overlay = Overlay::ThemePicker(picker);
            return vec![Effect::SaveThemeAuto(state.theme_auto)];
        }
        ThemePickerOutcome::Unhandled => {}
    }
    state.overlay = Overlay::ThemePicker(picker);
    Vec::new()
}

fn handle_keymap_picker_key(
    state: &mut AppState,
    mut picker: kerm_tui::KeymapPickerState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    match picker.handle_key(
        &mut state.keymap.common.nav,
        common_outcome,
        key,
        &state.keymap_registry,
    ) {
        KeymapPickerOutcome::Apply(name) => apply_keymap_picker(state, &name),
        KeymapPickerOutcome::Cancel(_) => Vec::new(),
        KeymapPickerOutcome::Moved(_) | KeymapPickerOutcome::Unhandled => {
            state.overlay = Overlay::KeymapPicker(picker);
            Vec::new()
        }
    }
}

fn handle_audio_picker_key(
    state: &mut AppState,
    mut picker: AudioPickerState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    if matches!(
        common_outcome,
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext | CommonGlobalAction::FocusPrev)
    ) {
        picker.section = match picker.section {
            AudioPickerSection::Input => AudioPickerSection::Output,
            AudioPickerSection::Output => AudioPickerSection::Input,
        };
        state.overlay = Overlay::AudioPicker(picker);
        return Vec::new();
    }
    match handle_list_picker_key(&mut state.keymap.common.nav, common_outcome, key) {
        ListPickerAction::Cancel => return Vec::new(),
        ListPickerAction::Move(delta) => move_audio_selection(&mut picker, delta),
        ListPickerAction::Confirm => {
            if let Some(effects) = confirm_audio_picker(state, &picker) {
                return effects;
            }
        }
        ListPickerAction::QueryChanged | ListPickerAction::Unhandled => {}
    }
    state.overlay = Overlay::AudioPicker(picker);
    Vec::new()
}

fn confirm_audio_picker(state: &mut AppState, picker: &AudioPickerState) -> Option<Vec<Effect>> {
    let (selected_input, selected_output) = picker.selected_names();
    if selected_input.is_none() && selected_output.is_none() {
        return None;
    }
    if let Some(name) = selected_input {
        state.preferred_input = Some(name);
    }
    if let Some(name) = selected_output {
        state.preferred_output = Some(name);
    }
    let input = state.preferred_input.clone();
    let output = state.preferred_output.clone();
    Some(vec![
        Effect::SendVoiceCommand(VoiceCommand::SelectDevices {
            input: input.clone(),
            output: output.clone(),
        }),
        Effect::SaveAudioDevices { input, output },
    ])
}

pub(super) fn apply_audio_picker(state: &mut AppState, picker: &AudioPickerState) -> Vec<Effect> {
    let effects = confirm_audio_picker(state, picker);
    finish_overlay_effects(state, effects)
}

pub(super) fn apply_camera_picker(state: &mut AppState, picker: &CameraPickerState) -> Vec<Effect> {
    let effects = confirm_camera_picker(state, picker);
    finish_overlay_effects(state, effects)
}

fn finish_overlay_effects(state: &mut AppState, effects: Option<Vec<Effect>>) -> Vec<Effect> {
    let Some(effects) = effects else {
        return Vec::new();
    };
    state.overlay = Overlay::None;
    state.keymap.reset_pending();
    state.sync_composer_focus();
    effects
}

pub(super) fn apply_theme_picker(state: &mut AppState, name: &str) -> Vec<Effect> {
    let resolved = state.theme_registry.select_for_scheme(
        name,
        &mut state.theme_auto,
        state.detected_color_scheme,
        state.theme.monochrome,
    );
    state.overlay = Overlay::None;
    state.keymap.reset_pending();
    state.set_resolved_theme(resolved);
    state.sync_composer_focus();
    vec![Effect::SaveTheme {
        name: state.theme_name.clone(),
        auto: state.theme_auto,
    }]
}

pub(super) fn apply_keymap_picker(state: &mut AppState, name: &str) -> Vec<Effect> {
    state.overlay = Overlay::None;
    state.sync_composer_focus();
    composer::apply_keymap_name(state, name)
}

pub(super) fn cancel_theme_picker(state: &mut AppState, original: &str) {
    state.overlay = Overlay::None;
    state.keymap.reset_pending();
    state.apply_theme_name(original);
    state.sync_composer_focus();
}

pub(super) fn move_theme_picker(state: &mut AppState, delta: isize) {
    if let Overlay::ThemePicker(picker) = &mut state.overlay
        && let Some(name) = picker.move_by(delta, &state.theme_registry)
    {
        state.apply_theme_preview(&name);
    }
}

pub(super) fn move_audio_selection(picker: &mut AudioPickerState, delta: isize) {
    let (idx, len) = match picker.section {
        AudioPickerSection::Input => (&mut picker.input_selected, picker.devices.inputs.len()),
        AudioPickerSection::Output => (&mut picker.output_selected, picker.devices.outputs.len()),
    };
    if let Some(next) = wrap_index(*idx, delta, len) {
        *idx = next;
    }
}

pub(super) fn move_camera_selection(picker: &mut CameraPickerState, delta: isize) {
    if let Some(next) = wrap_index(picker.selected, delta, picker.devices.len()) {
        picker.selected = next;
    }
}

fn handle_camera_picker_key(
    state: &mut AppState,
    mut picker: CameraPickerState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    match handle_list_picker_key(&mut state.keymap.common.nav, common_outcome, key) {
        ListPickerAction::Cancel => return Vec::new(),
        ListPickerAction::Move(delta) => move_camera_selection(&mut picker, delta),
        ListPickerAction::Confirm => {
            return confirm_camera_picker(state, &picker).unwrap_or_default();
        }
        ListPickerAction::QueryChanged | ListPickerAction::Unhandled => {}
    }
    state.overlay = Overlay::CameraPicker(picker);
    Vec::new()
}

fn confirm_camera_picker(state: &mut AppState, picker: &CameraPickerState) -> Option<Vec<Effect>> {
    let name = picker.selected_name()?;
    let camera = Some(name);
    state.preferred_camera.clone_from(&camera);
    if matches!(state.camera_status, CameraDeviceStatus::Unavailable { .. }) {
        state.camera_status = CameraDeviceStatus::Idle;
    }
    Some(vec![
        Effect::SendVoiceCommand(VoiceCommand::SelectCamera(camera.clone())),
        Effect::SaveCameraDevice(camera),
    ])
}

pub(super) fn open_audio_picker_overlay(
    state: &mut AppState,
    generation: u64,
    devices: AudioDevices,
) -> Vec<Effect> {
    try_open_room_overlay(state, generation, |st| {
        Overlay::AudioPicker(AudioPickerState::open(
            devices,
            st.preferred_input.as_deref(),
            st.preferred_output.as_deref(),
        ))
    })
}

pub(super) fn open_camera_picker_overlay(
    state: &mut AppState,
    generation: u64,
    devices: Vec<CameraDeviceInfo>,
) -> Vec<Effect> {
    try_open_room_overlay(state, generation, |st| {
        Overlay::CameraPicker(CameraPickerState::open(
            devices,
            st.preferred_camera.as_deref(),
        ))
    })
}

fn try_open_room_overlay(
    state: &mut AppState,
    generation: u64,
    build: impl FnOnce(&AppState) -> Overlay,
) -> Vec<Effect> {
    if generation == state.session_generation
        && state.screen == Screen::Room
        && matches!(state.overlay, Overlay::None)
    {
        state.keymap.reset_pending();
        state.overlay = build(state);
        state.sync_composer_focus();
    }
    Vec::new()
}
