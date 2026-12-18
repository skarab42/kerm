//! Localization keys for the `/keymap` modal picker.

use kerm_tui::KeymapPickerLabels;

pub(super) const CHAT_KEYMAP_KEYS: KeymapPickerLabels<'static> = KeymapPickerLabels {
    title: "keymap_picker.title",
    current: "keymap_picker.current",
    custom: "keymap_picker.custom",
    base: "keymap_picker.base",
    descriptions: [
        "keymap_picker.desc_default",
        "keymap_picker.desc_vim",
        "keymap_picker.desc_vscode",
    ],
    select: "keymap_picker.select",
    apply: "keymap_picker.apply",
    cancel: "switcher.cancel",
};
