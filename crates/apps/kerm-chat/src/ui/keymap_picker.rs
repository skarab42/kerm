//! Centered `/keymap` modal picker delegating rendering to `kerm-tui`.

use kerm_tui::{KeymapPickerLabels, render_keymap_picker_modal};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use crate::state::{AppState, KeymapPickerState};

/// Renders the `/keymap` preset picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: KeymapPickerState,
) {
    let (title, current, select, apply, cancel) = (
        t!("keymap_picker.title"),
        t!("keymap_picker.current"),
        t!("keymap_picker.select"),
        t!("keymap_picker.apply"),
        t!("switcher.cancel"),
    );
    let (desc_default, desc_vim, desc_vscode) = (
        t!("keymap_picker.desc_default"),
        t!("keymap_picker.desc_vim"),
        t!("keymap_picker.desc_vscode"),
    );
    let labels = KeymapPickerLabels {
        title: &title,
        current: &current,
        descriptions: [&desc_default, &desc_vim, &desc_vscode],
        select: &select,
        apply: &apply,
        cancel: &cancel,
    };
    let layout = render_keymap_picker_modal(
        frame,
        area,
        picker,
        &labels,
        (&state.theme, &state.keymap.common),
    );

    let mut regions = state.layout.get();
    regions.overlay_modal = layout.modal;
    regions.overlay_list = layout.list;
    regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}
