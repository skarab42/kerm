//! Off-thread audio/camera device enumeration and config persistence helpers for `runtime`.

use kerm_meet_media::{list_audio_devices, list_camera_devices};
use kerm_tui::{ThemePreset, UiConfigStore};
use tokio::sync::mpsc;
use tracing::warn;

use crate::{
    action::Action,
    config::{ConfigStore, MeetConfig},
};

pub(super) fn save_recent_room(
    store: &ConfigStore,
    config: &mut MeetConfig,
    room: &str,
    nick: String,
) {
    if !nick.is_empty() {
        config.nick = nick;
    }
    if let Err(err) = store.record_recent_room(config, room) {
        warn!(error = %err, "failed to persist recent room");
    }
}

pub(super) fn save_audio_devices(
    store: &ConfigStore,
    config: &mut MeetConfig,
    input: Option<String>,
    output: Option<String>,
) {
    config.audio_input = input;
    config.audio_output = output;
    if let Err(err) = store.save_service_config(config) {
        warn!(error = %err, "failed to persist audio device selection");
    }
}

pub(super) fn save_camera_device(
    store: &ConfigStore,
    config: &mut MeetConfig,
    camera: Option<String>,
) {
    config.camera_device = camera;
    if let Err(err) = store.save_service_config(config) {
        warn!(error = %err, "failed to persist camera device selection");
    }
}

pub(super) fn save_theme_preset(store: &ConfigStore, config: &mut MeetConfig, preset: ThemePreset) {
    config.ui.theme = preset;
    match store.update_ui_preferences(|ui| ui.theme = preset) {
        Ok(ui) => config.ui = ui,
        Err(err) => warn!(error = %err, "failed to persist theme preset"),
    }
}

fn spawn_blocking_device_load<T>(
    label: &'static str,
    enumerate: impl FnOnce() -> T + Send + 'static,
    build_action: impl FnOnce(T) -> Action + Send + 'static,
    ui_tx: mpsc::Sender<Action>,
) where
    T: Default + Send + 'static,
{
    tokio::spawn(async move {
        let devices = match tokio::task::spawn_blocking(enumerate).await {
            Ok(devices) => devices,
            Err(err) => {
                warn!(
                    error = %err,
                    kind = label,
                    "device enumeration task failed; returning empty list"
                );
                T::default()
            }
        };
        if ui_tx.send(build_action(devices)).await.is_err() {
            tracing::debug!(
                kind = label,
                "UI channel closed before device list could be delivered"
            );
        }
    });
}

pub(super) fn spawn_device_enumeration(generation: u64, ui_tx: mpsc::Sender<Action>) {
    spawn_blocking_device_load(
        "audio",
        list_audio_devices,
        move |devices| Action::AudioDevicesLoaded {
            generation,
            devices,
        },
        ui_tx,
    );
}

pub(super) fn spawn_camera_enumeration(generation: u64, ui_tx: mpsc::Sender<Action>) {
    spawn_blocking_device_load(
        "camera",
        list_camera_devices,
        move |devices| Action::CameraDevicesLoaded {
            generation,
            devices,
        },
        ui_tx,
    );
}
