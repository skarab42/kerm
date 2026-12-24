//! Contextual keycap footer rendering for the Search, Files & Saved modal.

use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use crate::{
    state::{AppState, SearchModalState, SearchTab},
    ui::render_modal_footer,
};

pub(super) fn render_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SearchModalState,
) {
    match modal.tab {
        SearchTab::Search => render_search_footer(frame, area, state, modal),
        SearchTab::Files => render_files_footer(frame, area, state, modal),
        SearchTab::Saved => render_saved_footer(frame, area, state),
    }
}

fn render_search_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SearchModalState,
) {
    let trimmed = modal.query().trim();
    let will_search =
        modal.results.is_empty() || (!trimmed.is_empty() && trimmed != modal.submitted_query);
    let enter = t!(if will_search {
        "search.action_search"
    } else {
        "search.action_jump"
    });
    let (select, switch, close) = (
        t!("search.action_select"),
        t!("search.action_switch"),
        t!("help_modal.close"),
    );
    render_modal_footer(
        frame,
        area,
        &[
            ("↵", &enter),
            ("↑/↓", &select),
            ("Tab", &switch),
            ("Esc", &close),
        ],
        state,
    );
}

fn render_files_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SearchModalState,
) {
    let trimmed = modal.query().trim();
    let will_search = modal.file_search.files.is_empty()
        || (!trimmed.is_empty() && trimmed != modal.file_search.submitted_query);
    let enter = t!(if will_search {
        "search.action_search"
    } else {
        "search.action_preview"
    });
    let (open, post, filter) = (
        t!("search.action_open"),
        t!("search.action_post"),
        t!("search.action_filter"),
    );
    let (select, switch, close) = (
        t!("search.action_select"),
        t!("search.action_switch"),
        t!("help_modal.close"),
    );
    render_modal_footer(
        frame,
        area,
        &[
            ("↵", &enter),
            ("Ctrl+O", &open),
            ("Ctrl+G", &post),
            ("Alt+←/→", &filter),
            ("↑/↓", &select),
            ("Tab", &switch),
            ("Esc", &close),
        ],
        state,
    );
}

fn render_saved_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let (jump, select, switch, unsave, close) = (
        t!("search.action_jump"),
        t!("search.action_select"),
        t!("search.action_switch"),
        t!("search.action_unsave"),
        t!("help_modal.close"),
    );
    render_modal_footer(
        frame,
        area,
        &[
            ("↵", &jump),
            ("↑/↓", &select),
            ("Tab", &switch),
            ("Ctrl+D", &unsave),
            ("Esc", &close),
        ],
        state,
    );
}
