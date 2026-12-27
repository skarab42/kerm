//! Dynamic `/help` modal and `/keymap` preset picker rendering driven by [`MeetKeymap`].

use kerm_tui::{
    CommonGlobalAction, HelpModalLabels, HelpSection, KeymapPickerLabels, KeymapPickerState,
    KeymapPreset, render_help_modal, render_keymap_picker_modal_with,
};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use crate::{
    keymap::{MeetControlsAction, MeetGlobalAction, MeetKeymap},
    state::AppState,
};

const MEET_KEYMAP_KEYS: KeymapPickerLabels<'static> = KeymapPickerLabels {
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
    cancel: "keymap_picker.cancel",
};

/// Renders the `/keymap` picker modal centered over `area`.
pub(super) fn render_keymap_picker(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: &KeymapPickerState,
) {
    let layout = render_keymap_picker_modal_with(
        frame,
        area,
        (picker, &state.keymap_registry),
        (&MEET_KEYMAP_KEYS, |k| t!(k).into_owned()),
        (&state.theme, &state.keymap.common),
    );

    let mut regions = state.layout.get();
    regions.overlay_modal = layout.modal;
    regions.keymap_list = layout.list;
    regions.keymap_list_offset = layout.offset;
    regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}

/// Renders the scrollable `/help` modal with keycaps dynamically derived from [`MeetKeymap`].
pub(super) fn render_help(frame: &mut Frame<'_>, area: Rect, state: &AppState, scroll: u16) {
    let shortcuts_heading = t!("help.shortcuts_heading");
    let commands_heading = t!("help.commands_heading");
    let sections = [
        HelpSection {
            heading: &shortcuts_heading,
            rows: build_shortcut_rows(&state.keymap),
        },
        HelpSection {
            heading: &commands_heading,
            rows: build_command_rows(),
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
    let layout = render_help_modal(
        frame,
        area,
        (&sections, scroll),
        &labels,
        (&state.theme, &state.keymap.common),
    );

    let mut regions = state.layout.get();
    regions.overlay_modal = layout.modal;
    regions.help_max_scroll = layout.max_scroll;
    regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}

fn build_shortcut_rows(km: &MeetKeymap) -> Vec<(String, String)> {
    use MeetControlsAction as C;
    let c = |a| km.controls.primary_key(a);
    let g = |a| km.common.global.primary_key(a);
    let groups: [(&[Option<String>], &str); 8] = [
        (
            &[c(C::ToggleMic), c(C::ToggleCamera), c(C::ToggleHand)],
            "help.key_controls",
        ),
        (
            &[c(C::ToggleVideoStage), c(C::NextSpeaker), c(C::PrevSpeaker)],
            "help.key_video",
        ),
        (
            &[c(C::OpenAudioPicker), c(C::OpenCameraPicker)],
            "help.key_audio",
        ),
        (
            &[
                c(C::MoveUp),
                c(C::MoveDown),
                c(C::JumpTop),
                c(C::JumpBottom),
            ],
            "help.key_nav",
        ),
        (
            &[
                g(CommonGlobalAction::FocusNext),
                g(CommonGlobalAction::FocusPrev),
            ],
            "help.key_focus",
        ),
        (
            &[km.global.primary_key(MeetGlobalAction::OpenThemePicker)],
            "help.key_theme",
        ),
        (&[c(C::LeaveRoom)], "help.key_leave"),
        (&[g(CommonGlobalAction::Quit)], "help.key_quit"),
    ];
    groups
        .into_iter()
        .filter_map(|(keys, i18n_key)| {
            let parts: Vec<&str> = keys.iter().flatten().map(String::as_str).collect();
            (!parts.is_empty()).then(|| (parts.join(" / "), t!(i18n_key).into_owned()))
        })
        .collect()
}

fn build_command_rows() -> Vec<(String, String)> {
    let available = KeymapPreset::available_names();
    crate::command::COMMAND_SPECS
        .iter()
        .map(|spec| {
            let desc = if spec.name == "keymap" {
                t!(spec.description_key, available = available.as_str()).into_owned()
            } else {
                t!(spec.description_key).into_owned()
            };
            (spec.usage.to_owned(), desc)
        })
        .collect()
}
