//! Off-thread audio/camera device enumeration and config persistence helpers for `runtime`.

use kerm_meet_media::{list_audio_devices, list_camera_devices};
use kerm_tui::{
    KeymapFile, KeymapFileOutcome, KeymapPreset, KeymapRegistry, Theme, ThemeFileOutcome,
    ThemeRegistry, UiConfigStore, create_and_open_keymap_file, create_and_open_theme_file,
    open_existing_keymap_file, open_existing_theme_file, update_keymap_file,
};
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

pub(super) enum ConfigTaskKind {
    CreateKeymap {
        name: String,
        base: KeymapPreset,
        source_overrides: Option<KeymapFile>,
    },
    EditKeymap {
        name: String,
    },
    UpdateKeymap {
        name: String,
    },
    ReloadKeymaps,
    CreateTheme {
        name: String,
        source: Theme,
    },
    EditTheme {
        name: String,
    },
    ReloadThemes,
}

pub(super) fn spawn_config_task(
    store: &ConfigStore,
    ui_tx: mpsc::Sender<Action>,
    kind: ConfigTaskKind,
) {
    let path = match &kind {
        ConfigTaskKind::CreateKeymap { .. }
        | ConfigTaskKind::EditKeymap { .. }
        | ConfigTaskKind::UpdateKeymap { .. }
        | ConfigTaskKind::ReloadKeymaps => store.keymaps_dir(),
        ConfigTaskKind::CreateTheme { .. }
        | ConfigTaskKind::EditTheme { .. }
        | ConfigTaskKind::ReloadThemes => store.themes_dir(),
    };
    let is_theme_file = matches!(
        kind,
        ConfigTaskKind::CreateTheme { .. } | ConfigTaskKind::EditTheme { .. }
    );
    let is_keymap_file = matches!(
        kind,
        ConfigTaskKind::CreateKeymap { .. }
            | ConfigTaskKind::EditKeymap { .. }
            | ConfigTaskKind::UpdateKeymap { .. }
    );
    tokio::spawn(async move {
        let action = match tokio::task::spawn_blocking(move || run_config_task(&path, kind)).await {
            Ok(action) => Some(action),
            Err(err) => {
                warn!(error = %err, "blocking config task failed");
                if is_theme_file {
                    Some(Action::ThemeFileResult(ThemeFileOutcome::Failed(
                        err.to_string(),
                    )))
                } else if is_keymap_file {
                    Some(Action::KeymapFileResult(KeymapFileOutcome::Failed(
                        err.to_string(),
                    )))
                } else {
                    None
                }
            }
        };
        if let Some(action) = action
            && ui_tx.send(action).await.is_err()
        {
            tracing::debug!("UI channel closed before config task result");
        }
    });
}

fn run_config_task(path: &std::path::Path, kind: ConfigTaskKind) -> Action {
    match kind {
        ConfigTaskKind::CreateKeymap {
            name,
            base,
            source_overrides,
        } => {
            let sections = crate::keymap::MeetKeymap::scaffold_sections(base);
            Action::KeymapFileResult(create_and_open_keymap_file(
                path,
                &name,
                base,
                source_overrides.as_ref(),
                &sections,
            ))
        }
        ConfigTaskKind::EditKeymap { name } => {
            Action::KeymapFileResult(open_existing_keymap_file(path, &name))
        }
        ConfigTaskKind::UpdateKeymap { name } => Action::KeymapFileResult(update_keymap_file(
            path,
            &name,
            crate::keymap::MeetKeymap::scaffold_sections,
        )),
        ConfigTaskKind::ReloadKeymaps => {
            Action::KeymapsReloaded(KeymapRegistry::load_from_dir(path))
        }
        ConfigTaskKind::CreateTheme { name, source } => {
            Action::ThemeFileResult(create_and_open_theme_file(path, &name, source))
        }
        ConfigTaskKind::EditTheme { name } => {
            Action::ThemeFileResult(open_existing_theme_file(path, &name))
        }
        ConfigTaskKind::ReloadThemes => Action::ThemesReloaded(ThemeRegistry::load_from_dir(path)),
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
