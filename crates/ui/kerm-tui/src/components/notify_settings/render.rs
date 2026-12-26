//! Ratatui rendering for the shared `/notify` interactive settings modal.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{
    NotifySettingsLabels, NotifySettingsLayout, NotifySettingsState, NotifySettingsValues,
    format_notify_backend,
};
use crate::{
    CommonKeymap, CommonModalAction, NotifyCapabilities, Theme,
    components::help_bar::render_modal_footer_bar, modal_cancel_key, render_horizontal_divider,
    render_modal_frame, truncate_to_width,
};

/// Translates key-based [`NotifySettingsLabels`] via `translate` and renders the 56×17 modal.
///
/// Any `%{backend}` placeholder in the translated `backend_line` is replaced with
/// [`format_notify_backend`] using `native_key` and `ssh_key`.
pub fn render_notify_settings_modal_with(
    frame: &mut Frame<'_>,
    area: Rect,
    view: (
        NotifySettingsState,
        NotifySettingsValues,
        NotifyCapabilities,
    ),
    keys: (
        &NotifySettingsLabels<'_>,
        (&str, &str),
        impl Fn(&str) -> String,
    ),
    ctx: (&Theme, &CommonKeymap),
) -> NotifySettingsLayout {
    let (state, values, caps) = view;
    let (key_labels, (native_key, ssh_key), tr) = keys;
    let backend = format_notify_backend(caps, &tr(native_key), &tr(ssh_key));
    #[expect(
        clippy::literal_string_with_formatting_args,
        reason = "rust-i18n template placeholder substituted with formatted backend label"
    )]
    let backend_line = tr(key_labels.backend_line).replace("%{backend}", &backend);
    let title = tr(key_labels.title);
    let section_mode = tr(key_labels.section_mode);
    let section_options = tr(key_labels.section_options);
    let modes = key_labels.modes.map(&tr);
    let options = key_labels.options.map(&tr);
    let hint_toggle = tr(key_labels.hint_toggle);
    let hint_test = tr(key_labels.hint_test);
    let hint_close = tr(key_labels.hint_close);
    let resolved = NotifySettingsLabels {
        title: &title,
        section_mode: &section_mode,
        modes: [&modes[0], &modes[1], &modes[2]],
        section_options: &section_options,
        options: [&options[0], &options[1], &options[2], &options[3]],
        backend_line: &backend_line,
        hint_toggle: &hint_toggle,
        hint_test: &hint_test,
        hint_close: &hint_close,
    };
    render_notify_settings_modal(frame, area, (state, values), &resolved, ctx)
}

/// Renders the canonical 56×17 `/notify` interactive settings modal centered over `area`.
pub fn render_notify_settings_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    view: (NotifySettingsState, NotifySettingsValues),
    labels: &NotifySettingsLabels<'_>,
    ctx: (&Theme, &CommonKeymap),
) -> NotifySettingsLayout {
    let (state, values) = view;
    let (theme, common) = ctx;
    let modal = render_modal_frame(frame, area, (56, 17), labels.title, theme);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(10), // mode section + divider + options section
            Constraint::Length(1),  // breathing space
            Constraint::Length(1),  // backend diagnostic line
            Constraint::Length(1),  // footer hints
        ])
        .split(modal.inner);

    render_settings_body(frame, chunks[0], (state.selected, values), labels, theme);
    render_backend_line(frame, chunks[2], labels.backend_line, theme);

    let (owned_bindings, cancel_key) = notify_footer_bindings(common, labels);
    let cancel_btn = render_modal_footer_bar(
        frame,
        chunks[3],
        &owned_bindings,
        cancel_key.as_deref(),
        theme,
    );

    NotifySettingsLayout {
        modal: modal.outer,
        list: chunks[0],
        footer: chunks[3],
        cancel_btn,
    }
}

fn notify_footer_bindings<'a>(
    common: &CommonKeymap,
    labels: &NotifySettingsLabels<'a>,
) -> (Vec<(String, &'a str)>, Option<String>) {
    let mut bindings = Vec::with_capacity(3);
    if let Some(toggle) = common.modal.primary_key(CommonModalAction::Toggle) {
        bindings.push((toggle, labels.hint_toggle));
    }
    if let Some(test) = common
        .modal
        .primary_key(CommonModalAction::TestNotification)
    {
        bindings.push((test, labels.hint_test));
    }
    let cancel_key = modal_cancel_key(common);
    if let Some(cancel) = &cancel_key {
        bindings.push((cancel.clone(), labels.hint_close));
    }
    (bindings, cancel_key)
}

fn render_settings_body(
    frame: &mut Frame<'_>,
    area: Rect,
    model: (usize, NotifySettingsValues),
    labels: &NotifySettingsLabels<'_>,
    theme: &Theme,
) {
    let (selected, values) = model;
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4), // MODE heading + 3 radios
            Constraint::Length(1), // divider
            Constraint::Length(5), // OPTIONS heading + 4 checkboxes
        ])
        .split(area);

    render_mode_section(
        frame,
        rows[0],
        (selected, values.selected_mode),
        labels,
        theme,
    );
    render_horizontal_divider(frame, rows[1], theme, false);
    render_options_section(frame, rows[2], (selected, values.options), labels, theme);
}

fn render_mode_section(
    frame: &mut Frame<'_>,
    area: Rect,
    selection: (usize, usize),
    labels: &NotifySettingsLabels<'_>,
    theme: &Theme,
) {
    let (selected, selected_mode) = selection;
    let mut lines = Vec::with_capacity(4);
    lines.push(section_heading(labels.section_mode, theme));
    for (idx, label) in labels.modes.iter().enumerate() {
        lines.push(radio_row(
            label,
            selected_mode == idx,
            selected == idx,
            theme,
        ));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_options_section(
    frame: &mut Frame<'_>,
    area: Rect,
    selection: (usize, [bool; 4]),
    labels: &NotifySettingsLabels<'_>,
    theme: &Theme,
) {
    let (selected, options) = selection;
    let mut lines = Vec::with_capacity(5);
    lines.push(section_heading(labels.section_options, theme));
    for (offset, (label, &checked)) in labels.options.iter().zip(&options).enumerate() {
        lines.push(checkbox_row(label, checked, selected == offset + 3, theme));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_backend_line(frame: &mut Frame<'_>, area: Rect, backend_line: &str, theme: &Theme) {
    let truncated = truncate_to_width(backend_line, usize::from(area.width).saturating_sub(2));
    let line = Line::from(Span::styled(
        format!("  {truncated}"),
        Style::default().fg(theme.text_muted),
    ));
    frame.render_widget(Paragraph::new(line), area);
}

fn section_heading(label: &str, theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(
        format!("  {label}"),
        Style::default()
            .fg(theme.text_muted)
            .add_modifier(Modifier::BOLD),
    ))
}

fn radio_row(label: &str, active: bool, selected: bool, theme: &Theme) -> Line<'static> {
    let glyph = if active { "(●)" } else { "( )" };
    toggle_row(glyph, active, label, selected, theme)
}

fn checkbox_row(label: &str, checked: bool, selected: bool, theme: &Theme) -> Line<'static> {
    let glyph = if checked { "[✓]" } else { "[ ]" };
    toggle_row(glyph, checked, label, selected, theme)
}

fn toggle_row(
    glyph: &str,
    enabled: bool,
    label: &str,
    selected: bool,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let text_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let glyph_style = if selected {
        text_style
    } else if enabled {
        Style::default().fg(theme.accent)
    } else {
        Style::default().fg(theme.text_muted)
    };
    Line::from(vec![
        Span::styled(marker.to_owned(), text_style),
        Span::styled(format!("{glyph} "), glyph_style),
        Span::styled(label.to_owned(), text_style),
    ])
}
