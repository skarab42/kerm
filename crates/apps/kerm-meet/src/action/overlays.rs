//! Overlay modal key handlers for `/help`, `/theme` (`kerm-tui`), `/audio`, and `/camera`.

use crossterm::event::{KeyCode, KeyEvent};
use kerm_meet_media::{CameraDeviceStatus, VoiceCommand};
use kerm_tui::{
    HelpModalOutcome, ListPickerAction, ThemePickerOutcome, ThemePreset, handle_help_modal_key,
    handle_list_picker_key, wrap_index,
};

use super::{Effect, notify};
use crate::state::{AppState, AudioPickerSection, AudioPickerState, CameraPickerState, Overlay};

pub(super) fn handle_overlay_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let overlay = std::mem::replace(&mut state.overlay, Overlay::None);
    let effects = match overlay {
        Overlay::None => Vec::new(),
        Overlay::Help { scroll } => handle_help_key(state, scroll, key),
        Overlay::ThemePicker(mut picker) => match picker.handle_key(key) {
            ThemePickerOutcome::Preview(preset) => {
                state.overlay = Overlay::ThemePicker(picker);
                state.set_theme(preset);
                Vec::new()
            }
            ThemePickerOutcome::Apply(preset) => apply_theme_picker(state, preset),
            ThemePickerOutcome::Cancel(original) => {
                cancel_theme_picker(state, original);
                Vec::new()
            }
            ThemePickerOutcome::Unhandled => {
                state.overlay = Overlay::ThemePicker(picker);
                Vec::new()
            }
        },
        Overlay::AudioPicker(picker) => handle_audio_picker_key(state, picker, key),
        Overlay::CameraPicker(picker) => handle_camera_picker_key(state, picker, key),
        Overlay::NotifySettings(modal) => notify::handle_notify_settings_key(state, modal, key),
    };
    state.sync_composer_focus();
    effects
}

fn handle_help_key(state: &mut AppState, scroll: u16, key: KeyEvent) -> Vec<Effect> {
    let max_scroll = state.layout.get().help_max_scroll;
    let next_scroll = match handle_help_modal_key(scroll, max_scroll, key) {
        HelpModalOutcome::Close => return Vec::new(),
        HelpModalOutcome::Scroll(next) => next,
        HelpModalOutcome::Unhandled => scroll,
    };
    state.overlay = Overlay::Help {
        scroll: next_scroll,
    };
    Vec::new()
}

fn handle_audio_picker_key(
    state: &mut AppState,
    mut picker: AudioPickerState,
    key: KeyEvent,
) -> Vec<Effect> {
    if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
        picker.section = match picker.section {
            AudioPickerSection::Input => AudioPickerSection::Output,
            AudioPickerSection::Output => AudioPickerSection::Input,
        };
        state.overlay = Overlay::AudioPicker(picker);
        return Vec::new();
    }
    match handle_list_picker_key(key) {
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

pub(super) fn apply_theme_picker(state: &mut AppState, preset: ThemePreset) -> Vec<Effect> {
    state.overlay = Overlay::None;
    state.set_theme(preset);
    state.sync_composer_focus();
    vec![Effect::SaveTheme(preset)]
}

pub(super) fn cancel_theme_picker(state: &mut AppState, original: ThemePreset) {
    state.overlay = Overlay::None;
    state.set_theme(original);
    state.sync_composer_focus();
}

pub(super) fn move_theme_picker(state: &mut AppState, delta: isize) {
    if let Overlay::ThemePicker(picker) = &mut state.overlay
        && let Some(preset) = picker.move_by(delta)
    {
        state.set_theme(preset);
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
) -> Vec<Effect> {
    match handle_list_picker_key(key) {
        ListPickerAction::Cancel => return Vec::new(),
        ListPickerAction::Move(delta) => move_camera_selection(&mut picker, delta),
        ListPickerAction::Confirm => {
            let Some(name) = picker.selected_name() else {
                return Vec::new();
            };
            let camera = Some(name);
            state.preferred_camera.clone_from(&camera);
            if matches!(state.camera_status, CameraDeviceStatus::Unavailable { .. }) {
                state.camera_status = CameraDeviceStatus::Idle;
            }
            return vec![
                Effect::SendVoiceCommand(VoiceCommand::SelectCamera(camera.clone())),
                Effect::SaveCameraDevice(camera),
            ];
        }
        ListPickerAction::QueryChanged | ListPickerAction::Unhandled => {}
    }
    state.overlay = Overlay::CameraPicker(picker);
    Vec::new()
}
