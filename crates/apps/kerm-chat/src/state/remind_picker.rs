//! Post reminder time-picker modal state (`m` on a selected message).

use kerm_chat_api::ReminderPreset;
use kerm_tui::{ComposerStyle, Theme, configure_composer_textarea, new_composer_textarea};
use ratatui_textarea::TextArea;
use rust_i18n::t;
use uuid::Uuid;

/// Active focus inside the post reminder picker modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum RemindPickerFocus {
    /// Navigating the 5 quick reminder preset rows.
    #[default]
    Presets,
    /// Typing a custom date/time expression (`+30m`, `in 2h`, `18:00`, `tomorrow 09:00`, `YYYY-MM-DD HH:MM`).
    Custom,
}

/// Interactive state for `Overlay::RemindPicker`.
#[derive(Debug, Clone)]
pub(crate) struct RemindPickerState {
    pub(crate) post_id: Uuid,
    pub(crate) preview: String,
    pub(crate) selected_preset: usize,
    pub(crate) focus: RemindPickerFocus,
    pub(crate) custom_enabled: bool,
    pub(crate) custom_input: TextArea<'static>,
    pub(crate) error: Option<String>,
    pub(crate) submitting: bool,
}

impl RemindPickerState {
    /// Opens the reminder picker for `post_id` with a sanitized 1-line preview.
    #[must_use]
    pub(crate) fn open(
        post_id: Uuid,
        preview: String,
        custom_enabled: bool,
        theme: &Theme,
    ) -> Self {
        let placeholder = t!("reminders.custom_placeholder").into_owned();
        let custom_input = new_composer_textarea(ComposerStyle::new(theme, &placeholder, false));
        Self {
            post_id,
            preview,
            selected_preset: 0,
            focus: RemindPickerFocus::Presets,
            custom_enabled,
            custom_input,
            error: None,
            submitting: false,
        }
    }

    /// Returns the single-line custom date/time text currently in the input buffer.
    #[must_use]
    pub(crate) fn custom_text(&self) -> &str {
        self.custom_input.lines().first().map_or("", String::as_str)
    }

    /// Returns the currently highlighted [`ReminderPreset`].
    #[must_use]
    pub(crate) fn selected_preset_value(&self) -> ReminderPreset {
        ReminderPreset::ALL
            .get(self.selected_preset)
            .copied()
            .unwrap_or(ReminderPreset::Minutes30)
    }

    /// Reapplies theme styling and cursor visibility to `custom_input`.
    pub(crate) fn configure_input(&mut self, theme: &Theme) {
        let placeholder = t!("reminders.custom_placeholder").into_owned();
        let focused = self.custom_enabled && self.focus == RemindPickerFocus::Custom;
        configure_composer_textarea(
            &mut self.custom_input,
            ComposerStyle::new(theme, &placeholder, focused),
        );
    }

    /// Moves preset selection by `delta` with wrapping and clears any inline error.
    pub(crate) fn move_preset(&mut self, delta: isize) {
        if let Some(next) =
            kerm_tui::wrap_index(self.selected_preset, delta, ReminderPreset::ALL.len())
        {
            self.selected_preset = next;
            self.error = None;
        }
    }

    /// Switches focus between `Presets` and `Custom` when custom reminders are enabled.
    pub(crate) fn toggle_focus(&mut self, theme: &Theme) {
        if !self.custom_enabled {
            return;
        }
        self.focus = match self.focus {
            RemindPickerFocus::Presets => RemindPickerFocus::Custom,
            RemindPickerFocus::Custom => RemindPickerFocus::Presets,
        };
        self.error = None;
        self.configure_input(theme);
    }

    /// Focuses `Presets` and updates `custom_input` styling.
    pub(crate) fn focus_presets(&mut self, theme: &Theme) {
        if self.focus != RemindPickerFocus::Presets {
            self.focus = RemindPickerFocus::Presets;
            self.configure_input(theme);
        }
    }

    /// Focuses `Custom` when enabled and updates `custom_input` styling.
    pub(crate) fn focus_custom(&mut self, theme: &Theme) {
        if self.custom_enabled && self.focus != RemindPickerFocus::Custom {
            self.focus = RemindPickerFocus::Custom;
            self.configure_input(theme);
        }
    }
}

impl PartialEq for RemindPickerState {
    fn eq(&self, other: &Self) -> bool {
        self.post_id == other.post_id
            && self.preview == other.preview
            && self.selected_preset == other.selected_preset
            && self.focus == other.focus
            && self.custom_enabled == other.custom_enabled
            && self.custom_text() == other.custom_text()
            && self.error == other.error
            && self.submitting == other.submitting
    }
}

impl Eq for RemindPickerState {}
