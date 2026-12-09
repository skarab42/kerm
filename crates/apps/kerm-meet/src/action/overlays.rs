//! Overlay modal key handlers for `/help`, `/theme` (`kerm-tui`), `/audio`, and `/camera`.

use crossterm::event::{KeyCode, KeyEvent};
use kerm_meet_media::{CameraDeviceStatus, VoiceCommand};
use kerm_tui::ThemePickerOutcome;

use super::Effect;
use crate::state::{AppState, AudioPickerSection, AudioPickerState, CameraPickerState, Overlay};

pub(super) fn handle_overlay_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let overlay = std::mem::replace(&mut state.overlay, Overlay::None);
    match overlay {
        Overlay::None => Vec::new(),
        Overlay::Help { scroll } => handle_help_key(state, scroll, key),
        Overlay::ThemePicker(mut picker) => match picker.handle_key(key) {
            ThemePickerOutcome::Preview(preset) => {
                state.set_theme(preset);
                state.overlay = Overlay::ThemePicker(picker);
                Vec::new()
            }
            ThemePickerOutcome::Apply(preset) => {
                state.set_theme(preset);
                vec![Effect::SaveTheme(preset)]
            }
            ThemePickerOutcome::Cancel(original) => {
                state.set_theme(original);
                Vec::new()
            }
            ThemePickerOutcome::Unhandled => {
                state.overlay = Overlay::ThemePicker(picker);
                Vec::new()
            }
        },
        Overlay::AudioPicker(picker) => handle_audio_picker_key(state, picker, key),
        Overlay::CameraPicker(picker) => handle_camera_picker_key(state, picker, key),
    }
}

fn handle_help_key(state: &mut AppState, scroll: u16, key: KeyEvent) -> Vec<Effect> {
    let max_scroll = state.layout.get().help_max_scroll;
    let next_scroll = match key.code {
        KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => return Vec::new(),
        KeyCode::Up | KeyCode::Char('k') => scroll.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => scroll.saturating_add(1).min(max_scroll),
        KeyCode::PageUp => scroll.saturating_sub(6),
        KeyCode::PageDown => scroll.saturating_add(6).min(max_scroll),
        _ => scroll,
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
    match key.code {
        KeyCode::Esc => return Vec::new(),
        KeyCode::Tab | KeyCode::BackTab => {
            picker.section = match picker.section {
                AudioPickerSection::Input => AudioPickerSection::Output,
                AudioPickerSection::Output => AudioPickerSection::Input,
            };
        }
        KeyCode::Up | KeyCode::Char('k') => move_audio_selection(&mut picker, -1),
        KeyCode::Down | KeyCode::Char('j') => move_audio_selection(&mut picker, 1),
        KeyCode::Enter => {
            let (input, output) = picker.selected_names();
            state.preferred_input.clone_from(&input);
            state.preferred_output.clone_from(&output);
            return vec![
                Effect::SendVoiceCommand(VoiceCommand::SelectDevices {
                    input: input.clone(),
                    output: output.clone(),
                }),
                Effect::SaveAudioDevices { input, output },
            ];
        }
        _ => {}
    }
    state.overlay = Overlay::AudioPicker(picker);
    Vec::new()
}

const fn move_audio_selection(picker: &mut AudioPickerState, delta: isize) {
    let (idx, len) = match picker.section {
        AudioPickerSection::Input => (&mut picker.input_selected, picker.devices.inputs.len()),
        AudioPickerSection::Output => (&mut picker.output_selected, picker.devices.outputs.len()),
    };
    if len == 0 {
        return;
    }
    if delta < 0 {
        *idx = if *idx == 0 { len - 1 } else { *idx - 1 };
    } else {
        *idx = (*idx + 1) % len;
    }
}

fn handle_camera_picker_key(
    state: &mut AppState,
    mut picker: CameraPickerState,
    key: KeyEvent,
) -> Vec<Effect> {
    let len = picker.devices.len();
    match key.code {
        KeyCode::Esc => return Vec::new(),
        KeyCode::Up | KeyCode::Char('k') if len > 0 => {
            picker.selected = if picker.selected == 0 {
                len - 1
            } else {
                picker.selected - 1
            };
        }
        KeyCode::Down | KeyCode::Char('j') if len > 0 => {
            picker.selected = (picker.selected + 1) % len;
        }
        KeyCode::Enter => {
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
        _ => {}
    }
    state.overlay = Overlay::CameraPicker(picker);
    Vec::new()
}
