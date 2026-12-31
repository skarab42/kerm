//! Centered modal picker for posts with multiple files, links, permalinks, code blocks, or
//! collapsible media (`o`, `s`, `g`, `Y`, `Space`).

mod describe;

use kerm_tui::{list_window, render_modal_frame};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    text::Line,
    widgets::Paragraph,
};
use rust_i18n::t;

use self::describe::item_row_line;
use super::help_bar::{ModalNavMode, render_nav_confirm_cancel_footer};
use crate::state::{AppState, PostItemAction, PostItemsPickerState};

/// Renders the multi-item post picker modal centered over `area`.
pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    picker: &PostItemsPickerState,
) {
    let rows = picker.items.len().clamp(1, 10);
    let modal_width = area.width.saturating_sub(4).clamp(44, 88);
    let modal_height = u16::try_from(rows.saturating_add(6)).unwrap_or(10);
    let title = modal_title(picker.action, picker.items.len());
    let modal = render_modal_frame(
        frame,
        area,
        (modal_width, modal_height),
        &title,
        &state.theme,
    );

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),    // item list
            Constraint::Length(1), // breathing space
            Constraint::Length(1), // footer hint
        ])
        .split(modal.inner);

    let (start, end) = list_window(
        picker.selected,
        picker.items.len(),
        usize::from(chunks[0].height),
    );

    let mut regions = state.layout.get();
    regions.overlay_modal = modal.outer;
    regions.overlay_list = chunks[0];
    regions.overlay_list_offset = start;
    state.layout.set(regions);

    let lines = build_item_lines(state, picker, start..end, usize::from(chunks[0].width));
    frame.render_widget(Paragraph::new(lines), chunks[0]);

    let confirm_label = match picker.action {
        PostItemAction::Open => t!("help.open"),
        PostItemAction::Save => t!("help.save"),
        PostItemAction::JumpPermalink => t!("help.goto"),
        PostItemAction::CopyCode => t!("help.copy"),
        PostItemAction::ToggleCollapse => t!("help.toggle_preview"),
    };
    render_nav_confirm_cancel_footer(
        frame,
        chunks[2],
        state,
        ModalNavMode::Picker,
        (&t!("help.nav"), &confirm_label, &t!("switcher.cancel")),
    );
}

fn modal_title(action: PostItemAction, count: usize) -> String {
    match action {
        PostItemAction::Open => t!("post_items_picker.title_open", count = count).into_owned(),
        PostItemAction::Save => t!("post_items_picker.title_save", count = count).into_owned(),
        PostItemAction::JumpPermalink => {
            t!("post_items_picker.title_jump", count = count).into_owned()
        }
        PostItemAction::CopyCode => {
            t!("post_items_picker.title_copy_code", count = count).into_owned()
        }
        PostItemAction::ToggleCollapse => {
            t!("post_items_picker.title_toggle_media", count = count).into_owned()
        }
    }
}

fn build_item_lines(
    state: &AppState,
    picker: &PostItemsPickerState,
    window: std::ops::Range<usize>,
    width: usize,
) -> Vec<Line<'static>> {
    picker
        .items
        .iter()
        .enumerate()
        .skip(window.start)
        .take(window.len())
        .map(|(idx, item)| item_row_line(item, idx == picker.selected, width, state))
        .collect()
}
