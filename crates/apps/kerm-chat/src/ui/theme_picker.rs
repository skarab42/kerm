//! Localization keys for the `/theme` modal picker.

use kerm_tui::ThemePickerLabels;

pub(super) const CHAT_THEME_KEYS: ThemePickerLabels<'static> = ThemePickerLabels {
    title: "theme_picker.title",
    dark: "theme_picker.dark",
    light: "theme_picker.light",
    current: "theme_picker.current",
    custom: "theme_picker.custom",
    preview: "theme_picker.preview",
    apply: "theme_picker.apply",
    cancel: "switcher.cancel",
    auto_on: "theme_picker.auto_on",
    auto_off: "theme_picker.auto_off",
};
