//! Top-level Ratatui layout and rendering entry point.

mod ack_details_modal;
#[cfg(test)]
mod ack_render_tests;
mod broadcast_confirm;
#[cfg(test)]
mod broadcast_confirm_tests;
mod browse_channels;
#[cfg(test)]
mod browse_channels_tests;
mod category_crud;
#[cfg(test)]
mod category_crud_tests;
mod category_ops;
#[cfg(test)]
mod category_ops_tests;
mod channel_confirm;
mod channel_convert;
mod channel_create;
mod channel_edit;
mod channel_info;
#[cfg(test)]
mod channel_info_tests;
#[cfg(test)]
mod channel_lifecycle_tests;
mod channel_notify;
mod composer;
#[cfg(test)]
mod composer_counter_tests;
#[cfg(test)]
mod composer_preview_tests;
mod delete_confirm;
mod dm_picker;
#[cfg(test)]
mod dm_picker_tests;
mod drafts_view;
#[cfg(test)]
mod drafts_view_tests;
mod edit_history_modal;
#[cfg(test)]
mod edit_history_modal_tests;
#[cfg(test)]
mod ephemeral_tests;
mod footer;
mod forward_modal;
#[cfg(test)]
mod forward_modal_tests;
mod help_bar;
mod help_modal;
mod info_card;
#[cfg(test)]
mod info_card_tests;
#[cfg(test)]
mod inline_complete_tests;
#[cfg(test)]
mod inline_image_tests;
mod inline_images;
mod keymap_picker;
mod linked_markdown;
mod mail_card;
#[cfg(test)]
mod mail_card_tests;
mod mark_all_read_confirm;
#[cfg(test)]
mod markdown_tokens_tests;
mod media_preview;
mod message_attachments;
mod message_item;
mod messages;
mod messages_header;
#[cfg(test)]
mod modal_footer_keymap_tests;
mod move_channel;
#[cfg(test)]
mod move_channel_tests;
mod move_thread_modal;
#[cfg(test)]
mod move_thread_modal_tests;
mod notify_settings;
mod onboarding;
mod overlays;
mod permalink_card;
#[cfg(test)]
mod pin_tests;
mod pinned_modal;
#[cfg(test)]
mod pinned_modal_tests;
#[cfg(test)]
mod post_actions_tests;
mod post_items_picker;
mod priority_picker;
#[cfg(test)]
mod priority_picker_tests;
mod reaction_picker;
mod remind_picker;
#[cfg(test)]
mod remind_picker_tests;
mod reminders_modal;
#[cfg(test)]
mod reminders_modal_tests;
mod schedule_modal;
mod scrollable_text;
mod search_modal;
mod sidebar;
mod sidebar_actions;
#[cfg(test)]
mod sidebar_actions_tests;
mod sidebar_rows;
mod status_picker;
mod stream;
#[cfg(test)]
mod stream_cache_tests;
#[cfg(test)]
mod surface_elevation_tests;
mod switcher;
#[cfg(test)]
mod tests;
mod theme_picker;
mod thread;
mod thread_chrome;
mod threads_view;
#[cfg(test)]
mod threads_view_tests;
mod two_line_modal;
mod voice_card;
#[cfg(test)]
mod voice_card_tests;
mod webhook_attachments;
#[cfg(test)]
mod wide_content_tests;
mod workspace_picker;

use kerm_tui::{
    MIN_TERMINAL_HEIGHT, MIN_TERMINAL_WIDTH, Theme, render_app_shell, render_horizontal_divider,
    render_too_small, render_vertical_divider,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::Color,
};
use rust_i18n::t;

#[cfg(test)]
pub(crate) use self::sidebar::sidebar_visual_index;
pub(crate) use self::{
    help_bar::{build_help_bar_line, render_modal_footer},
    notify_settings::notify_mode_index,
    sidebar::{sidebar_logical_index, sidebar_visual_len},
};
use crate::state::{AppState, LayoutRegions, MainView, Screen};

/// Renders the entire `kerm-chat` TUI frame from [`AppState`].
pub(crate) fn draw(frame: &mut Frame<'_>, state: &AppState) {
    state.layout.set(LayoutRegions::default());
    state.hyperlink_regions.borrow_mut().clear();
    let area = frame.area();
    if area.width < MIN_TERMINAL_WIDTH || area.height < MIN_TERMINAL_HEIGHT {
        let title = t!("app.too_small_title").into_owned();
        let hint = t!(
            "app.too_small_hint",
            min_w = MIN_TERMINAL_WIDTH,
            min_h = MIN_TERMINAL_HEIGHT,
            width = area.width,
            height = area.height,
        )
        .into_owned();
        render_too_small(frame, area, &title, &hint, &state.theme);
        return;
    }

    if let Screen::Onboarding(onboarding_state) = &state.screen {
        onboarding::render(frame, area, onboarding_state, &state.theme, &state.keymap);
        return;
    }

    let shell = render_app_shell(frame, area, &state.theme);
    let mut regions = state.layout.get();
    regions.sidebar = shell.sidebar;
    state.layout.set(regions);

    sidebar::render(frame, shell.sidebar, state);
    render_main_workspace(frame, shell.main, area.width, state);
    footer::render_status_strip(frame, shell.status_strip, state);
    help_bar::render_help_bar(frame, shell.help_bar, state);
    overlays::render(frame, area, state);
    overlays::render_banner_if_present(frame, area, state);
}

fn render_main_workspace(frame: &mut Frame<'_>, area: Rect, total_width: u16, state: &AppState) {
    let narrow_thread = state.main_view != MainView::Drafts
        && state.thread.is_some()
        && total_width < thread::THREAD_SPLIT_MIN_WIDTH;
    let mut regions = state.layout.get();
    regions.narrow_thread_only = narrow_thread;
    state.layout.set(regions);

    if state.main_view == MainView::Threads {
        render_threads_workspace(frame, area, total_width, narrow_thread, state);
        return;
    }
    if state.main_view == MainView::Drafts {
        drafts_view::render(frame, area, state);
        return;
    }

    if state.thread.is_none() {
        render_chat_column(frame, area, state);
        return;
    }
    if narrow_thread {
        thread::render(frame, area, state, true);
        return;
    }
    let (left, right) = split_with_optional_seam(
        frame,
        area,
        [Constraint::Percentage(60), Constraint::Percentage(40)],
        &state.theme,
    );
    render_chat_column(frame, left, state);
    thread::render(frame, right, state, false);
}

fn render_threads_workspace(
    frame: &mut Frame<'_>,
    area: Rect,
    total_width: u16,
    narrow_thread: bool,
    state: &AppState,
) {
    if narrow_thread {
        thread::render(frame, area, state, true);
        return;
    }
    if total_width < thread::THREAD_SPLIT_MIN_WIDTH {
        threads_view::render_list(frame, area, state);
        return;
    }
    let (left, right) = split_with_optional_seam(
        frame,
        area,
        [Constraint::Percentage(45), Constraint::Percentage(55)],
        &state.theme,
    );
    threads_view::render_list(frame, left, state);
    if state.thread.is_some() {
        thread::render(frame, right, state, false);
    } else {
        threads_view::render_empty_detail(frame, right, state);
    }
}

fn split_with_optional_seam(
    frame: &mut Frame<'_>,
    area: Rect,
    ratios: [Constraint; 2],
    theme: &Theme,
) -> (Rect, Rect) {
    if theme.has_panel_surface() && theme.surface_panel != theme.surface_base {
        let split = Layout::default()
            .direction(Direction::Horizontal)
            .constraints(ratios)
            .split(area);
        kerm_tui::fill_surface(frame, split[1], theme.surface_panel);
        (split[0], split[1])
    } else {
        let split = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([ratios[0], Constraint::Length(1), ratios[1]])
            .split(area);
        render_vertical_divider(frame, split[1], theme);
        (split[0], split[2])
    }
}

fn render_chat_column(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let previewing = state.is_previewing_channel();
    let header_h = kerm_tui::header_height(frame.area().height, &state.theme);
    let top_gap = u16::from(header_h >= 3);
    let preview = composer::prepare_composer_preview(state, false, previewing, area);
    let preview_h = preview
        .as_ref()
        .map_or(0, composer::ComposerPreview::height);
    let div_h = composer::composer_divider_height(state, false, previewing);
    let composer_height = if previewing {
        2
    } else {
        kerm_tui::composer_height(&state.composer)
    };

    // Fixed-height transient slot (sections[3]) prevents message stream jumping when
    // typing indicators, toasts, or slash completions appear and disappear.
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_h),        // aligned channel header
            Constraint::Length(top_gap),         // breathing room below 3-row header
            Constraint::Min(4),                  // author-grouped message stream
            Constraint::Length(1),               // fixed transient slot (typing)
            Constraint::Length(preview_h),       // docked live Markdown preview (0 when closed)
            Constraint::Length(div_h),           // rule / length badge above composer
            Constraint::Length(composer_height), // open composer or preview banner
        ])
        .split(area);

    record_chat_regions(state, sections[0].union(sections[2]), sections[6]);
    messages::render_stream(frame, sections[2], state);
    messages_header::render_header(frame, sections[0], state);
    let completions = composer::active_completions(state);
    composer::render_transient_overlays(frame, sections[2], sections[3], state, &completions);
    if let Some(preview) = preview {
        preview.render(frame, sections[4], state);
    }

    let composer_focused = state.is_composer_focused();
    if previewing {
        render_horizontal_divider(frame, sections[5], &state.theme, composer_focused);
        messages_header::render_preview_banner(frame, sections[6], state, composer_focused);
    } else {
        composer::render_composer_divider(frame, sections[5], state, false, composer_focused);
        composer::render_composer(frame, sections[6], state, &completions);
    }
}

fn record_chat_regions(state: &AppState, messages: Rect, composer: Rect) {
    let mut regions = state.layout.get();
    regions.messages = messages;
    regions.composer = composer;
    state.layout.set(regions);
}

/// Returns the status dot glyph and theme color for a user's [`PresenceState`].
pub(crate) const fn presence_dot(
    status: Option<&kerm_chat_api::models::user::PresenceState>,
    theme: &Theme,
) -> (&'static str, Color) {
    use kerm_chat_api::models::user::PresenceState;
    match status {
        Some(PresenceState::Online) => ("●", theme.status_online),
        Some(PresenceState::Away) => ("◐", theme.status_away),
        Some(PresenceState::Dnd) => ("●", theme.status_dnd),
        Some(PresenceState::Offline | PresenceState::Other(_)) | None => {
            ("○", theme.status_offline)
        }
    }
}
