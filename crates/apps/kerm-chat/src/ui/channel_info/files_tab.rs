//! `Files` tab layout for the Channel Info & Members modal (`Ctrl+Alt+I`).

use kerm_chat_core::search::FileTypeFilter;
use kerm_tui::render_horizontal_divider;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use rust_i18n::t;

use crate::{
    format::sanitize_terminal_text,
    state::{AppState, ChannelInfoModalState},
    ui::{
        overlays::render_two_line_modal_rows,
        search_modal::{
            chips::{filter_label, render_file_filter_chips_rects},
            rows::append_file_item,
        },
        spinner_glyph,
    },
};

/// Renders the `Files` tab: `FileTypeFilter` chips, divider, and paginated 2-line file rows.
pub(super) fn render_files_tab(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(1),
        ])
        .split(area);

    let chip_rects =
        render_file_filter_chips_rects(frame, chunks[0], &state.theme, modal.files.filter);
    let mut regions = state.layout.get();
    regions.channel_info_file_chips = chip_rects;
    state.layout.set(regions);

    render_horizontal_divider(frame, chunks[1], &state.theme, false);
    render_files_body(frame, chunks[2], state, modal);
}

fn render_files_body(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    if modal.files.loading || (!modal.files.loaded && modal.files.error.is_none()) {
        let text = format!(
            "  {} {}",
            spinner_glyph(kerm_tui::SpinnerFrame::Animated(state.spinner_frame)),
            t!("channel_info.files_loading")
        );
        render_notice(frame, area, text, state.theme.text_muted);
        return;
    }
    if modal.files.results.is_empty() {
        render_files_empty_or_error(frame, area, state, modal);
        return;
    }
    let footer = files_status_footer(state, modal);
    let has_footer = footer.is_some() && area.height >= 3;
    let list_h = if has_footer {
        area.height.saturating_sub(1)
    } else {
        area.height
    };
    let list_area = Rect {
        height: list_h,
        ..area
    };
    render_two_line_modal_rows(
        frame,
        list_area,
        state,
        (&modal.files.results, modal.files.selected),
        |lines, file, is_selected, width| {
            append_file_item(lines, file, (is_selected, width), state, &[]);
        },
    );
    if has_footer && let Some(text) = footer {
        let footer_area = Rect::new(area.x, area.y.saturating_add(list_h), area.width, 1);
        render_notice(frame, footer_area, text, state.theme.text_muted);
    }
}

fn render_files_empty_or_error(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &ChannelInfoModalState,
) {
    if let Some(err) = modal.files.error.as_deref() {
        render_notice(
            frame,
            area,
            format!("  {}", sanitize_terminal_text(err)),
            state.theme.error,
        );
        return;
    }
    let empty = if modal.files.filter == FileTypeFilter::All {
        t!("channel_info.files_empty").into_owned()
    } else {
        let label = filter_label(modal.files.filter);
        t!("channel_info.files_filter_empty", filter = label.as_str()).into_owned()
    };
    render_notice(frame, area, format!("  {empty}"), state.theme.text_muted);
}

fn render_notice(frame: &mut Frame<'_>, area: Rect, text: String, color: ratatui::style::Color) {
    let line = Line::from(Span::styled(text, Style::default().fg(color)));
    frame.render_widget(Paragraph::new(line).wrap(Wrap { trim: false }), area);
}

fn files_status_footer(state: &AppState, modal: &ChannelInfoModalState) -> Option<String> {
    if modal.files.loading_more {
        let spinner = spinner_glyph(kerm_tui::SpinnerFrame::Animated(state.spinner_frame));
        Some(format!("  · {spinner} {}", t!("search.loading_more")))
    } else if modal.files.has_limitation {
        Some(format!("  · {}", t!("messages.plan_limit")))
    } else {
        None
    }
}
