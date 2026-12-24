//! Centered `Move to…` sidebar category picker modal (`M`).

use kerm_chat_core::sidebar::MoveTarget;
use kerm_tui::{Theme, list_window, render_modal_frame};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use super::sidebar::truncate_to_width;
use crate::{
    action::category_manage::move_target_label,
    format::sanitize_terminal_text,
    state::{AppState, MoveChannelModalState},
    ui::render_modal_footer,
};

const MODAL_WIDTH: u16 = 52;

/// Renders the `Move to…` category picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &MoveChannelModalState,
) {
    let rows = modal.targets.len().clamp(1, 10);
    let modal_height = u16::try_from(rows.saturating_add(6)).unwrap_or(10);
    let title = modal_title(&modal.channel_label, area.width);
    let frame_areas = render_modal_frame(
        frame,
        area,
        (MODAL_WIDTH, modal_height),
        &title,
        &state.theme,
    );
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),    // target category list
            Constraint::Length(1), // breathing space
            Constraint::Length(1), // footer hint
        ])
        .split(frame_areas.inner);

    let (start, end) = list_window(
        modal.selected,
        modal.targets.len(),
        usize::from(chunks[0].height),
    );
    state.layout.set(crate::state::LayoutRegions {
        overlay_modal: frame_areas.outer,
        overlay_list: chunks[0],
        overlay_list_offset: start,
        ..state.layout.get()
    });

    let lines = build_target_lines(
        modal,
        start..end,
        usize::from(chunks[0].width),
        &state.theme,
    );
    frame.render_widget(Paragraph::new(lines), chunks[0]);
    render_modal_footer(
        frame,
        chunks[2],
        &[
            ("↵", &t!("move_channel.confirm")),
            ("Esc", &t!("switcher.cancel")),
        ],
        state,
    );
}

fn build_target_lines(
    modal: &MoveChannelModalState,
    window: std::ops::Range<usize>,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    modal.targets[window.clone()]
        .iter()
        .enumerate()
        .map(|(rel_idx, target)| {
            target_row_line(
                target,
                window.start + rel_idx == modal.selected,
                width,
                theme,
            )
        })
        .collect()
}

fn modal_title(channel_label: &str, area_width: u16) -> String {
    let channel_name = sanitize_terminal_text(channel_label);
    let raw_title = t!("move_channel.title", channel = channel_name.as_str()).into_owned();
    let title_budget = usize::from(MODAL_WIDTH.min(area_width)).saturating_sub(6);
    truncate_to_width(&raw_title, title_budget)
}

fn target_row_line(
    target: &MoveTarget,
    selected: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let glyph = match target.kind.as_str() {
        "favorites" => "★ ",
        "channels" => "# ",
        "direct_messages" => "@ ",
        _ => "▪ ",
    };
    let current_suffix = if target.is_current {
        format!("  ● ({})", t!("theme_picker.current"))
    } else {
        String::new()
    };
    let reserved =
        Span::raw(marker).width() + Span::raw(glyph).width() + Span::raw(&current_suffix).width();
    let label = truncate_to_width(&move_target_label(target), width.saturating_sub(reserved));

    let text_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let glyph_style = if selected {
        text_style
    } else if target.kind == "favorites" {
        Style::default().fg(theme.accent_secondary)
    } else {
        Style::default().fg(theme.text_muted)
    };

    let mut spans = vec![
        Span::styled(marker, text_style),
        Span::styled(glyph, glyph_style),
        Span::styled(label, text_style),
    ];
    if !current_suffix.is_empty() {
        spans.push(Span::styled(
            current_suffix,
            Style::default().fg(theme.text_muted),
        ));
    }
    Line::from(spans)
}
