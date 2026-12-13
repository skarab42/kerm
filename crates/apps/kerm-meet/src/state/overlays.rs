//! Modal overlay states (`Help`, `ThemePicker`, `KeymapPicker`, `AudioPicker`, `CameraPicker`)
//! and mouse hit-test [`LayoutRegions`].

use kerm_meet_media::{AudioDevices, CameraDeviceInfo};
use kerm_tui::{
    ComposerStyle, KeymapFile, KeymapPickerState, KeymapPreset, NotifySettingsState,
    ThemePickerState, ThemePreset, ThemeRegistry,
};
use ratatui::layout::Rect;

use super::AppState;
use crate::keymap::MeetKeymap;

/// Active list inside the `/audio` device picker modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AudioPickerSection {
    /// Microphone / capture devices list.
    Input,
    /// Speaker / headphone playback devices list.
    Output,
}

/// Interactive state for the `/audio` device picker modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AudioPickerState {
    pub(crate) devices: AudioDevices,
    pub(crate) section: AudioPickerSection,
    pub(crate) input_selected: usize,
    pub(crate) output_selected: usize,
}

impl AudioPickerState {
    /// Opens the picker pre-selecting the currently preferred (or default) input/output devices.
    #[must_use]
    pub(crate) fn open(
        devices: AudioDevices,
        current_input: Option<&str>,
        current_output: Option<&str>,
    ) -> Self {
        let input_selected = initial_device_index(
            &devices.inputs,
            current_input,
            |d| d.name.as_str(),
            |d| d.is_default,
        );
        let output_selected = initial_device_index(
            &devices.outputs,
            current_output,
            |d| d.name.as_str(),
            |d| d.is_default,
        );
        Self {
            devices,
            section: AudioPickerSection::Input,
            input_selected,
            output_selected,
        }
    }

    /// Returns the selected `(input, output)` device names.
    #[must_use]
    pub(crate) fn selected_names(&self) -> (Option<String>, Option<String>) {
        let input = self
            .devices
            .inputs
            .get(self.input_selected)
            .map(|d| d.name.clone());
        let output = self
            .devices
            .outputs
            .get(self.output_selected)
            .map(|d| d.name.clone());
        (input, output)
    }
}

fn initial_device_index<T>(
    devices: &[T],
    preferred: Option<&str>,
    name: impl Fn(&T) -> &str,
    is_default: impl Fn(&T) -> bool,
) -> usize {
    preferred
        .and_then(|target| devices.iter().position(|d| name(d) == target))
        .or_else(|| devices.iter().position(is_default))
        .unwrap_or(0)
}

/// Interactive state for the `/camera` device picker modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CameraPickerState {
    pub(crate) devices: Vec<CameraDeviceInfo>,
    pub(crate) selected: usize,
}

impl CameraPickerState {
    /// Opens the picker pre-selecting the preferred (or default) webcam device.
    #[must_use]
    pub(crate) fn open(devices: Vec<CameraDeviceInfo>, current: Option<&str>) -> Self {
        let selected =
            initial_device_index(&devices, current, |d| d.name.as_str(), |d| d.is_default);
        Self { devices, selected }
    }

    /// Returns the selected webcam device name, if any.
    #[must_use]
    pub(crate) fn selected_name(&self) -> Option<String> {
        self.devices.get(self.selected).map(|d| d.name.clone())
    }
}

/// Active centered modal overlay (identical pattern to `kerm-chat`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Overlay {
    /// No modal overlay open.
    None,
    /// Centered scrollable `/help` / `/?` modal.
    Help { scroll: u16 },
    /// Interactive `/theme` live-preview modal (reverts to `original` on `Esc`).
    ThemePicker(ThemePickerState),
    /// Interactive `/keymap` preset picker modal.
    KeymapPicker(KeymapPickerState),
    /// Interactive `/audio` input/output device picker modal.
    AudioPicker(AudioPickerState),
    /// Interactive `/camera` webcam device picker modal.
    CameraPicker(CameraPickerState),
    /// Interactive `/notify` notification settings modal.
    NotifySettings(NotifySettingsState),
}

/// Recorded screen regions updated during `ui::draw` for mouse hit-testing and VT100 tail-clearing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct LayoutRegions {
    pub(crate) sidebar: Rect,
    pub(crate) participants_list: Rect,
    pub(crate) participants_max_scroll: usize,
    pub(crate) participants_scroll_offset: usize,
    pub(crate) video_stage_area: Rect,
    pub(crate) chat_area: Rect,
    pub(crate) chat_max_scroll: u16,
    pub(crate) composer: Rect,
    pub(crate) overlay_modal: Rect,
    pub(crate) help_max_scroll: u16,
    pub(crate) modal_cancel_btn: Rect,
    pub(crate) theme_list: Rect,
    pub(crate) theme_list_offset: usize,
    pub(crate) keymap_list: Rect,
    pub(crate) notify_list: Rect,
    pub(crate) lobby_recent: Rect,
    pub(crate) lobby_recent_offset: usize,
}

impl AppState {
    /// Opens the interactive `/theme` live-preview picker modal.
    pub(crate) fn open_theme_picker(&mut self) {
        self.keymap.reset_pending();
        self.overlay = Overlay::ThemePicker(ThemePickerState::open(
            &self.theme_name,
            &self.theme_registry,
        ));
        self.sync_composer_focus();
    }

    /// Opens the interactive `/keymap` preset picker modal.
    pub(crate) fn open_keymap_picker(&mut self) {
        self.keymap.reset_pending();
        self.overlay = Overlay::KeymapPicker(KeymapPickerState::open(self.keymap.preset));
        self.sync_composer_focus();
    }

    /// Switches the active keymap preset while preserving loaded `keymap.toml` overrides.
    pub(crate) fn apply_keymap(&mut self, preset: KeymapPreset) {
        self.keymap = MeetKeymap::load(preset, &self.keymap_file);
    }

    /// Replaces the loaded `keymap.toml` override file and rebuilds [`MeetKeymap`].
    pub(crate) fn reload_keymap_file(&mut self, file: KeymapFile) {
        self.keymap_file = file;
        self.keymap = MeetKeymap::load(self.keymap.preset, &self.keymap_file);
    }

    /// Returns the built-in base preset corresponding to the active theme (or `Charm` for custom).
    #[must_use]
    pub(crate) fn current_theme_base(&self) -> ThemePreset {
        ThemePreset::parse_name(&self.theme_name).unwrap_or_default()
    }

    /// Applies a theme by name from [`Self::theme_registry`] while preserving `NO_COLOR`.
    pub(crate) fn apply_theme_name(&mut self, name: &str) {
        let (canonical, resolved) = self.theme_registry.resolve(name, self.theme.monochrome);
        self.theme_name = canonical;
        self.theme = resolved;
        let placeholder = Self::composer_placeholder();
        let style = ComposerStyle::new(&self.theme, &placeholder, self.is_composer_focused());
        kerm_tui::configure_composer_textarea(&mut self.composer, style);
    }

    /// Replaces the custom theme registry and re-resolves the active theme.
    pub(crate) fn reload_themes(&mut self, registry: ThemeRegistry) {
        self.theme_registry = registry;
        let current = self.theme_name.clone();
        self.apply_theme_name(&current);
    }
}
