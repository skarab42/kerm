//! Centered `/audio` and `/camera` device picker modal overlays.

use kerm_tui::{
    Theme, build_help_bar_line, list_window, modal_cancel_key, modal_confirm_key,
    modal_focus_next_key, modal_footer_key_rect, render_horizontal_divider, render_modal_frame,
    sanitize_terminal_text, truncate_to_width,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::state::{
    AppState, AudioPickerSection, AudioPickerState, CameraPickerState, LayoutRegions,
};

pub(super) fn render_audio_picker(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: &AudioPickerState,
) {
    let modal = render_modal_frame(
        frame,
        area,
        (64, 18),
        &t!("audio_picker.title"),
        &state.theme,
    );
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
    let (audio_input_list, audio_input_offset) = render_device_section(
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
    let (audio_output_list, audio_output_offset) = render_device_section(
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
    let regions = render_audio_picker_footer(frame, modal.outer, sections[4], state);
    state.layout.set(LayoutRegions {
        audio_input_list,
        audio_input_offset,
        audio_output_list,
        audio_output_offset,
        ..regions
    });
}

fn render_audio_picker_footer(
    frame: &mut Frame<'_>,
    modal_outer: Rect,
    area: Rect,
    state: &AppState,
) -> LayoutRegions {
    let common = &state.keymap.common;
    let (sw, app, can) = (
        t!("audio_picker.switch"),
        t!("device_picker.apply"),
        t!("device_picker.cancel"),
    );
    let cancel_key = modal_cancel_key(common);
    let mut pairs = Vec::with_capacity(3);
    if let Some(key) = modal_focus_next_key(common) {
        pairs.push((key, sw.as_ref()));
    }
    if let Some(key) = modal_confirm_key(common) {
        pairs.push((key, app.as_ref()));
    }
    if let Some(key) = cancel_key.clone() {
        pairs.push((key, can.as_ref()));
    }
    render_modal_footer(
        frame,
        (modal_outer, area),
        &pairs,
        cancel_key.as_deref(),
        state,
    )
}

fn audio_device_items(devices: &[kerm_meet_media::AudioDeviceInfo]) -> Vec<(&str, bool)> {
    devices
        .iter()
        .map(|d| (d.name.as_str(), d.is_default))
        .collect()
}

pub(super) fn render_camera_picker(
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
    let (camera_list, camera_list_offset) = render_device_section(
        frame,
        sections[0],
        &t!("camera_picker.heading"),
        &items,
        (picker.selected, true, &state.theme),
    );
    render_horizontal_divider(frame, sections[1], &state.theme, false);

    let common = &state.keymap.common;
    let (app_lbl, can_lbl) = (t!("device_picker.apply"), t!("device_picker.cancel"));
    let cancel_key = modal_cancel_key(common);
    let mut pairs = Vec::with_capacity(2);
    if let Some(key) = modal_confirm_key(common) {
        pairs.push((key, app_lbl.as_ref()));
    }
    if let Some(key) = cancel_key.clone() {
        pairs.push((key, can_lbl.as_ref()));
    }
    let regions = render_modal_footer(
        frame,
        (modal.outer, sections[2]),
        &pairs,
        cancel_key.as_deref(),
        state,
    );
    state.layout.set(LayoutRegions {
        camera_list,
        camera_list_offset,
        ..regions
    });
}

fn render_modal_footer(
    frame: &mut Frame<'_>,
    (modal_outer, area): (Rect, Rect),
    pairs: &[(String, &str)],
    cancel_key: Option<&str>,
    state: &AppState,
) -> LayoutRegions {
    let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    frame.render_widget(
        Paragraph::new(build_help_bar_line(&refs, &state.theme)),
        area,
    );
    LayoutRegions {
        overlay_modal: modal_outer,
        modal_cancel_btn: cancel_key
            .and_then(|key| modal_footer_key_rect(area, &refs, key))
            .unwrap_or_default(),
        ..state.layout.get()
    }
}

fn device_section_heading(
    heading: &str,
    total: usize,
    max_rows: usize,
    ctx: (usize, bool, &Theme),
) -> Line<'static> {
    let (selected, focused, theme) = ctx;
    let heading_color = if focused {
        theme.accent
    } else {
        theme.text_muted
    };
    let mut spans = vec![Span::styled(
        format!("  {heading}"),
        Style::default()
            .fg(heading_color)
            .add_modifier(Modifier::BOLD),
    )];
    if max_rows > 0 && total > max_rows {
        let pos = selected.min(total.saturating_sub(1)) + 1;
        spans.push(Span::styled(
            format!(" ({pos}/{total})"),
            Style::default().fg(theme.text_muted),
        ));
    }
    Line::from(spans)
}

fn render_device_section(
    frame: &mut Frame<'_>,
    area: Rect,
    heading: &str,
    devices: &[(&str, bool)],
    ctx: (usize, bool, &Theme),
) -> (Rect, usize) {
    let (selected, focused, theme) = ctx;
    let max_rows = usize::from(area.height.saturating_sub(1));
    let mut lines = vec![device_section_heading(
        heading,
        devices.len(),
        max_rows,
        ctx,
    )];
    let hit_region = if devices.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("    {}", t!("device_picker.empty")),
            Style::default().fg(theme.text_muted),
        )));
        (Rect::default(), 0)
    } else {
        let (scroll_offset, _) = list_window(selected, devices.len(), max_rows);
        let max_w = usize::from(area.width).saturating_sub(6);
        for (idx, &dev) in devices
            .iter()
            .enumerate()
            .skip(scroll_offset)
            .take(max_rows)
        {
            lines.push(format_device_row(
                dev,
                idx == selected,
                focused,
                max_w,
                theme,
            ));
        }
        let rows_rect = if max_rows > 0 {
            Rect::new(
                area.x,
                area.y.saturating_add(1),
                area.width,
                area.height.saturating_sub(1),
            )
        } else {
            Rect::default()
        };
        (rows_rect, scroll_offset)
    };
    frame.render_widget(Paragraph::new(lines), area);
    hit_region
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

#[cfg(test)]
mod tests {
    use kerm_meet_media::{AudioDeviceInfo, AudioDevices, CameraDeviceInfo};
    use kerm_tui::{KeymapFile, KeymapPreset, ThemePreset};
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};

    use crate::{
        i18n::TestLocaleGuard,
        keymap::MeetKeymap,
        state::{AppState, AudioPickerState, CameraPickerState, Overlay, Screen},
        ui::draw,
    };

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn render_picker_frame(state: &AppState) -> Result<(String, String), std::convert::Infallible> {
        let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
        terminal.draw(|frame| draw(frame, state))?;
        let buffer = terminal.backend().buffer();
        let rect = state.layout.get().modal_cancel_btn;
        let slice: String = (rect.y..rect.bottom())
            .flat_map(|y| (rect.x..rect.right()).map(move |x| buffer[(x, y)].symbol()))
            .collect();
        let frame_text = (0..24)
            .map(|y| (0..80).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        Ok((frame_text, slice))
    }

    fn assert_picker_keymap_behavior(
        overlay: &Overlay,
        extra_expected: &[(&str, &str)],
        custom: &MeetKeymap,
        unbound: &MeetKeymap,
    ) -> TestResult {
        for (idx, labels) in [("en", "Apply", "Cancel"), ("fr", "Appliquer", "Annuler")]
            .into_iter()
            .enumerate()
        {
            assert_picker_locale(
                overlay,
                labels,
                extra_expected.get(idx).copied(),
                (custom, unbound),
            )?;
        }
        Ok(())
    }

    fn assert_picker_locale(
        overlay: &Overlay,
        (locale, apply_lbl, cancel_lbl): (&str, &str, &str),
        extra: Option<(&str, &str)>,
        (custom, unbound): (&MeetKeymap, &MeetKeymap),
    ) -> TestResult {
        let _locale = TestLocaleGuard::set(locale);
        let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
        state.screen = Screen::Room;
        state.keymap = custom.clone();
        state.overlay = overlay.clone();

        let (text, cancel_slice) = render_picker_frame(&state)?;
        assert_picker_custom(&text, &cancel_slice, (apply_lbl, cancel_lbl), extra);
        assert_ne!(state.layout.get().modal_cancel_btn, Rect::default());

        state.keymap = unbound.clone();
        let (unbound_text, unbound_cancel) = render_picker_frame(&state)?;
        if let Some((_, label)) = extra {
            assert!(!unbound_text.contains(label));
        }
        assert!(!unbound_text.contains(apply_lbl) && !unbound_text.contains(cancel_lbl));
        assert_eq!(state.layout.get().modal_cancel_btn, Rect::default());
        assert_eq!(unbound_cancel, "");
        Ok(())
    }

    fn assert_picker_custom(
        text: &str,
        cancel_slice: &str,
        (apply_lbl, cancel_lbl): (&str, &str),
        extra: Option<(&str, &str)>,
    ) {
        if let Some((key, label)) = extra {
            assert!(text.contains(&format!("[{key}] {label}")), "{text}");
        }
        assert!(text.contains(&format!("[Ctrl+Y] {apply_lbl}")), "{text}");
        assert_eq!(cancel_slice, format!("[Ctrl+Q] {cancel_lbl}"));
    }

    #[test]
    fn device_picker_footers_resolve_custom_keymap_unbinding_and_cancel_hit_rect() -> TestResult {
        let custom = MeetKeymap::load(
            KeymapPreset::Default,
            &KeymapFile::parse_toml(
                "[common.global]\nfocus_next = [\"F6\"]\ndismiss = [\"Ctrl+Q\"]\n\
                 [common.nav]\nconfirm = [\"Ctrl+Y\"]\ncancel = []\n",
            ),
        );
        let unbound = MeetKeymap::load(
            KeymapPreset::Default,
            &KeymapFile::parse_toml(
                "[common.global]\nfocus_next = []\ndismiss = []\n\
                 [common.nav]\nconfirm = []\ncancel = []\n",
            ),
        );

        let audio = Overlay::AudioPicker(AudioPickerState::open(
            AudioDevices {
                inputs: vec![AudioDeviceInfo {
                    name: "USB Mic".to_owned(),
                    is_default: true,
                }],
                outputs: vec![AudioDeviceInfo {
                    name: "Headphones".to_owned(),
                    is_default: true,
                }],
            },
            None,
            None,
        ));
        assert_picker_keymap_behavior(
            &audio,
            &[("F6", "Switch"), ("F6", "Changer")],
            &custom,
            &unbound,
        )?;

        let camera = Overlay::CameraPicker(CameraPickerState::open(
            vec![CameraDeviceInfo {
                name: "USB HD Cam".to_owned(),
                is_default: true,
            }],
            None,
        ));
        assert_picker_keymap_behavior(&camera, &[], &custom, &unbound)?;
        Ok(())
    }
}
