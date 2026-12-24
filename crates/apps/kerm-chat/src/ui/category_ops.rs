//! Centered rounded modals for sidebar category sort mode selection and mark-category-read.

use kerm_chat_api::models::channel::CategorySorting;
use kerm_tui::Theme;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    delete_confirm::{TextConfirmModalSpec, render_text_confirm_modal},
    move_channel::{SimplePickerModalSpec, render_simple_picker_modal, truncated_modal_title},
    sidebar::truncate_to_width,
};
use crate::{
    action::category_ops::sorting_label,
    format::sanitize_terminal_text,
    state::{AppState, CategoryMarkReadConfirmState, CategorySortModalState},
};

const SORT_MODAL_WIDTH: u16 = 48;

/// Renders the sidebar category sort mode picker modal (`s`) centered over `area`.
pub(super) fn render_sort_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &CategorySortModalState,
) {
    let rows = CategorySortModalState::OPTIONS.len();
    let title = sort_modal_title(&modal.title, area.width);
    let confirm = t!("category_ops.sort_confirm");
    render_simple_picker_modal(
        frame,
        area,
        state,
        &SimplePickerModalSpec {
            width: SORT_MODAL_WIDTH,
            height: u16::try_from(rows.saturating_add(6)).unwrap_or(9),
            title: &title,
            selected: modal.selected,
            len: rows,
            confirm_label: &confirm,
        },
        |window, width| build_sort_option_lines(modal, window, width, &state.theme),
    );
}

fn build_sort_option_lines(
    modal: &CategorySortModalState,
    window: std::ops::Range<usize>,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    CategorySortModalState::OPTIONS[window.clone()]
        .iter()
        .enumerate()
        .map(|(rel_idx, &mode)| {
            sort_option_line(
                mode,
                window.start + rel_idx == modal.selected,
                mode == modal.current,
                width,
                theme,
            )
        })
        .collect()
}

fn sort_modal_title(category_title: &str, area_width: u16) -> String {
    let safe = sanitize_terminal_text(category_title);
    let raw_title = t!("category_ops.sort_title", category = safe.as_str());
    truncated_modal_title(&raw_title, SORT_MODAL_WIDTH, area_width)
}

fn sort_option_line(
    mode: CategorySorting,
    selected: bool,
    is_current: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let marker = if selected { "▸ " } else { "  " };
    let current_suffix = if is_current {
        format!("  ● ({})", t!("theme_picker.current"))
    } else {
        String::new()
    };
    let reserved = Span::raw(marker).width() + Span::raw(&current_suffix).width();
    let label = truncate_to_width(&sorting_label(mode), width.saturating_sub(reserved));
    let text_style = if selected {
        theme.selection_style().add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let mut spans = vec![
        Span::styled(marker, text_style),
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

/// Renders the Mark Category as Read confirmation modal (`R` / `/category read`) over `area`.
pub(super) fn render_mark_read_confirm(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    confirm: &CategoryMarkReadConfirmState,
) {
    let title = t!("category_ops.mark_read_title").into_owned();
    let safe_title = sanitize_terminal_text(&confirm.title);
    let count = confirm.channel_ids.len();
    let body = if count == 1 {
        t!(
            "category_ops.mark_read_body_one",
            category = safe_title.as_str()
        )
        .into_owned()
    } else {
        t!(
            "category_ops.mark_read_body_many",
            count = count,
            category = safe_title.as_str()
        )
        .into_owned()
    };
    let confirm_label = t!("category_ops.mark_read_confirm").into_owned();
    render_text_confirm_modal(
        frame,
        area,
        state,
        &TextConfirmModalSpec {
            size: (56, 9),
            title: &title,
            body: &body,
            confirm_label: &confirm_label,
            border_color: state.theme.accent,
            confirm_color: state.theme.accent,
        },
    );
}
