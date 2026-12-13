//! Centered modal overlays for `/help`, `/theme` (`kerm-tui`), `/audio`, and `/camera`.

use kerm_tui::{
    HelpModalLabels, HelpSection, NotifySettingsLabels, NotifySettingsValues, Theme,
    ThemePickerLabels, ThemePickerState, build_help_bar_line, list_window, modal_footer_esc_rect,
    render_help_modal, render_horizontal_divider, render_modal_frame,
    render_notify_settings_modal_with, render_theme_picker_modal, sanitize_terminal_text,
    truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::state::{AppState, AudioPickerSection, AudioPickerState, CameraPickerState, Overlay};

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

/// Renders active centered modal overlays above `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    match &state.overlay {
        Overlay::None => {}
        Overlay::Help { scroll } => render_help(frame, area, state, *scroll),
        Overlay::ThemePicker(picker) => render_theme_picker(frame, area, state, *picker),
        Overlay::AudioPicker(picker) => render_audio_picker(frame, area, state, picker),
        Overlay::CameraPicker(picker) => render_camera_picker(frame, area, state, picker),
        Overlay::NotifySettings(modal) => {
            let cfg = state.notifications;
            let values = NotifySettingsValues {
                selected_mode: cfg.mode.as_index(),
                options: [cfg.desktop, cfg.bell, cfg.title_badge, cfg.preview],
            };
            let layout = render_notify_settings_modal_with(
                frame,
                area,
                (*modal, values, state.notify_caps),
                (
                    &MEET_NOTIFY_KEYS,
                    ("notify.backend_native", "notify.backend_ssh"),
                    |k| t!(k).into_owned(),
                ),
                &state.theme,
            );
            let mut regions = state.layout.get();
            regions.overlay_modal = layout.modal;
            regions.notify_list = layout.list;
            regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
            state.layout.set(regions);
        }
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

fn render_audio_picker(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: &AudioPickerState,
) {
    let title = t!("audio_picker.title");
    let modal = render_modal_frame(frame, area, (64, 18), &title, &state.theme);
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(4),
            Constraint::Length(1),
            Constraint::Min(4),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .split(modal.inner);

    let inputs = audio_device_items(&picker.devices.inputs);
    let outputs = audio_device_items(&picker.devices.outputs);
    render_device_section(
        frame,
        sections[0],
        &t!("audio_picker.inputs_heading"),
        &inputs,
        (
            picker.input_selected,
            picker.section == AudioPickerSection::Input,
            &state.theme,
        ),
    );
    render_device_section(
        frame,
        sections[2],
        &t!("audio_picker.outputs_heading"),
        &outputs,
        (
            picker.output_selected,
            picker.section == AudioPickerSection::Output,
            &state.theme,
        ),
    );
    render_horizontal_divider(frame, sections[3], &state.theme, false);
    let (sw, app, can) = (
        t!("audio_picker.switch"),
        t!("device_picker.apply"),
        t!("device_picker.cancel"),
    );
    let pairs = [
        ("Tab", sw.as_ref()),
        ("↵", app.as_ref()),
        ("Esc", can.as_ref()),
    ];
    render_modal_footer(frame, modal.outer, sections[4], &pairs, state);
}

fn audio_device_items(devices: &[kerm_meet_media::AudioDeviceInfo]) -> Vec<(&str, bool)> {
    devices
        .iter()
        .map(|d| (d.name.as_str(), d.is_default))
        .collect()
}

fn render_camera_picker(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: &CameraPickerState,
) {
    let title = t!("camera_picker.title");
    let modal = render_modal_frame(frame, area, (64, 14), &title, &state.theme);

    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(4),    // camera devices
            Constraint::Length(1), // divider
            Constraint::Length(1), // footer keycaps
        ])
        .split(modal.inner);

    let items: Vec<(&str, bool)> = picker
        .devices
        .iter()
        .map(|d| (d.name.as_str(), d.is_default))
        .collect();
    render_device_section(
        frame,
        sections[0],
        &t!("camera_picker.heading"),
        &items,
        (picker.selected, true, &state.theme),
    );
    render_horizontal_divider(frame, sections[1], &state.theme, false);

    let (app_lbl, can_lbl) = (t!("device_picker.apply"), t!("device_picker.cancel"));
    let pairs = [("↵", app_lbl.as_ref()), ("Esc", can_lbl.as_ref())];
    render_modal_footer(frame, modal.outer, sections[2], &pairs, state);
}

fn render_modal_footer(
    frame: &mut Frame<'_>,
    modal_outer: Rect,
    area: Rect,
    pairs: &[(&str, &str)],
    state: &AppState,
) {
    let footer = build_help_bar_line(pairs, &state.theme);
    frame.render_widget(Paragraph::new(footer), area);

    let mut regions = state.layout.get();
    regions.overlay_modal = modal_outer;
    regions.modal_cancel_btn = modal_footer_esc_rect(area, pairs).unwrap_or_default();
    state.layout.set(regions);
}

fn render_device_section(
    frame: &mut Frame<'_>,
    area: Rect,
    heading: &str,
    devices: &[(&str, bool)],
    ctx: (usize, bool, &Theme),
) {
    let (selected, focused, theme) = ctx;
    let heading_color = if focused {
        theme.accent
    } else {
        theme.text_muted
    };
    let max_rows = usize::from(area.height.saturating_sub(1));
    let mut heading_spans = vec![Span::styled(
        format!("  {heading}"),
        Style::default()
            .fg(heading_color)
            .add_modifier(Modifier::BOLD),
    )];
    if max_rows > 0 && devices.len() > max_rows {
        let pos = selected.min(devices.len().saturating_sub(1)) + 1;
        heading_spans.push(Span::styled(
            format!(" ({pos}/{})", devices.len()),
            Style::default().fg(theme.text_muted),
        ));
    }
    let mut lines = vec![Line::from(heading_spans)];

    if devices.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("    {}", t!("device_picker.empty")),
            Style::default().fg(theme.text_muted),
        )));
    } else {
        let (scroll_offset, _) = list_window(selected, devices.len(), max_rows);
        let max_w = usize::from(area.width).saturating_sub(6);
        for (idx, &(name, is_default)) in devices
            .iter()
            .enumerate()
            .skip(scroll_offset)
            .take(max_rows)
        {
            lines.push(format_device_row(
                (name, is_default),
                idx == selected,
                focused,
                max_w,
                theme,
            ));
        }
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn format_device_row(
    device: (&str, bool),
    is_selected: bool,
    focused: bool,
    max_w: usize,
    theme: &Theme,
) -> Line<'static> {
    let (name, is_default) = device;
    let clean = sanitize_terminal_text(name);
    let label = if is_default {
        format!("{clean} ({})", t!("device_picker.default_tag"))
    } else {
        clean
    };
    let trimmed = truncate_to_width(&label, max_w);
    let marker = if is_selected && focused {
        "▸ "
    } else if is_selected {
        "• "
    } else {
        "  "
    };
    let style = if is_selected && focused {
        theme.selection_style()
    } else if is_selected {
        Style::default().fg(theme.text).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    Line::from(vec![
        Span::raw("  "),
        Span::styled(format!("{marker}{trimmed}"), style),
    ])
}

fn render_help(frame: &mut Frame<'_>, area: Rect, state: &AppState, scroll: u16) {
    let shortcuts_heading = t!("help.shortcuts_heading");
    let commands_heading = t!("help.commands_heading");
    let sections = [
        HelpSection {
            heading: &shortcuts_heading,
            rows: [
                ("m / v / h", "help.key_controls"),
                ("w / n / p", "help.key_video"),
                ("a / c", "help.key_audio"),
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
            rows: crate::command::COMMAND_SPECS
                .iter()
                .map(|spec| (spec.usage.to_owned(), t!(spec.description_key).into_owned()))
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
