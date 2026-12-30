//! Dynamic `/help` modal and `/keymap` preset picker rendering driven by [`MeetKeymap`].

use kerm_tui::{
    CommonComposerAction, CommonGlobalAction, HelpModalLabels, HelpSection, KeymapPickerLabels,
    KeymapPickerState, KeymapPreset, render_help_modal, render_keymap_picker_modal_with,
};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use crate::{
    keymap::{MeetControlsAction, MeetGlobalAction, MeetKeymap, MeetLobbyAction},
    state::AppState,
};

const MEET_KEYMAP_KEYS: KeymapPickerLabels<'static> = KeymapPickerLabels {
    title: "keymap_picker.title",
    current: "keymap_picker.current",
    custom: "keymap_picker.custom",
    base: "keymap_picker.base",
    descriptions: ["keymap_picker.desc_default", "keymap_picker.desc_vim"],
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

fn push_shortcut_row(rows: &mut Vec<(String, String)>, keys: &[Option<String>], i18n_key: &str) {
    let parts: Vec<&str> = keys.iter().flatten().map(String::as_str).collect();
    if !parts.is_empty() {
        rows.push((parts.join(" / "), t!(i18n_key).into_owned()));
    }
}

fn push_controls_rows(rows: &mut Vec<(String, String)>, km: &MeetKeymap) {
    use MeetControlsAction as C;
    const CONTROL_GROUPS: &[(&[C], &str)] = &[
        (
            &[C::ToggleMic, C::ToggleCamera, C::ToggleHand],
            "help.key_controls",
        ),
        (
            &[C::ToggleVideoStage, C::NextSpeaker, C::PrevSpeaker],
            "help.key_video",
        ),
        (&[C::OpenAudioPicker, C::OpenCameraPicker], "help.key_audio"),
        (
            &[C::MoveUp, C::MoveDown, C::JumpTop, C::JumpBottom],
            "help.key_nav",
        ),
        (&[C::PageUp, C::PageDown], "help.key_page"),
        (&[C::HalfPageUp, C::HalfPageDown], "help.key_half_page"),
    ];
    for &(actions, i18n_key) in CONTROL_GROUPS {
        let keys: Vec<Option<String>> = actions
            .iter()
            .map(|&a| km.controls.primary_key(a))
            .collect();
        push_shortcut_row(rows, &keys, i18n_key);
    }
}

fn build_shortcut_rows(km: &MeetKeymap) -> Vec<(String, String)> {
    use CommonComposerAction as Comp;
    use CommonGlobalAction as G;
    use MeetControlsAction as C;
    let g = |a| km.common.global.primary_key(a);
    let comp = |a| km.composer.primary_key(a);
    let mut rows = Vec::with_capacity(12);
    push_controls_rows(&mut rows, km);
    push_shortcut_row(
        &mut rows,
        &[g(G::FocusNext), g(G::FocusPrev)],
        "help.key_focus",
    );
    push_shortcut_row(
        &mut rows,
        &[
            comp(Comp::Send),
            comp(Comp::Newline),
            comp(Comp::ClearInput),
        ],
        "help.key_composer",
    );
    push_shortcut_row(
        &mut rows,
        &[km.lobby.primary_key(MeetLobbyAction::RandomRoom)],
        "help.key_lobby",
    );
    push_shortcut_row(
        &mut rows,
        &[km.global.primary_key(MeetGlobalAction::OpenThemePicker)],
        "help.key_theme",
    );
    push_shortcut_row(
        &mut rows,
        &[km.controls.primary_key(C::OpenHelp)],
        "help.key_help",
    );
    push_shortcut_row(&mut rows, &[g(G::Redraw)], "help.key_redraw");
    push_shortcut_row(
        &mut rows,
        &[km.controls.primary_key(C::LeaveRoom)],
        "help.key_leave",
    );
    push_shortcut_row(&mut rows, &[g(G::Quit)], "help.key_quit");
    rows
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
