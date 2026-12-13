//! Centered `/theme` modal picker delegating rendering to `kerm-tui`.

use kerm_tui::{ThemePickerLabels, render_theme_picker_modal_with};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use crate::state::{AppState, ThemePickerState};

const CHAT_THEME_KEYS: ThemePickerLabels<'static> = ThemePickerLabels {
    title: "theme_picker.title",
    current: "theme_picker.current",
    custom: "theme_picker.custom",
    preview: "theme_picker.preview",
    apply: "theme_picker.apply",
    cancel: "switcher.cancel",
};

/// Renders the `/theme` live-preview picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: &ThemePickerState,
) {
    let layout = render_theme_picker_modal_with(
        frame,
        area,
        (picker, &state.theme_registry),
        (&CHAT_THEME_KEYS, |k| t!(k).into_owned()),
        (&state.theme, &state.keymap.common),
    );

    let mut regions = state.layout.get();
    regions.overlay_modal = layout.modal;
    regions.overlay_list = layout.list;
    regions.overlay_list_offset = layout.offset;
    regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}
