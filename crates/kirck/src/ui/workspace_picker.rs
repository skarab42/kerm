//! Centered Charm-styled `/ws` workspace modal picker.

use kchat_api::models::server::Server;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph},
};
use rust_i18n::t;

use super::{overlays::centered_rect, sidebar::truncate_to_width};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, WorkspacePickerState},
    theme::Theme,
    ui::build_help_bar_line,
};

/// Renders the `/ws` workspace picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: WorkspacePickerState,
) {
    let rows = state.servers.len().clamp(1, 10);
    let modal_height = u16::try_from(rows.saturating_add(6)).unwrap_or(10);
    let modal = centered_rect(area, 56, modal_height);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    state.layout.set(regions);
    frame.render_widget(Clear, modal);

    let title = format!(" {} ", t!("workspace_picker.title"));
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
            Constraint::Min(1),    // workspace list
            Constraint::Length(1), // breathing space
            Constraint::Length(1), // footer hint
        ])
        .split(inner);

    let mut regions = state.layout.get();
    regions.workspace_list = chunks[0];
    state.layout.set(regions);

    let lines = build_workspace_lines(state, picker, usize::from(chunks[0].width));
    frame.render_widget(Paragraph::new(lines), chunks[0]);

    let footer = build_help_bar_line(
        &[
            ("Tab/↑↓", &t!("help.nav")),
            ("↵", &t!("help.open")),
            ("Esc", &t!("switcher.cancel")),
        ],
        &state.theme,
    );
    frame.render_widget(Paragraph::new(footer), chunks[2]);
}

fn build_workspace_lines(
    state: &AppState,
    picker: WorkspacePickerState,
    width: usize,
) -> Vec<Line<'static>> {
    state
        .servers
        .iter()
        .enumerate()
        .map(|(idx, server)| {
            workspace_row_line(
                server,
                idx == picker.selected,
                idx == state.active_server_idx,
                width,
                &state.theme,
            )
        })
        .collect()
}

fn workspace_row_line(
    server: &Server,
    selected: bool,
    is_current: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let name_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let current_suffix = if is_current {
        format!("  ({})", t!("theme_picker.current"))
    } else {
        String::new()
    };
    let sub_suffix = format!("  {}", sanitize_terminal_text(server.name.as_str()));
    let reserved = 2 + Span::raw(&sub_suffix).width() + Span::raw(&current_suffix).width();
    let display = truncate_to_width(
        &sanitize_terminal_text(&server.display_name),
        width.saturating_sub(reserved),
    );

    let mut spans = vec![
        Span::styled(format!("{marker}{display}"), name_style),
        Span::styled(sub_suffix, Style::default().fg(theme.text_muted)),
    ];
    if !current_suffix.is_empty() {
        spans.push(Span::styled(
            current_suffix,
            Style::default().fg(theme.accent_secondary),
        ));
    }
    Line::from(spans)
}
