//! Centered Charm-styled `/theme` modal picker with live color swatches.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph},
};
use rust_i18n::t;

use super::overlays::centered_rect;
use crate::{
    state::{AppState, ThemePickerState},
    theme::{Theme, ThemePreset},
    ui::build_help_bar_line,
};

/// Renders the `/theme` live-preview picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: ThemePickerState,
) {
    let modal_height = u16::try_from(ThemePreset::ALL.len().saturating_add(6)).unwrap_or(10);
    let modal = centered_rect(area, 50, modal_height);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    state.layout.set(regions);
    frame.render_widget(Clear, modal);

    let title = format!(" {} ", t!("theme_picker.title"));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(state.theme.border_style(true))
        .padding(Padding::new(2, 2, 1, 0))
        .title(Span::styled(title, state.theme.title_style(true)));
    let inner = block.inner(modal);
    frame.render_widget(block, modal);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(3),    // preset list
            Constraint::Length(1), // breathing space
            Constraint::Length(1), // footer hint
        ])
        .split(inner);

    let mut regions = state.layout.get();
    regions.theme_list = chunks[0];
    state.layout.set(regions);

    let lines: Vec<Line<'static>> = ThemePreset::ALL
        .iter()
        .enumerate()
        .map(|(idx, &preset)| {
            theme_row_line(
                preset,
                idx == picker.selected,
                preset == picker.original,
                &state.theme,
            )
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), chunks[0]);

    let preview = t!("theme_picker.preview");
    let apply = t!("theme_picker.apply");
    let cancel = t!("switcher.cancel");
    let footer = build_help_bar_line(
        &[("Tab/↑↓", &preview), ("↵", &apply), ("Esc", &cancel)],
        &state.theme,
    );
    frame.render_widget(Paragraph::new(footer), chunks[2]);
}

fn theme_row_line(
    preset: ThemePreset,
    selected: bool,
    is_original: bool,
    active_theme: &Theme,
) -> Line<'static> {
    let swatch = Theme::from_preset(preset);
    let marker = if selected { "▸ " } else { "  " };
    let name_style = if selected {
        Style::default()
            .bg(active_theme.selection_bg)
            .fg(active_theme.selection_fg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(active_theme.text)
    };

    let mut spans = vec![
        Span::styled(format!("{marker}{:<10}", preset.as_str()), name_style),
        Span::raw("  "),
        Span::styled("● ", Style::default().fg(swatch.accent)),
        Span::styled("● ", Style::default().fg(swatch.accent_secondary)),
        Span::styled("● ", Style::default().fg(swatch.badge_unread)),
        Span::styled("●", Style::default().fg(swatch.badge_mention)),
    ];
    if is_original {
        spans.push(Span::styled(
            format!("  ({})", t!("theme_picker.current")),
            Style::default().fg(active_theme.text_muted),
        ));
    }
    Line::from(spans)
}
