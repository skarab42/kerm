//! Contextual keycap footer rendering for the Search, Files & Saved modal.

use kerm_tui::{
    modal_filterable_cancel_key, modal_filterable_confirm_key, modal_filterable_filter_lr_key,
    modal_filterable_nav_ud_key, modal_focus_next_key,
};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use crate::{
    keymap::ChatModalAction,
    state::{AppState, SearchModalState, SearchTab},
    ui::help_bar::{push_footer_key, render_owned_modal_footer},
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
        SearchTab::Mentions => render_post_list_footer(frame, area, state, false),
        SearchTab::Saved => render_post_list_footer(frame, area, state, true),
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
    let common = &state.keymap.common;
    let mut items = Vec::with_capacity(4);
    push_footer_key(&mut items, modal_filterable_confirm_key(common), enter);
    push_footer_key(
        &mut items,
        modal_filterable_nav_ud_key(common),
        t!("search.action_select"),
    );
    push_footer_key(
        &mut items,
        modal_focus_next_key(common),
        tab_action_label(has_completion),
    );
    push_footer_key(
        &mut items,
        modal_filterable_cancel_key(common),
        t!("help_modal.close"),
    );
    render_owned_modal_footer(frame, area, &items, state);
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
    let common = &state.keymap.common;
    let tab_action = tab_action_label(has_completion);
    let mut items = Vec::with_capacity(7);
    push_footer_key(&mut items, modal_filterable_confirm_key(common), enter);
    if has_completion {
        push_footer_key(&mut items, modal_focus_next_key(common), tab_action.clone());
    }
    push_footer_key(
        &mut items,
        state
            .keymap
            .modals
            .primary_non_printable_key(ChatModalAction::FileOpen),
        t!("search.action_open"),
    );
    push_footer_key(
        &mut items,
        state
            .keymap
            .modals
            .primary_non_printable_key(ChatModalAction::FileJumpToPost),
        t!("search.action_post"),
    );
    push_footer_key(
        &mut items,
        modal_filterable_filter_lr_key(common),
        t!("search.action_filter"),
    );
    push_footer_key(
        &mut items,
        modal_filterable_nav_ud_key(common),
        t!("search.action_select"),
    );
    if !has_completion {
        push_footer_key(&mut items, modal_focus_next_key(common), tab_action);
    }
    push_footer_key(
        &mut items,
        modal_filterable_cancel_key(common),
        t!("help_modal.close"),
    );
    render_owned_modal_footer(frame, area, &items, state);
}

fn render_post_list_footer(frame: &mut Frame<'_>, area: Rect, state: &AppState, with_unsave: bool) {
    let common = &state.keymap.common;
    let mut items = Vec::with_capacity(5);
    push_footer_key(
        &mut items,
        modal_filterable_confirm_key(common),
        t!("search.action_jump"),
    );
    push_footer_key(
        &mut items,
        modal_filterable_nav_ud_key(common),
        t!("search.action_select"),
    );
    push_footer_key(
        &mut items,
        modal_focus_next_key(common),
        t!("search.action_switch"),
    );
    if with_unsave {
        push_footer_key(
            &mut items,
            state
                .keymap
                .modals
                .primary_non_printable_key(ChatModalAction::UnsavePost),
            t!("search.action_unsave"),
        );
    }
    push_footer_key(
        &mut items,
        modal_filterable_cancel_key(common),
        t!("help_modal.close"),
    );
    render_owned_modal_footer(frame, area, &items, state);
}
