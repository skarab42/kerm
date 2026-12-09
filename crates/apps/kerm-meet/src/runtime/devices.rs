//! Off-thread audio/camera device enumeration and config persistence helpers for `runtime`.

use kerm_meet_media::{AudioDevices, list_audio_devices, list_camera_devices};
use kerm_tui::ThemePreset;
use tokio::sync::mpsc;
use tracing::warn;

use crate::{
    action::Action,
    config::{ConfigStore, MeetConfig},
};

pub(super) fn save_audio_devices(
    store: &ConfigStore,
    config: &mut MeetConfig,
    input: Option<String>,
    output: Option<String>,
) {
    config.audio_input = input;
    config.audio_output = output;
    if let Err(err) = store.save_config(config) {
        warn!(error = %err, "failed to persist audio device selection");
    }
}

pub(super) fn save_camera_device(
    store: &ConfigStore,
    config: &mut MeetConfig,
    camera: Option<String>,
) {
    config.camera_device = camera;
    if let Err(err) = store.save_config(config) {
        warn!(error = %err, "failed to persist camera device selection");
    }
}

pub(super) fn save_theme_preset(store: &ConfigStore, config: &mut MeetConfig, preset: ThemePreset) {
    config.theme = preset;
    if let Err(err) = store.save_config(config) {
        warn!(error = %err, "failed to persist theme preset");
    }
}

pub(super) fn spawn_device_enumeration(generation: u64, ui_tx: mpsc::Sender<Action>) {
    tokio::spawn(async move {
        let devices = match tokio::task::spawn_blocking(list_audio_devices).await {
            Ok(devices) => devices,
            Err(err) => {
                warn!(
                    error = %err,
                    "audio device enumeration task failed; returning empty list"
                );
                AudioDevices::default()
            }
        };
        if ui_tx
            .send(Action::AudioDevicesLoaded {
                generation,
                devices,
            })
            .await
            .is_err()
        {
            tracing::debug!("UI channel closed before audio device list could be delivered");
        }
    });
}

pub(super) fn spawn_camera_enumeration(generation: u64, ui_tx: mpsc::Sender<Action>) {
    tokio::spawn(async move {
        let devices = match tokio::task::spawn_blocking(list_camera_devices).await {
            Ok(devices) => devices,
            Err(err) => {
                warn!(
                    error = %err,
                    "camera device enumeration task failed; returning empty list"
                );
                Vec::new()
            }
        };
        if ui_tx
            .send(Action::CameraDevicesLoaded {
                generation,
                devices,
            })
            .await
            .is_err()
        {
            tracing::debug!("UI channel closed before camera device list could be delivered");
        }
    });
}
