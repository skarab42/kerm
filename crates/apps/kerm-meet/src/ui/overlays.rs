//! Centered Charm modal overlays delegating `/help` and `/theme` rendering to `kerm-tui`.

use kerm_tui::{
    HelpModalLabels, HelpSection, ThemePickerLabels, ThemePickerState, render_help_modal,
    render_theme_picker_modal,
};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use crate::state::{AppState, Overlay};

/// Renders active centered modal overlays above `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    match state.overlay {
        Overlay::None => {}
        Overlay::Help { scroll } => render_help(frame, area, state, scroll),
        Overlay::ThemePicker(picker) => render_theme_picker(frame, area, state, picker),
    }
}

fn render_theme_picker(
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
        t!("theme_picker.cancel"),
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

fn render_help(frame: &mut Frame<'_>, area: Rect, state: &AppState, scroll: u16) {
    let shortcuts_heading = t!("help.shortcuts_heading");
    let commands_heading = t!("help.commands_heading");
    let sections = [
        HelpSection {
            heading: &shortcuts_heading,
            rows: [
                ("m / v / h", "help.key_controls"),
                ("Tab / Shift+Tab", "help.key_focus"),
                ("l", "help.key_leave"),
                ("Ctrl+C", "help.key_quit"),
            ]
            .into_iter()
            .map(|(k, i18n_key)| (k.to_owned(), t!(i18n_key).into_owned()))
            .collect(),
        },
        HelpSection {
            heading: &commands_heading,
            rows: [
                ("/theme [name]", "help.cmd_theme"),
                ("/leave", "help.cmd_leave"),
                ("/help · /?", "help.cmd_help"),
                ("/quit · /q", "help.cmd_quit"),
            ]
            .into_iter()
            .map(|(k, i18n_key)| (k.to_owned(), t!(i18n_key).into_owned()))
            .collect(),
        },
    ];
    let title = t!("help.title");
    let scroll_lbl = t!("help.scroll");
    let close = t!("help.close");
    let labels = HelpModalLabels {
        title: &title,
        scroll: &scroll_lbl,
        close: &close,
    };
    let layout = render_help_modal(frame, area, (&sections, scroll), &labels, &state.theme);

    let mut regions = state.layout.get();
    regions.overlay_modal = layout.modal;
    regions.help_max_scroll = layout.max_scroll;
    regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}
