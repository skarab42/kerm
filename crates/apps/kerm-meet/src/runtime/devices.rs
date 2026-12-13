//! Off-thread audio/camera device enumeration and config persistence helpers for `runtime`.

use kerm_meet_media::{list_audio_devices, list_camera_devices};
use kerm_tui::{KeymapFile, UiConfigStore, ensure_keymap_file, open_file_in_os};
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

pub(super) fn persist_meet_config(
    store: &ConfigStore,
    config: &mut MeetConfig,
    setting: &'static str,
    mutate: impl FnOnce(&mut MeetConfig),
) {
    mutate(config);
    if let Err(err) = store.save_service_config(config) {
        warn!(error = %err, setting, "failed to persist meet setting");
    }
}

pub(super) fn persist_ui_preference(
    store: &ConfigStore,
    config: &mut MeetConfig,
    setting: &'static str,
    mutate: impl Fn(&mut kerm_tui::UiPreferences),
) {
    mutate(&mut config.ui);
    match store.update_ui_preferences(mutate) {
        Ok(ui) => config.ui = ui,
        Err(err) => warn!(error = %err, setting, "failed to persist UI preference"),
    }
}

pub(super) fn spawn_keymap_task(
    store: &ConfigStore,
    ui_tx: mpsc::Sender<Action>,
    label: &'static str,
    run: impl FnOnce(&std::path::Path) -> Action + Send + 'static,
    on_join_error: impl FnOnce(String) -> Option<Action> + Send + 'static,
) {
    let path = store.keymap_path();
    tokio::spawn(async move {
        let action = match tokio::task::spawn_blocking(move || run(&path)).await {
            Ok(action) => Some(action),
            Err(err) => {
                warn!(kind = label, error = %err, "blocking keymap task failed");
                on_join_error(err.to_string())
            }
        };
        if let Some(action) = action
            && ui_tx.send(action).await.is_err()
        {
            tracing::debug!(kind = label, "UI channel closed before keymap task result");
        }
    });
}

pub(super) fn edit_keymap_file(path: &std::path::Path) -> Action {
    let result = ensure_keymap_file(path)
        .and_then(|_| open_file_in_os(path))
        .map(|()| path.to_path_buf())
        .map_err(|err| err.to_string());
    Action::KeymapEditResult(result)
}

pub(super) fn reload_keymap_file(path: &std::path::Path) -> Action {
    Action::KeymapReloaded(KeymapFile::load(path))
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
