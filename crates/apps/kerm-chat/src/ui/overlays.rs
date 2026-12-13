//! Centered modal overlays and shared filterable modal shell.

use kerm_tui::{HelpModalLabels, HelpSection, Theme, ThemePreset, render_modal_frame};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::{
    command::COMMAND_SPECS,
    format::sanitize_terminal_text,
    state::{AppState, Overlay},
    ui::render_modal_footer,
};

/// Sub-areas returned by [`render_filterable_modal_shell`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FilterableModalAreas {
    pub outer: Rect,
    pub results: Rect,
    pub footer: Rect,
}

/// Display parameters for [`render_filterable_modal_shell`].
pub(super) struct FilterableModalSpec<'a> {
    pub size: (u16, u16),
    pub title: &'a str,
    pub query: &'a str,
    pub placeholder: &'a str,
}

/// Renders a centered rounded filterable modal frame with prompt input and horizontal divider.
pub(super) fn render_filterable_modal_shell(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &FilterableModalSpec<'_>,
    theme: &Theme,
) -> FilterableModalAreas {
    let modal = render_modal_frame(frame, area, spec.size, spec.title, theme);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // filter input
            Constraint::Length(1), // divider
            Constraint::Min(3),    // results list
            Constraint::Length(1), // footer hint
        ])
        .split(modal.inner);

    render_filter_input(frame, chunks[0], spec.query, spec.placeholder, theme);
    kerm_tui::render_horizontal_divider(frame, chunks[1], theme, false);

    FilterableModalAreas {
        outer: modal.outer,
        results: chunks[2],
        footer: chunks[3],
    }
}

fn render_filter_input(
    frame: &mut Frame<'_>,
    area: Rect,
    query: &str,
    placeholder: &str,
    theme: &Theme,
) {
    let prompt = Span::styled(
        "❯ ",
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    );
    let line = if query.is_empty() {
        Line::from(vec![
            prompt,
            Span::styled(
                placeholder.to_owned(),
                Style::default().fg(theme.text_muted),
            ),
        ])
    } else {
        Line::from(vec![
            prompt,
            Span::styled(
                sanitize_terminal_text(query),
                Style::default().fg(theme.text),
            ),
            Span::styled("█", Style::default().fg(theme.accent)),
        ])
    };
    frame.render_widget(Paragraph::new(line), area);
}

/// Renders the active modal overlay (if any) centered over `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    match &state.overlay {
        Overlay::None => {}
        Overlay::Help => render_help_modal(frame, area, state),
        Overlay::QuickSwitcher(sw) => super::switcher::render(frame, area, state, sw),
        Overlay::ThemePicker(picker) => super::theme_picker::render(frame, area, state, *picker),
        Overlay::StatusPicker(picker) => super::status_picker::render(frame, area, state, *picker),
        Overlay::WorkspacePicker(picker) => {
            super::workspace_picker::render(frame, area, state, *picker);
        }
        Overlay::DeleteConfirm(confirm) => {
            super::delete_confirm::render(frame, area, state, confirm);
        }
        Overlay::ReactionPicker(picker) => {
            super::reaction_picker::render(frame, area, state, picker);
        }
        Overlay::MediaPreview(preview) => {
            super::media_preview::render(frame, area, state, preview);
        }
        Overlay::Search(search) => {
            super::search_modal::render(frame, area, state, search);
        }
        Overlay::NotifySettings(modal) => {
            super::notify_settings::render(frame, area, state, *modal);
        }
        Overlay::DmPicker(picker) => {
            super::dm_picker::render(frame, area, state, picker);
        }
    }
}

fn render_help_modal(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let keys_heading = t!("help_modal.keys_section");
    let cmds_heading = t!("help_modal.commands_section");
    let sections = [
        HelpSection {
            heading: &keys_heading,
            rows: help_keybinding_rows(),
        },
        HelpSection {
            heading: &cmds_heading,
            rows: help_command_rows(),
        },
    ];
    let title = t!("help_modal.title");
    let scroll = t!("help.scroll");
    let close = t!("help_modal.close");
    let labels = HelpModalLabels {
        title: &title,
        scroll: &scroll,
        close: &close,
    };
    let layout = kerm_tui::render_help_modal(
        frame,
        area,
        (&sections, state.help_scroll),
        &labels,
        &state.theme,
    );
    let mut regions = state.layout.get();
    regions.overlay_modal = layout.modal;
    regions.overlay_max_scroll = layout.max_scroll;
    regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}

fn help_keybinding_rows() -> Vec<(String, String)> {
    [
        ("Ctrl+K · Ctrl+F · Alt+↑/↓", t!("help_modal.key_switcher")),
        ("Tab · m · Shift+↵ · Esc", t!("help_modal.key_focus")),
        ("↵/t · e/d/r/y/b/g", t!("help_modal.key_messages")),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.into_owned()))
    .collect()
}

fn help_command_rows() -> Vec<(String, String)> {
    let available = ThemePreset::available_names();
    COMMAND_SPECS
        .iter()
        .filter(|spec| !matches!(spec.name, "unmute" | "saved" | "notify"))
        .map(|spec| {
            let (usage, desc) = match spec.name {
                "mute" => ("/mute | /unmute", t!(spec.description_key)),
                "search" => ("/search | /saved", t!(spec.description_key)),
                "mouse" => ("/mouse | /notify", t!("help_modal.cmd_mouse_notify")),
                "theme" => (
                    spec.usage,
                    t!(spec.description_key, available = available.as_str()),
                ),
                _ => (spec.usage, t!(spec.description_key)),
            };
            (usage.to_owned(), desc.into_owned())
        })
        .collect()
}

/// Renders a centered rounded filterable picker frame, records its modal rect, renders its
/// footer, and returns the inner results list [`Rect`].
pub(super) fn render_filterable_picker_chrome(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    spec: &FilterableModalSpec<'_>,
    footer: &[(&str, &str)],
) -> Rect {
    let modal = render_filterable_modal_shell(frame, area, spec, &state.theme);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal.outer;
    state.layout.set(regions);
    render_modal_footer(frame, modal.footer, footer, state);
    modal.results
}
