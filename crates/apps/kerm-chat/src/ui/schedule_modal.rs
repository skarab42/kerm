//! Centered frameless surface-elevated schedule time-picker modal (`Alt+S` / reschedule `r`).

use kerm_chat_core::scheduled::{SchedulePreset, SchedulePresetKind};
use kerm_tui::{Theme, modal_focus_next_key, render_modal_divider, render_modal_frame};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph, Wrap},
};
use rust_i18n::t;

use super::{
    help_bar::{ModalNavMode, render_nav_tab_confirm_cancel_footer},
    sidebar::truncate_to_width,
};
use crate::{
    format::{format_scheduled_timestamp, sanitize_terminal_text},
    state::{AppState, ScheduleModalFocus, ScheduleModalState},
};

/// Renders the centered schedule time-picker modal.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ScheduleModalState,
) {
    let title = if modal.is_reschedule() {
        t!("scheduled.modal_title_reschedule").into_owned()
    } else {
        t!("scheduled.modal_title").into_owned()
    };
    let modal_h = u16::try_from(modal.presets.len())
        .unwrap_or(5)
        .saturating_add(10)
        .min(area.height.saturating_sub(2));
    let modal_w = 70.min(area.width.saturating_sub(2));
    let frame_areas = render_modal_frame(frame, area, (modal_w, modal_h), &title, &state.theme);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(u16::try_from(modal.presets.len()).unwrap_or(5).max(1)),
            Constraint::Length(1), // divider
            Constraint::Length(1), // custom label
            Constraint::Length(1), // custom input
            Constraint::Length(2), // error or format hint (wrapped)
            Constraint::Length(1), // footer
        ])
        .split(frame_areas.inner);

    let mut regions = state.layout.get();
    regions.overlay_modal = frame_areas.outer;
    regions.overlay_list = chunks[0];
    regions.overlay_list_offset = 0;
    state.layout.set(regions);

    render_presets(frame, chunks[0], modal, &state.theme);
    render_modal_divider(frame, chunks[1], &state.theme);
    render_custom_section(frame, (chunks[2], chunks[3], chunks[4]), state, modal);

    render_nav_tab_confirm_cancel_footer(
        frame,
        chunks[5],
        state,
        ModalNavMode::Vertical,
        (
            &t!("scheduled.footer_select"),
            &t!("scheduled.footer_custom"),
            &t!("scheduled.footer_confirm"),
            &t!("help_modal.close"),
        ),
    );
}

fn render_presets(frame: &mut Frame<'_>, area: Rect, modal: &ScheduleModalState, theme: &Theme) {
    let focused = modal.focus == ScheduleModalFocus::Presets;
    let width = usize::from(area.width);
    let items: Vec<ListItem<'static>> = modal
        .presets
        .iter()
        .enumerate()
        .map(|(idx, preset)| {
            build_preset_row(preset, idx == modal.selected_preset, focused, width, theme)
        })
        .collect();
    let mut list_state = ListState::default();
    if focused && !items.is_empty() {
        list_state.select(Some(modal.selected_preset));
    }
    frame.render_stateful_widget(List::new(items), area, &mut list_state);
}

fn build_preset_row(
    preset: &SchedulePreset,
    selected: bool,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> ListItem<'static> {
    let bar = if selected && focused {
        Span::styled("▎ ", Style::default().fg(theme.accent))
    } else {
        Span::raw("  ")
    };
    let label_text = preset_label(preset.kind);
    let ts_text = format_scheduled_timestamp(preset.scheduled_at_ms);
    let ts_w = Span::raw(&ts_text).width();
    let max_label_w = width.saturating_sub(2 + ts_w + 2);
    let label = truncate_to_width(&label_text, max_label_w);
    let label_w = Span::raw(&label).width();
    let pad = width.saturating_sub(2 + label_w + ts_w).max(1);

    let label_style = if selected && focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let ts_style = if selected && focused {
        Style::default().fg(theme.accent_secondary)
    } else {
        Style::default().fg(theme.text_muted)
    };
    ListItem::new(Line::from(vec![
        bar,
        Span::styled(label, label_style),
        Span::raw(" ".repeat(pad)),
        Span::styled(ts_text, ts_style),
    ]))
}

fn render_custom_section(
    frame: &mut Frame<'_>,
    (label_area, input_area, hint_area): (Rect, Rect, Rect),
    state: &AppState,
    modal: &ScheduleModalState,
) {
    let theme = &state.theme;
    let custom_focused = modal.focus == ScheduleModalFocus::CustomInput;
    let label_style = if custom_focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let custom_label = modal_focus_next_key(&state.keymap.common).map_or_else(
        || t!("scheduled.custom_label_no_key").into_owned(),
        |key| t!("scheduled.custom_label", key = key.as_str()).into_owned(),
    );
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(custom_label, label_style))),
        label_area,
    );
    render_custom_input(
        frame,
        input_area,
        &modal.custom_input,
        custom_focused,
        theme,
    );
    let feedback_line = modal.error.as_ref().map_or_else(
        || {
            Line::from(Span::styled(
                t!("scheduled.custom_hint").into_owned(),
                Style::default()
                    .fg(theme.text_muted)
                    .add_modifier(Modifier::DIM),
            ))
        },
        |err| {
            Line::from(Span::styled(
                sanitize_terminal_text(err),
                Style::default()
                    .fg(theme.error)
                    .add_modifier(Modifier::BOLD),
            ))
        },
    );
    frame.render_widget(
        Paragraph::new(feedback_line).wrap(Wrap { trim: true }),
        hint_area,
    );
}

fn render_custom_input(
    frame: &mut Frame<'_>,
    area: Rect,
    value: &str,
    focused: bool,
    theme: &Theme,
) {
    kerm_tui::fill_surface(frame, area, theme.surface_input);
    let (bar_glyph, bar_style) = kerm_tui::input_accent_bar(focused, theme);
    let prompt_fg = if focused {
        theme.accent
    } else {
        theme.text_muted
    };
    let prompt = Span::styled(
        "❯ ",
        Style::default().fg(prompt_fg).add_modifier(Modifier::BOLD),
    );
    let mut spans = vec![Span::styled(format!("{bar_glyph} "), bar_style), prompt];
    if value.is_empty() {
        if focused {
            spans.push(Span::styled("█", Style::default().fg(theme.accent)));
        }
        spans.push(Span::styled(
            t!("scheduled.custom_placeholder").into_owned(),
            Style::default().fg(theme.text_muted),
        ));
    } else {
        let text_budget = usize::from(area.width).saturating_sub(4 + usize::from(focused));
        let visible = kerm_tui::tail_to_width(&sanitize_terminal_text(value), text_budget);
        spans.push(Span::styled(visible, Style::default().fg(theme.text)));
        if focused {
            spans.push(Span::styled("█", Style::default().fg(theme.accent)));
        }
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn preset_label(kind: SchedulePresetKind) -> String {
    let key = match kind {
        SchedulePresetKind::In30Minutes => "scheduled.preset_30m",
        SchedulePresetKind::In1Hour => "scheduled.preset_1h",
        SchedulePresetKind::TodayEvening => "scheduled.preset_evening",
        SchedulePresetKind::TomorrowMorning => "scheduled.preset_tomorrow",
        SchedulePresetKind::NextMonday => "scheduled.preset_next_monday",
    };
    t!(key).into_owned()
}
