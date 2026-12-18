//! Localization keys for the `/theme` modal picker.

use kerm_tui::ThemePickerLabels;

pub(super) const CHAT_THEME_KEYS: ThemePickerLabels<'static> = ThemePickerLabels {
    title: "theme_picker.title",
    current: "theme_picker.current",
    custom: "theme_picker.custom",
    preview: "theme_picker.preview",
    apply: "theme_picker.apply",
    cancel: "switcher.cancel",
};
