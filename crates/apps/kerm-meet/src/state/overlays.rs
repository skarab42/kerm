//! Modal overlay states (`Help`, `ThemePicker`, `KeymapPicker`, `AudioPicker`, `CameraPicker`)
//! and mouse hit-test [`LayoutRegions`].

use kerm_meet_media::{AudioDevices, CameraDeviceInfo};
use kerm_tui::{
    ComposerStyle, KeymapPickerState, NotifySettingsState, Theme, ThemePickerState, ThemeRegistry,
    UpdateModalState, WhatsNewModalState,
};
#[cfg(test)]
use kerm_tui::{KeymapFile, KeymapPreset};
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
    /// Interactive `/update` check & install modal.
    Update(UpdateModalState),
    /// Post-update one-time "What's new" changelog modal.
    WhatsNew(WhatsNewModalState),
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
    pub(crate) overlay_max_scroll: u16,
    pub(crate) modal_cancel_btn: Rect,
    pub(crate) theme_list: Rect,
    pub(crate) theme_list_offset: usize,
    pub(crate) keymap_list: Rect,
    pub(crate) keymap_list_offset: usize,
    pub(crate) audio_input_list: Rect,
    pub(crate) audio_input_offset: usize,
    pub(crate) audio_output_list: Rect,
    pub(crate) audio_output_offset: usize,
    pub(crate) camera_list: Rect,
    pub(crate) camera_list_offset: usize,
    pub(crate) notify_list: Rect,
    pub(crate) lobby_recent: Rect,
    pub(crate) lobby_recent_offset: usize,
}

impl AppState {
    fn open_picker_overlay(&mut self, overlay: Overlay) {
        self.keymap.reset_pending();
        self.overlay = overlay;
        self.sync_composer_focus();
    }

    /// Sets an informational toast banner (`•`).
    pub(crate) fn set_info_banner(&mut self, message: String) {
        self.banner = Some(message);
        self.banner_kind = kerm_tui::BannerKind::Info;
    }

    /// Sets an error toast banner (`!`).
    pub(crate) fn set_error_banner(&mut self, message: String) {
        self.banner = Some(message);
        self.banner_kind = kerm_tui::BannerKind::Error;
    }

    /// Clears any active toast banner and resets its severity to [`kerm_tui::BannerKind::Error`].
    pub(crate) fn clear_banner(&mut self) {
        self.banner = None;
        self.banner_kind = kerm_tui::BannerKind::Error;
    }

    /// Opens the interactive `/theme` live-preview picker modal.
    pub(crate) fn open_theme_picker(&mut self) {
        let picker = ThemePickerState::open(&self.theme_name, &self.theme_registry);
        self.open_picker_overlay(Overlay::ThemePicker(picker));
    }

    /// Opens the interactive `/keymap` picker modal.
    pub(crate) fn open_keymap_picker(&mut self) {
        let picker = KeymapPickerState::open(&self.keymap_name, &self.keymap_registry);
        self.open_picker_overlay(Overlay::KeymapPicker(picker));
    }

    /// Switches the active keymap by built-in preset name (test helper).
    #[cfg(test)]
    pub(crate) fn apply_keymap(&mut self, preset: KeymapPreset) {
        self.apply_keymap_name(preset.as_str());
    }

    /// Resolves and activates a built-in or custom keymap by name from `keymap_registry`.
    pub(crate) fn apply_keymap_name(&mut self, name: &str) {
        let (canonical, base, file) = self.keymap_registry.resolve_named(name);
        self.keymap_name = canonical;
        self.keymap = MeetKeymap::load(base, file);
    }

    /// Replaces the loaded [`kerm_tui::KeymapRegistry`] and rebuilds [`MeetKeymap`].
    pub(crate) fn reload_keymaps(&mut self, registry: kerm_tui::KeymapRegistry) {
        self.keymap_registry = registry;
        let current = self.keymap_name.clone();
        self.apply_keymap_name(&current);
    }

    /// Applies an ad-hoc [`KeymapFile`] override on top of the active preset (test helper).
    #[cfg(test)]
    pub(crate) fn reload_keymap_file(&mut self, file: &KeymapFile) {
        self.keymap = MeetKeymap::load(self.keymap.preset, file);
    }

    /// Applies a theme by name from [`Self::theme_registry`], applying automatic light/dark
    /// resolution when enabled and preserving `NO_COLOR`.
    pub(crate) fn apply_theme_name(&mut self, name: &str) {
        let (canonical, resolved) = self.theme_registry.resolve_for_scheme(
            name,
            self.theme_auto,
            self.detected_color_scheme,
            self.theme.monochrome,
        );
        self.set_resolved_theme((canonical, resolved));
    }

    /// Previews an exact theme entry by name without automatic light/dark polarity flipping.
    pub(crate) fn apply_theme_preview(&mut self, name: &str) {
        let resolved = self.theme_registry.resolve(name, self.theme.monochrome);
        self.set_resolved_theme(resolved);
    }

    /// Commits a pre-resolved `(canonical_name, Theme)` pair and updates the room composer styling.
    pub(crate) fn set_resolved_theme(&mut self, (canonical, resolved): (String, Theme)) {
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

    /// Returns the sanitized display title for the active room (`--subject` if set, else room slug),
    /// or `None` when not in a room or when the sanitized title is empty.
    #[must_use]
    pub(crate) fn active_room_display_title(&self) -> Option<String> {
        let fallback = self.active_room.as_deref()?;
        let raw = self.launch.room_subject.as_deref().unwrap_or(fallback);
        let clean = kerm_tui::sanitize_terminal_text(raw);
        if clean.is_empty() {
            let clean_fallback = kerm_tui::sanitize_terminal_text(fallback);
            (!clean_fallback.is_empty()).then_some(clean_fallback)
        } else {
            Some(clean)
        }
    }

    /// Returns the sanitized display title for the active room (`--subject` if set, else room slug).
    #[must_use]
    pub(crate) fn room_display_title(&self, fallback: &str) -> String {
        self.active_room_display_title()
            .unwrap_or_else(|| fallback.to_owned())
    }

    /// Formats the room label for headers and status strips: displays `--subject` verbatim
    /// (sanitized) when present, and prepends `# ` only when falling back to a raw room slug.
    #[must_use]
    pub(crate) fn room_header_label(&self, fallback: &str) -> String {
        if let Some(subject) = self.launch.room_subject.as_deref() {
            let clean = kerm_tui::sanitize_terminal_text(subject);
            if !clean.is_empty() {
                return clean;
            }
        }
        let slug = self
            .active_room
            .as_deref()
            .map(kerm_tui::sanitize_terminal_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback.to_owned());
        if slug.starts_with('#') || slug.starts_with('@') {
            slug
        } else {
            format!("# {slug}")
        }
    }
}

/// Launch-time context and transient lobby resolution state.
#[derive(Debug, Default)]
pub(crate) struct LaunchContext {
    /// Human-readable title for the active room (from `--subject`, cleared when leaving).
    pub(crate) room_subject: Option<String>,
    /// One-shot subject passed via `--subject`, consumed on the initial room join.
    pub(crate) initial_subject: Option<String>,
    /// Whether `kerm-meet` was launched from `kerm-chat --from-chat`.
    pub(crate) from_chat: bool,
    /// Set once the user manually edits the lobby nickname field (prevents `/2/profile` overwrite).
    pub(crate) nick_edited: bool,
    /// True while an async 10-digit meeting code lookup is in flight.
    pub(crate) resolving_code: bool,
    /// Generation counter fencing stale 10-digit code resolution responses.
    pub(crate) code_resolve_generation: u64,
}
