//! `Files` tab TEA handlers for the Channel Info & Members panel: lazy loading, type filter
//! switching, pagination prefetch, file actions, and fenced response reducers.

use kerm_chat_api::{
    FileSearchResults,
    models::{post::FileInfo, user::User},
};
use kerm_chat_core::{
    channel_info::{ChannelInfoTab, build_channel_files_query},
    search::{FileTypeFilter, merge_file_search_page},
};
use kerm_tui::{local_utc_offset_seconds, wrap_index};

use super::{ChannelFilesLoadParams, ChannelInfoEffect, ChannelInfoOrigin, ChannelInfoTarget};
use crate::{
    action::{
        Effect,
        media::{emit_download_attachment, preview_file_info},
        search::{SEARCH_PREFETCH_THRESHOLD, jump_to_file_post},
    },
    state::{AppState, ChannelInfoModalState, Overlay, clamp_list_index},
};

/// Lazily loads page 0 of channel files when switching to [`ChannelInfoTab::Files`] if not yet
/// loaded or in flight.
pub(super) fn ensure_channel_files_loaded(state: &mut AppState) -> Vec<Effect> {
    let should_load = matches!(
        &state.overlay,
        Overlay::ChannelInfo(modal)
            if modal.active_tab == ChannelInfoTab::Files
                && !modal.files.loaded
                && !modal.files.loading
    );
    if !should_load {
        return Vec::new();
    }
    request_channel_files_page(state, 0)
}

/// Switches the active [`FileTypeFilter`] on the `Files` tab and reloads page 0 from the server.
pub(super) fn set_channel_file_filter(state: &mut AppState, filter: FileTypeFilter) -> Vec<Effect> {
    let Overlay::ChannelInfo(modal) = &mut state.overlay else {
        return Vec::new();
    };
    if modal.active_tab != ChannelInfoTab::Files || modal.files.filter == filter {
        return Vec::new();
    }
    modal.files.reset_for_filter(filter);
    request_channel_files_page(state, 0)
}

/// Cycles the active [`FileTypeFilter`] forward (`next == true`) or backward (`next == false`).
pub(super) fn cycle_channel_file_filter(state: &mut AppState, next: bool) -> Vec<Effect> {
    let Overlay::ChannelInfo(modal) = &state.overlay else {
        return Vec::new();
    };
    let next_filter = if next {
        modal.files.filter.next()
    } else {
        modal.files.filter.prev()
    };
    set_channel_file_filter(state, next_filter)
}

/// Moves the selected index in the `Files` tab with wrap-around and prefetches the next page
/// when navigating near the bottom.
pub(super) fn move_files_selection(state: &mut AppState, delta: isize) -> Vec<Effect> {
    let len = match &state.overlay {
        Overlay::ChannelInfo(modal) if !modal.files.loading => modal.files.results.len(),
        _ => return Vec::new(),
    };
    if let Overlay::ChannelInfo(modal) = &mut state.overlay
        && let Some(next) = wrap_index(modal.files.selected, delta, len)
    {
        modal.files.selected = next;
    }
    if delta > 0 {
        return maybe_prefetch_next_files_page(state);
    }
    Vec::new()
}

fn maybe_prefetch_next_files_page(state: &mut AppState) -> Vec<Effect> {
    let next_page = match &state.overlay {
        Overlay::ChannelInfo(modal)
            if modal.active_tab == ChannelInfoTab::Files
                && modal.files.has_more
                && !modal.files.loading
                && !modal.files.loading_more
                && !modal.files.results.is_empty()
                && modal
                    .files
                    .results
                    .len()
                    .saturating_sub(1)
                    .saturating_sub(modal.files.selected)
                    <= SEARCH_PREFETCH_THRESHOLD =>
        {
            modal.files.page.saturating_add(1)
        }
        _ => return Vec::new(),
    };
    request_channel_files_page(state, next_page)
}

fn request_channel_files_page(state: &mut AppState, page: u32) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let (subdomain, team_id) = (server.name.clone(), server.effective_team_id());
    let (channel_id, filter) = match &state.overlay {
        Overlay::ChannelInfo(modal) => (modal.channel_id, modal.files.filter),
        _ => return Vec::new(),
    };
    let Some(channel) = state.channel_or_preview(channel_id) else {
        return Vec::new();
    };
    let Some(query) = build_channel_files_query(&channel.name, filter) else {
        if let Overlay::ChannelInfo(modal) = &mut state.overlay {
            modal.files.loaded = true;
            modal.files.loading = false;
            modal.files.loading_more = false;
            modal.files.has_more = false;
        }
        return Vec::new();
    };
    let request_id = state.next_channel_info_request_id();
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.files.request_id = request_id;
        if page == 0 {
            modal.files.loading = true;
            modal.files.loading_more = false;
            modal.files.error = None;
            modal.files.selected = 0;
        } else {
            modal.files.loading_more = true;
        }
    }
    vec![Effect::ChannelInfo(ChannelInfoEffect::LoadFilesPage(
        ChannelFilesLoadParams {
            target: ChannelInfoTarget {
                generation: state.workspace_generation,
                subdomain,
                channel_id,
            },
            request_id,
            team_id,
            query,
            page,
            time_zone_offset: Some(local_utc_offset_seconds()),
        },
    ))]
}

fn selected_channel_file(state: &AppState) -> Option<FileInfo> {
    let Overlay::ChannelInfo(modal) = &state.overlay else {
        return None;
    };
    if modal.active_tab != ChannelInfoTab::Files || modal.files.loading {
        return None;
    }
    let idx = modal
        .files
        .selected
        .min(modal.files.results.len().saturating_sub(1));
    modal.files.results.get(idx).cloned()
}

/// Handles a left-click on a 2-line file row in the `Files` tab, selecting and previewing it.
pub(super) fn click_files_row(state: &mut AppState, idx: usize) -> Vec<Effect> {
    let in_bounds = match &mut state.overlay {
        Overlay::ChannelInfo(modal)
            if modal.active_tab == ChannelInfoTab::Files
                && !modal.files.loading
                && idx < modal.files.results.len() =>
        {
            modal.files.selected = idx;
            true
        }
        _ => false,
    };
    if !in_bounds {
        return Vec::new();
    }
    preview_selected_channel_file(state)
}

/// Opens the in-TUI media preview (`Enter` / click) for the selected channel file.
pub(super) fn preview_selected_channel_file(state: &mut AppState) -> Vec<Effect> {
    selected_channel_file(state).map_or_else(Vec::new, |file| preview_file_info(state, file))
}

/// Downloads and opens the selected channel file in the OS default app (`Ctrl+O`).
pub(super) fn open_selected_channel_file(state: &mut AppState) -> Vec<Effect> {
    selected_channel_file(state).map_or_else(Vec::new, |file| {
        emit_download_attachment(state, file.id, file.name, true)
    })
}

/// Downloads and saves the selected channel file to Downloads (`s`).
pub(super) fn save_selected_channel_file(state: &mut AppState) -> Vec<Effect> {
    selected_channel_file(state).map_or_else(Vec::new, |file| {
        emit_download_attachment(state, file.id, file.name, false)
    })
}

/// Closes the Channel Info modal and jumps to the parent post of the selected file (`Ctrl+G`).
pub(super) fn jump_to_selected_channel_file_post(state: &mut AppState) -> Vec<Effect> {
    selected_channel_file(state).map_or_else(Vec::new, |file| jump_to_file_post(state, &file))
}

/// Applies a fenced [`ChannelInfoAction::FilesPageLoaded`] response.
pub(super) fn apply_files_page_loaded(
    state: &mut AppState,
    origin: ChannelInfoOrigin,
    (request_id, page): (u64, u32),
    results: FileSearchResults,
    users: Vec<User>,
) -> Vec<Effect> {
    if origin.generation != state.workspace_generation {
        return Vec::new();
    }
    state.insert_users(users);
    if let Overlay::ChannelInfo(modal) = &mut state.overlay
        && modal.channel_id == origin.channel_id
        && modal.files.request_id == request_id
    {
        if page == 0 {
            modal.files.selected = 0;
        }
        let outcome = merge_file_search_page(
            &mut modal.files.results,
            &mut modal.files.has_limitation,
            page,
            results,
        );
        modal.files.page = page;
        modal.files.has_more = outcome.has_more;
        modal.files.loaded = true;
        modal.files.loading = false;
        modal.files.loading_more = false;
        modal.files.error = None;
        clamp_list_index(&mut modal.files.selected, modal.files.results.len());
    }
    Vec::new()
}

/// Applies a fenced [`ChannelInfoFailureKind::FilesPage`] failure; returns `true` when the
/// caller should surface an error toast banner.
pub(super) fn apply_files_page_failed(
    modal: &mut ChannelInfoModalState,
    request_id: u64,
    message: &str,
) -> bool {
    if modal.files.request_id != request_id {
        return false;
    }
    if modal.files.loading_more {
        modal.files.loading_more = false;
        modal.files.has_more = false;
        return true;
    }
    modal.files.loading = false;
    if modal.files.results.is_empty() {
        modal.files.error = Some(message.to_owned());
        false
    } else {
        true
    }
}
