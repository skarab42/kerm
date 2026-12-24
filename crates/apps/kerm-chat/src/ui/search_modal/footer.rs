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
    has_completion: bool,
) {
    match modal.tab {
        SearchTab::Search => render_search_footer(frame, area, state, modal, has_completion),
        SearchTab::Files => render_files_footer(frame, area, state, modal, has_completion),
        SearchTab::Saved => render_saved_footer(frame, area, state),
    }
}

fn tab_action_label(has_completion: bool) -> std::borrow::Cow<'static, str> {
    t!(if has_completion {
        "search.action_complete"
    } else {
        "search.action_switch"
    })
}

fn render_search_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    modal: &SearchModalState,
    has_completion: bool,
) {
    let trimmed = modal.query().trim();
    let will_search =
        modal.results.is_empty() || (!trimmed.is_empty() && trimmed != modal.submitted_query);
    let enter = t!(if will_search {
        "search.action_search"
    } else {
        "search.action_jump"
    });
    let tab_action = tab_action_label(has_completion);
    let (select, close) = (t!("search.action_select"), t!("help_modal.close"));
    render_modal_footer(
        frame,
        area,
        &[
            ("↵", &enter),
            ("↑/↓", &select),
            ("Tab", &tab_action),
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
    has_completion: bool,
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
    let tab_action = tab_action_label(has_completion);
    let (select, close) = (t!("search.action_select"), t!("help_modal.close"));
    let mut items = vec![
        ("↵", enter.as_ref()),
        ("Ctrl+O", open.as_ref()),
        ("Ctrl+G", post.as_ref()),
        ("Alt+←/→", filter.as_ref()),
        ("↑/↓", select.as_ref()),
        ("Esc", close.as_ref()),
    ];
    let tab_pos = if has_completion { 1 } else { items.len() - 1 };
    items.insert(tab_pos, ("Tab", tab_action.as_ref()));
    render_modal_footer(frame, area, &items, state);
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
