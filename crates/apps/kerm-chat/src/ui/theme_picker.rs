//! Centered Charm-styled `/theme` modal picker delegating rendering to `kerm-tui`.

use kerm_tui::{ThemePickerLabels, render_theme_picker_modal};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use crate::state::{AppState, ThemePickerState};

/// Renders the `/theme` live-preview picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: ThemePickerState,
) {
    let (title, current, preview, apply, cancel) = (
        t!("theme_picker.title"),
        t!("theme_picker.current"),
        t!("theme_picker.preview"),
        t!("theme_picker.apply"),
        t!("switcher.cancel"),
    );
    let labels = ThemePickerLabels {
        title: &title,
        current: &current,
        preview: &preview,
        apply: &apply,
        cancel: &cancel,
    };
    let layout = render_theme_picker_modal(frame, area, picker, &labels, &state.theme);

    let mut regions = state.layout.get();
    regions.overlay_modal = layout.modal;
    regions.theme_list = layout.list;
    regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}
