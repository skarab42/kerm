//! Mouse click helpers for modal chrome (search tabs/chips, browse filter chips, and 2-line rows).

use kerm_chat_core::{channel_lifecycle::BrowseChannelFilter, search::FileTypeFilter};
use ratatui::layout::Position;

use crate::{
    action::{
        Effect,
        browse_channels::{
            confirm_browse_channels_selection, set_browse_channels_filter,
            toggle_browse_channels_hide_joined,
        },
        pinned_modal::jump_to_selected_pinned_post,
        reminders_modal::open_selected_reminder,
        search::{
            jump_to_selected_search_post, preview_selected_search_file, set_file_type_filter,
            switch_search_tab_to,
        },
    },
    state::{AppState, LayoutRegions, Overlay, SearchTab},
};

pub(super) fn handle_two_line_modal_click(
    state: &mut AppState,
    regions: &LayoutRegions,
    len: usize,
    pos: Position,
) -> Vec<Effect> {
    let list_area = regions.overlay_list;
    if !list_area.contains(pos) {
        return Vec::new();
    }
    let idx = regions.overlay_list_offset + usize::from(pos.y.saturating_sub(list_area.y)) / 2;
    if idx >= len {
        return Vec::new();
    }
    match &mut state.overlay {
        Overlay::Search(modal) => {
            let tab = modal.tab;
            modal.selected = idx;
            if tab == SearchTab::Files {
                preview_selected_search_file(state)
            } else {
                jump_to_selected_search_post(state)
            }
        }
        Overlay::RemindersModal(modal) => {
            modal.selected = idx;
            open_selected_reminder(state)
        }
        Overlay::PinnedPosts(modal) => {
            modal.selected = idx;
            jump_to_selected_pinned_post(state)
        }
        Overlay::BrowseChannels(modal) => {
            modal.selected = idx;
            confirm_browse_channels_selection(state)
        }
        _ => Vec::new(),
    }
}

pub(super) fn handle_search_chrome_click(
    state: &mut AppState,
    regions: &LayoutRegions,
    pos: Position,
) -> Option<Vec<Effect>> {
    let Overlay::Search(modal) = &state.overlay else {
        return None;
    };
    for (idx, rect) in regions.search_tabs.iter().enumerate() {
        if rect.contains(pos)
            && let Some(tab) = SearchTab::from_index(idx)
        {
            return Some(switch_search_tab_to(state, tab));
        }
    }
    if modal.tab == SearchTab::Files {
        for (idx, rect) in regions.search_file_chips.iter().enumerate() {
            if rect.contains(pos)
                && let Some(&filter) = FileTypeFilter::ALL.get(idx)
            {
                return Some(set_file_type_filter(state, filter));
            }
        }
    }
    None
}

pub(super) fn handle_browse_chrome_click(
    state: &mut AppState,
    regions: &LayoutRegions,
    pos: Position,
) -> Option<Vec<Effect>> {
    if !matches!(state.overlay, Overlay::BrowseChannels(_)) {
        return None;
    }
    if regions.browse_hide_joined_toggle.contains(pos) {
        toggle_browse_channels_hide_joined(state);
        return Some(Vec::new());
    }
    for (idx, rect) in regions.browse_filter_chips.iter().enumerate() {
        if rect.contains(pos)
            && let Some(&filter) = BrowseChannelFilter::ALL.get(idx)
        {
            return Some(set_browse_channels_filter(state, filter));
        }
    }
    None
}
