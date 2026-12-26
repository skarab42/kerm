//! Centered rounded post reminder picker modal (`m` on a selected message).

use kerm_chat_api::ReminderPreset;
use kerm_tui::{Theme, render_horizontal_divider, render_modal_frame};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph, Wrap},
};
use rust_i18n::t;

use super::{render_modal_footer, sidebar::truncate_to_width, spinner_glyph};
use crate::{
    action::reminder_preset_label,
    format::sanitize_terminal_text,
    state::{AppState, RemindPickerFocus, RemindPickerState},
};

/// Renders the centered post reminder picker modal overlay.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &RemindPickerState,
) {
    let title = t!("reminders.picker_title").into_owned();
    let presets_h = u16::try_from(ReminderPreset::ALL.len()).unwrap_or(5);
    let chrome_and_body: u16 = if modal.custom_enabled { 12 } else { 10 };
    let modal_h = presets_h
        .saturating_add(chrome_and_body)
        .min(area.height.saturating_sub(2));
    let modal_w = 70.min(area.width.saturating_sub(2));
    let frame_areas = render_modal_frame(frame, area, (modal_w, modal_h), &title, &state.theme);

    let feedback_h = if modal.custom_enabled { 2 } else { 0 };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),          // 0: 1-line post preview
            Constraint::Length(1),          // 1: divider
            Constraint::Length(presets_h),  // 2: 5 presets
            Constraint::Length(1),          // 3: divider
            Constraint::Length(1),          // 4: custom label (+ badge when disabled)
            Constraint::Length(1),          // 5: custom input OR paid-plan note
            Constraint::Length(feedback_h), // 6: error / submitting / hint (when enabled)
            Constraint::Length(1),          // 7: footer keycaps
        ])
        .split(frame_areas.inner);

    let mut regions = state.layout.get();
    regions.overlay_modal = frame_areas.outer;
    regions.overlay_list = chunks[2];
    regions.overlay_list_offset = 0;
    state.layout.set(regions);

    render_preview(frame, chunks[0], &modal.preview, &state.theme);
    render_horizontal_divider(frame, chunks[1], &state.theme, false);
    render_presets(frame, chunks[2], modal, &state.theme);
    render_horizontal_divider(frame, chunks[3], &state.theme, false);
    render_custom_section(frame, (chunks[4], chunks[5], chunks[6]), state, modal);
    render_footer(frame, chunks[7], state, modal);
}

fn render_preview(frame: &mut Frame<'_>, area: Rect, preview: &str, theme: &Theme) {
    let clean = sanitize_terminal_text(preview);
    let truncated = truncate_to_width(&clean, usize::from(area.width));
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            truncated,
            Style::default().fg(theme.text_muted),
        ))),
        area,
    );
}

fn render_presets(frame: &mut Frame<'_>, area: Rect, modal: &RemindPickerState, theme: &Theme) {
    let focused = modal.focus == RemindPickerFocus::Presets;
    let width = usize::from(area.width);
    let items: Vec<ListItem<'static>> = ReminderPreset::ALL
        .iter()
        .enumerate()
        .map(|(idx, &preset)| {
            let selected = idx == modal.selected_preset;
            let bar = if selected && focused {
                Span::styled("▎ ", Style::default().fg(theme.accent))
            } else {
                Span::raw("  ")
            };
            let label = truncate_to_width(&reminder_preset_label(preset), width.saturating_sub(2));
            let label_style = if selected && focused {
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            };
            ListItem::new(Line::from(vec![bar, Span::styled(label, label_style)]))
        })
        .collect();
    let mut list_state = ListState::default();
    if focused && !items.is_empty() {
        list_state.select(Some(modal.selected_preset));
    }
    frame.render_stateful_widget(List::new(items), area, &mut list_state);
}

fn render_custom_section(
    frame: &mut Frame<'_>,
    (label_area, input_area, hint_area): (Rect, Rect, Rect),
    state: &AppState,
    modal: &RemindPickerState,
) {
    if !modal.custom_enabled {
        render_custom_disabled_section(frame, label_area, input_area, state, modal.submitting);
        return;
    }

    let theme = &state.theme;
    let custom_focused = modal.focus == RemindPickerFocus::Custom;
    let label_style = if custom_focused {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            t!("reminders.custom_label").into_owned(),
            label_style,
        ))),
        label_area,
    );
    render_custom_input(frame, input_area, modal, custom_focused, theme);
    render_custom_feedback(frame, hint_area, state, modal);
}

fn render_custom_disabled_section(
    frame: &mut Frame<'_>,
    label_area: Rect,
    note_area: Rect,
    state: &AppState,
    submitting: bool,
) {
    let theme = &state.theme;
    let muted_dim = Style::default()
        .fg(theme.text_muted)
        .add_modifier(Modifier::DIM);
    let label_line = Line::from(vec![
        Span::styled(t!("reminders.custom_label").into_owned(), muted_dim),
        Span::raw(" "),
        Span::styled(t!("reminders.paid_plan_badge").into_owned(), muted_dim),
    ]);
    frame.render_widget(Paragraph::new(label_line), label_area);
    let note_line = if submitting {
        let spinner = spinner_glyph(kerm_tui::SpinnerFrame::Animated(state.spinner_frame));
        Line::from(Span::styled(
            format!("{spinner} {}", t!("reminders.submitting")),
            Style::default().fg(theme.accent_secondary),
        ))
    } else {
        let note = truncate_to_width(
            &t!("reminders.paid_plan_note"),
            usize::from(note_area.width),
        );
        Line::from(Span::styled(note, muted_dim))
    };
    frame.render_widget(Paragraph::new(note_line), note_area);
}

fn render_custom_feedback(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &RemindPickerState,
) {
    let theme = &state.theme;
    let feedback_line = if modal.submitting {
        let spinner = spinner_glyph(kerm_tui::SpinnerFrame::Animated(state.spinner_frame));
        Line::from(Span::styled(
            format!("{spinner} {}", t!("reminders.submitting")),
            Style::default().fg(theme.accent_secondary),
        ))
    } else if let Some(err) = &modal.error {
        Line::from(Span::styled(
            sanitize_terminal_text(err),
            Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD),
        ))
    } else {
        Line::from(Span::styled(
            t!("reminders.custom_hint").into_owned(),
            Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::DIM),
        ))
    };
    frame.render_widget(
        Paragraph::new(feedback_line).wrap(Wrap { trim: true }),
        area,
    );
}

fn render_custom_input(
    frame: &mut Frame<'_>,
    area: Rect,
    modal: &RemindPickerState,
    focused: bool,
    theme: &Theme,
) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(area);
    let prompt_fg = if focused {
        theme.accent
    } else {
        theme.text_muted
    };
    let prompt = Paragraph::new(Line::from(Span::styled(
        "❯ ",
        Style::default().fg(prompt_fg).add_modifier(Modifier::BOLD),
    )));
    frame.render_widget(prompt, chunks[0]);
    frame.render_widget(&modal.custom_input, chunks[1]);
}

fn render_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState, modal: &RemindPickerState) {
    let select_label = t!("reminders.footer_select").into_owned();
    let custom_label = t!("reminders.footer_custom").into_owned();
    let set_label = t!("reminders.footer_set").into_owned();
    let cancel_label = t!("switcher.cancel").into_owned();
    if modal.custom_enabled {
        let footer = [
            ("↑↓", select_label.as_str()),
            ("Tab", custom_label.as_str()),
            ("↵", set_label.as_str()),
            ("Esc", cancel_label.as_str()),
        ];
        render_modal_footer(frame, area, &footer, state);
    } else {
        let footer = [
            ("↑↓", select_label.as_str()),
            ("↵", set_label.as_str()),
            ("Esc", cancel_label.as_str()),
        ];
        render_modal_footer(frame, area, &footer, state);
    }
}
