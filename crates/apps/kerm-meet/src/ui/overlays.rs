//! Centered modal overlays for `/help`, `/theme`, `/keymap`, `/audio`, `/camera`, `/notify`, and `/update`.

use kerm_tui::{
    NotifySettingsLabels, NotifySettingsValues, ThemePickerLabels, UpdateOverlayRef,
    render_notify_settings_modal_with, render_theme_picker_modal_with, render_update_overlay_with,
};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use crate::state::{AppState, LayoutRegions, Overlay};

const MEET_NOTIFY_KEYS: NotifySettingsLabels<'static> = NotifySettingsLabels {
    title: "notify.title",
    section_mode: "notify.section_mode",
    modes: ["notify.mode_off", "notify.mode_chat", "notify.mode_all"],
    section_options: "notify.section_options",
    options: [
        "notify.opt_desktop",
        "notify.opt_bell",
        "notify.opt_title_badge",
        "notify.opt_preview",
    ],
    backend_line: "notify.backend",
    hint_toggle: "notify.action_toggle",
    hint_test: "notify.action_test",
    hint_close: "help.close",
};

const MEET_THEME_KEYS: ThemePickerLabels<'static> = ThemePickerLabels {
    title: "theme_picker.title",
    dark: "theme_picker.dark",
    light: "theme_picker.light",
    current: "theme_picker.current",
    custom: "theme_picker.custom",
    preview: "theme_picker.preview",
    apply: "theme_picker.apply",
    cancel: "theme_picker.cancel",
    auto_on: "theme_picker.auto_on",
    auto_off: "theme_picker.auto_off",
};

/// Renders active centered modal overlays above `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    match &state.overlay {
        Overlay::None => {}
        Overlay::Help { scroll } => super::help::render_help(frame, area, state, *scroll),
        Overlay::ThemePicker(picker) => {
            let layout = render_theme_picker_modal_with(
                frame,
                area,
                (picker, &state.theme_registry, state.theme_auto),
                (&MEET_THEME_KEYS, |k| t!(k).into_owned()),
                (&state.theme, &state.keymap.common),
            );
            state.layout.set(LayoutRegions {
                overlay_modal: layout.modal,
                theme_list: layout.list,
                theme_list_offset: layout.offset,
                modal_cancel_btn: layout.cancel_btn.unwrap_or_default(),
                ..state.layout.get()
            });
        }
        Overlay::KeymapPicker(picker) => {
            super::help::render_keymap_picker(frame, area, state, picker);
        }
        Overlay::AudioPicker(picker) => {
            super::device_pickers::render_audio_picker(frame, area, state, picker);
        }
        Overlay::CameraPicker(picker) => {
            super::device_pickers::render_camera_picker(frame, area, state, picker);
        }
        Overlay::NotifySettings(modal) => render_notify_settings(frame, area, state, *modal),
        Overlay::Update(m) => render_meet_update_overlay(
            frame,
            area,
            state,
            UpdateOverlayRef::Update(m, state.spinner()),
        ),
        Overlay::WhatsNew(m) => {
            render_meet_update_overlay(frame, area, state, UpdateOverlayRef::WhatsNew(m));
        }
    }
}

fn render_notify_settings(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: kerm_tui::NotifySettingsState,
) {
    let cfg = state.notifications;
    let values = NotifySettingsValues {
        selected_mode: cfg.mode.as_index(),
        options: [cfg.desktop, cfg.bell, cfg.title_badge, cfg.preview],
    };
    let layout = render_notify_settings_modal_with(
        frame,
        area,
        (modal, values, state.notify_caps),
        (
            &MEET_NOTIFY_KEYS,
            ("notify.backend_native", "notify.backend_ssh"),
            |k| t!(k).into_owned(),
        ),
        (&state.theme, &state.keymap.common),
    );
    state.layout.set(LayoutRegions {
        overlay_modal: layout.modal,
        notify_list: layout.list,
        modal_cancel_btn: layout.cancel_btn.unwrap_or_default(),
        ..state.layout.get()
    });
}

fn render_meet_update_overlay(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    overlay: UpdateOverlayRef<'_>,
) {
    let layout = render_update_overlay_with(
        frame,
        area,
        overlay,
        ("kerm-meet", "help.scroll", "help.close", |k| {
            t!(k).into_owned()
        }),
        (&state.theme, &state.keymap.common),
    );
    state.layout.set(LayoutRegions {
        overlay_modal: layout.modal,
        overlay_max_scroll: layout.max_scroll,
        modal_cancel_btn: layout.cancel_btn.unwrap_or_default(),
        ..state.layout.get()
    });
}
