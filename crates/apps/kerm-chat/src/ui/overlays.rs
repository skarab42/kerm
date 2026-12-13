//! Centered modal overlays (`/help` and `Ctrl+K` Quick Switcher).

use kerm_tui::{HelpModalLabels, HelpSection, Theme, ThemePreset, list_window, render_modal_frame};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::sidebar::{UnreadBadge, resolve_unread_badge, truncate_to_width};
use crate::{
    command::COMMAND_SPECS,
    format::sanitize_terminal_text,
    state::{AppState, ChannelEntry, Overlay, QuickSwitcherState, channel_kind_glyph},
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
        Overlay::QuickSwitcher(sw) => render_quick_switcher(frame, area, state, sw),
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

fn render_quick_switcher(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    sw: &QuickSwitcherState,
) {
    let title = t!("switcher.title");
    let placeholder = t!("switcher.placeholder");
    let modal = render_filterable_modal_shell(
        frame,
        area,
        &FilterableModalSpec {
            size: (58, 16),
            title: &title,
            query: &sw.query,
            placeholder: &placeholder,
        },
        &state.theme,
    );
    let mut regions = state.layout.get();
    regions.overlay_modal = modal.outer;
    state.layout.set(regions);

    render_switcher_results(frame, modal.results, state, sw);

    let nav = t!("help.nav");
    let open = t!("help.open");
    let cancel = t!("switcher.cancel");
    render_modal_footer(
        frame,
        modal.footer,
        &[("↑/↓", &nav), ("↵", &open), ("Esc", &cancel)],
        state,
    );
}

fn render_switcher_results(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    sw: &QuickSwitcherState,
) {
    let entries = state.filtered_switcher_entries(&sw.query);
    if entries.is_empty() {
        let empty = Line::from(Span::styled(
            format!("  {}", t!("switcher.empty")),
            Style::default().fg(state.theme.text_muted),
        ));
        frame.render_widget(Paragraph::new(empty), area);
        return;
    }

    let selected = sw.selected.min(entries.len().saturating_sub(1));
    let (start, end) = list_window(selected, entries.len(), usize::from(area.height));
    let mut regions = state.layout.get();
    regions.overlay_list = area;
    regions.overlay_list_offset = start;
    state.layout.set(regions);

    let width = usize::from(area.width);
    let lines: Vec<Line<'static>> = entries[start..end]
        .iter()
        .enumerate()
        .map(|(offset, entry)| {
            let is_selected = start + offset == selected;
            switcher_row_line(entry, is_selected, width, &state.theme)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn switcher_row_line(
    entry: &ChannelEntry,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let glyph = channel_kind_glyph(entry.channel.kind);
    let badge_span = resolve_unread_badge(entry).map(|badge| build_switcher_badge(badge, theme));
    let base_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else if (!entry.muted && entry.unread.has_unread) || badge_span.is_some() {
        Style::default().fg(theme.text).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text_muted)
    };
    let marker = if selected { "▸ " } else { "  " };
    let reserved = Span::raw(marker).width()
        + Span::raw(glyph).width()
        + 1
        + badge_span.as_ref().map_or(0, |s| 1 + s.width());
    let label = truncate_to_width(
        &sanitize_terminal_text(&entry.label),
        width.saturating_sub(reserved),
    );

    let mut spans = vec![Span::styled(format!("{marker}{glyph} {label}"), base_style)];
    if let Some(span) = badge_span {
        spans.push(Span::raw(" "));
        spans.push(span);
    }
    Line::from(spans)
}

fn build_switcher_badge(badge: UnreadBadge, theme: &Theme) -> Span<'static> {
    let (label, bg) = match badge {
        UnreadBadge::Mention(count) => (format!(" @{count} "), theme.badge_mention),
        UnreadBadge::Unread(count) => (format!(" {count} "), theme.badge_unread),
    };
    Span::styled(label, theme.badge_style(bg))
}
