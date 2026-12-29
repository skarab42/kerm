//! Centered modal overlays and shared filterable modal shell.

mod helpers;

use kerm_tui::{Theme, UpdateOverlayRef, render_modal_frame, render_update_overlay_with};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

pub(super) use self::helpers::{
    record_overlay_list_window, record_overlay_modal_reset_list, render_modal_feedback_row,
};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, Overlay},
    ui::help_bar::{ModalNavMode, render_nav_confirm_cancel_footer},
};

/// Sub-areas returned by [`render_filterable_modal_shell`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FilterableModalAreas {
    pub outer: Rect,
    pub results: Rect,
    pub footer: Rect,
}

/// Display parameters for [`render_filterable_modal_shell`].
pub(super) struct FilterableModalSpec<'a> {
    pub size: (u16, u16),
    pub title: &'a str,
    pub query: &'a str,
    pub placeholder: &'a str,
}

/// Renders a centered frameless surface-elevated filterable modal shell (falling back to a
/// rounded border on transparent/`NO_COLOR` themes) with prompt input, a 1-row breathing spacer
/// before the footer, and an optional fallback divider.
pub(super) fn render_filterable_modal_shell(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: &FilterableModalSpec<'_>,
    theme: &Theme,
) -> FilterableModalAreas {
    let modal = render_modal_frame(frame, area, spec.size, spec.title, theme);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // filter input
            Constraint::Length(1), // divider / breathing room
            Constraint::Min(3),    // results list
            Constraint::Length(1), // breathing spacer before footer
            Constraint::Length(1), // footer hint
        ])
        .split(modal.inner);

    render_filter_input(frame, chunks[0], spec.query, spec.placeholder, theme);
    kerm_tui::render_input_divider(frame, chunks[1], theme);

    FilterableModalAreas {
        outer: modal.outer,
        results: chunks[2],
        footer: chunks[4],
    }
}

pub(super) fn render_filter_input(
    frame: &mut Frame<'_>,
    area: Rect,
    query: &str,
    placeholder: &str,
    theme: &Theme,
) {
    render_filter_input_with_focus(frame, area, (query, placeholder), true, theme);
}

pub(super) fn render_filter_input_with_focus(
    frame: &mut Frame<'_>,
    area: Rect,
    (query, placeholder): (&str, &str),
    focused: bool,
    theme: &Theme,
) {
    kerm_tui::fill_surface(frame, area, theme.surface_input);
    let (bar_glyph, bar_style) = kerm_tui::input_accent_bar(focused, theme);
    let prompt_fg = if focused {
        theme.accent
    } else {
        theme.text_muted
    };
    let mut spans = vec![
        Span::styled(format!("{bar_glyph} "), bar_style),
        Span::styled(
            "❯ ",
            Style::default().fg(prompt_fg).add_modifier(Modifier::BOLD),
        ),
    ];
    if query.is_empty() {
        spans.push(Span::styled(
            placeholder.to_owned(),
            Style::default().fg(theme.text_muted),
        ));
    } else {
        let text_budget = usize::from(area.width).saturating_sub(5);
        let visible = kerm_tui::tail_to_width(&sanitize_terminal_text(query), text_budget);
        spans.push(Span::styled(visible, Style::default().fg(theme.text)));
        if focused {
            spans.push(Span::styled("█", Style::default().fg(theme.accent)));
        }
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// Renders a frameless single-line `TextArea` input row with `surface_input` fill and focus bar.
pub(super) fn render_textarea_input_row(
    frame: &mut Frame<'_>,
    area: Rect,
    input: &ratatui_textarea::TextArea<'_>,
    focused: bool,
    theme: &Theme,
) {
    kerm_tui::fill_surface(frame, area, theme.surface_input);
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(4), Constraint::Min(1)])
        .split(area);
    let (bar_glyph, bar_style) = kerm_tui::input_accent_bar(focused, theme);
    let prompt_fg = if focused {
        theme.accent
    } else {
        theme.text_muted
    };
    let prompt = Paragraph::new(Line::from(vec![
        Span::styled(format!("{bar_glyph} "), bar_style),
        Span::styled(
            "❯ ",
            Style::default().fg(prompt_fg).add_modifier(Modifier::BOLD),
        ),
    ]));
    frame.render_widget(prompt, chunks[0]);
    frame.render_widget(input, chunks[1]);
}

/// Renders the active modal overlay (if any) centered over `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    match &state.overlay {
        Overlay::None => {}
        Overlay::Help => super::help_modal::render(frame, area, state),
        Overlay::QuickSwitcher(sw) => super::switcher::render(frame, area, state, sw),
        Overlay::BrowseChannels(m) => super::browse_channels::render(frame, area, state, m),
        Overlay::CreateChannel(m) => super::channel_create::render(frame, area, state, m),
        Overlay::ChannelEdit(m) => super::channel_edit::render(frame, area, state, m),
        Overlay::ChannelArchiveConfirm(c) => {
            super::channel_confirm::render_archive_confirm(frame, area, state, c);
        }
        Overlay::ChannelPrivacyConfirm(c) => {
            super::channel_confirm::render_privacy_confirm(frame, area, state, c);
        }
        Overlay::ConvertGm(m) => super::channel_convert::render(frame, area, state, m),
        Overlay::ThemePicker(_) | Overlay::KeymapPicker(_) => {
            render_named_picker_overlay(frame, area, state);
        }
        Overlay::StatusPicker(p) => super::status_picker::render(frame, area, state, *p),
        Overlay::WorkspacePicker(p) => super::workspace_picker::render(frame, area, state, *p),
        Overlay::DeleteConfirm(c) => super::delete_confirm::render(frame, area, state, c),
        Overlay::MarkAllReadConfirm(c) => {
            super::mark_all_read_confirm::render(frame, area, state, c);
        }
        Overlay::BroadcastConfirm(c) => super::broadcast_confirm::render(frame, area, state, c),
        Overlay::ReactionPicker(p) => super::reaction_picker::render(frame, area, state, p),
        Overlay::MediaPreview(p) => super::media_preview::render(frame, area, state, p),
        Overlay::PostItemsPicker(p) => super::post_items_picker::render(frame, area, state, p),
        Overlay::Search(s) => super::search_modal::render(frame, area, state, s),
        Overlay::NotifySettings(m) => super::notify_settings::render(frame, area, state, *m),
        Overlay::ChannelNotify(m) => super::channel_notify::render(frame, area, state, m),
        Overlay::MoveChannel(m) => super::move_channel::render(frame, area, state, m),
        Overlay::SidebarActions(m) => super::sidebar_actions::render(frame, area, state, m),
        Overlay::CategoryInput(m) => super::category_crud::render_input(frame, area, state, m),
        Overlay::CategoryDeleteConfirm(c) => {
            super::category_crud::render_delete_confirm(frame, area, state, c);
        }
        Overlay::CategorySort(m) => super::category_ops::render_sort_modal(frame, area, state, m),
        Overlay::CategoryMarkReadConfirm(c) => {
            super::category_ops::render_mark_read_confirm(frame, area, state, c);
        }
        _ => render_secondary_overlay(frame, area, state),
    }
}

fn render_secondary_overlay(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    match &state.overlay {
        Overlay::DmPicker(p) => super::dm_picker::render(frame, area, state, p),
        Overlay::ScheduleModal(m) => super::schedule_modal::render(frame, area, state, m),
        Overlay::RemindPicker(m) => super::remind_picker::render(frame, area, state, m),
        Overlay::ForwardPost(m) => super::forward_modal::render(frame, area, state, m),
        Overlay::MoveThread(m) => super::move_thread_modal::render(frame, area, state, m),
        Overlay::EditHistory(m) => super::edit_history_modal::render(frame, area, state, m),
        Overlay::RemindersModal(m) => super::reminders_modal::render(frame, area, state, m),
        Overlay::PinnedPosts(m) => super::pinned_modal::render(frame, area, state, m),
        Overlay::AckDetails(m) => super::ack_details_modal::render(frame, area, state, *m),
        Overlay::PriorityPicker(m) => super::priority_picker::render(frame, area, state, *m),
        Overlay::ChannelInfo(m) => super::channel_info::render(frame, area, state, m),
        Overlay::Update(m) => render_update_or_whats_new(
            frame,
            area,
            state,
            UpdateOverlayRef::Update(m, state.spinner()),
        ),
        Overlay::WhatsNew(m) => {
            render_update_or_whats_new(frame, area, state, UpdateOverlayRef::WhatsNew(m));
        }
        _ => {}
    }
}

/// Renders the active toast banner above an open modal overlay, anchored to the bottom of `area`
/// so it stays visible without overlapping `MediaPreview`'s image area or mutating modal
/// hit-test geometry.
pub(super) fn render_banner_if_present(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    if state.overlay == Overlay::None || area.height == 0 {
        return;
    }
    let slot_area = Rect::new(area.x, area.bottom().saturating_sub(1), area.width, 1);
    let stream_area = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    paint_banner_toast(frame, (stream_area, slot_area, area.bottom()), state);
}

/// Renders `state.banner` within `bounds` and prunes any occluded OSC 8 hyperlink regions.
pub(super) fn paint_banner_toast(
    frame: &mut Frame<'_>,
    bounds: (Rect, Rect, u16),
    state: &AppState,
) {
    let Some(banner) = &state.banner else {
        return;
    };
    let dismiss = if state.overlay == Overlay::None {
        t!("error.dismiss_hint")
    } else {
        std::borrow::Cow::Borrowed("")
    };
    if let Some(toast_area) = kerm_tui::render_banner_toast(
        frame,
        bounds,
        banner.kind,
        (&banner.text, &dismiss),
        &state.theme,
    ) {
        super::composer::prune_occluded_hyperlinks(state, toast_area);
    }
}

fn render_named_picker_overlay(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let (modal, list, offset, cancel_btn) = match &state.overlay {
        Overlay::ThemePicker(picker) => {
            let l = kerm_tui::render_theme_picker_modal_with(
                frame,
                area,
                (picker, &state.theme_registry, state.theme_auto),
                (&super::theme_picker::CHAT_THEME_KEYS, |k| {
                    t!(k).into_owned()
                }),
                (&state.theme, &state.keymap.common),
            );
            (l.modal, l.list, l.offset, l.cancel_btn)
        }
        Overlay::KeymapPicker(picker) => {
            let l = kerm_tui::render_keymap_picker_modal_with(
                frame,
                area,
                (picker, &state.keymap_registry),
                (&super::keymap_picker::CHAT_KEYMAP_KEYS, |k| {
                    t!(k).into_owned()
                }),
                (&state.theme, &state.keymap.common),
            );
            (l.modal, l.list, l.offset, l.cancel_btn)
        }
        _ => return,
    };
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    regions.overlay_list = list;
    regions.overlay_list_offset = offset;
    regions.modal_cancel_btn = cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}

fn render_update_or_whats_new(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    overlay: UpdateOverlayRef<'_>,
) {
    let layout = render_update_overlay_with(
        frame,
        area,
        overlay,
        ("kerm-chat", "help.scroll", "help_modal.close", |k| {
            t!(k).into_owned()
        }),
        (&state.theme, &state.keymap.common),
    );
    let mut regions = state.layout.get();
    regions.overlay_modal = layout.modal;
    regions.overlay_max_scroll = layout.max_scroll;
    regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}

/// Records `overlay_modal` outer bounds for outside-click dismissal hit-testing.
pub(super) fn record_overlay_modal(state: &AppState, modal: Rect) {
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    state.layout.set(regions);
}

/// Records modal outer/list hit-testing geometry for single-page list modals (offset `0`).
pub(super) fn record_modal_list_regions(state: &AppState, modal: Rect, list: Rect) {
    record_overlay_modal(state, modal);
    record_overlay_list_window(state, list, 0);
}

/// Renders a centered frameless filterable picker shell, records its modal rect, renders its
/// bracketless `nav / confirm / cancel` footer, and returns the inner results list [`Rect`].
pub(super) fn render_filterable_picker_chrome(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    spec: &FilterableModalSpec<'_>,
    footer_labels: (&str, &str, &str),
) -> Rect {
    let modal = render_filterable_modal_shell(frame, area, spec, &state.theme);
    record_overlay_modal(state, modal.outer);
    render_nav_confirm_cancel_footer(
        frame,
        modal.footer,
        state,
        ModalNavMode::Filterable,
        footer_labels,
    );
    modal.results
}
