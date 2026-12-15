//! Centered modal overlays and shared filterable modal shell.

use kerm_tui::{
    CommonGlobalAction, HelpModalLabels, HelpSection, Theme, UpdateOverlayRef, render_modal_frame,
    render_update_overlay_with,
};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use rust_i18n::t;

use crate::{
    command::COMMAND_SPECS,
    format::sanitize_terminal_text,
    keymap::{
        ChatComposerAction, ChatGlobalAction, ChatKeymap, ChatMessagesAction, ChatSidebarAction,
    },
    state::{AppState, Overlay},
    ui::{help_bar::pair_key, render_modal_footer},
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

/// Renders a centered rounded filterable modal frame with prompt input and horizontal divider.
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
            Constraint::Length(1), // divider
            Constraint::Min(3),    // results list
            Constraint::Length(1), // footer hint
        ])
        .split(modal.inner);

    render_filter_input(frame, chunks[0], spec.query, spec.placeholder, theme);
    kerm_tui::render_horizontal_divider(frame, chunks[1], theme, false);

    FilterableModalAreas {
        outer: modal.outer,
        results: chunks[2],
        footer: chunks[3],
    }
}

fn render_filter_input(
    frame: &mut Frame<'_>,
    area: Rect,
    query: &str,
    placeholder: &str,
    theme: &Theme,
) {
    let prompt = Span::styled(
        "❯ ",
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    );
    let line = if query.is_empty() {
        Line::from(vec![
            prompt,
            Span::styled(
                placeholder.to_owned(),
                Style::default().fg(theme.text_muted),
            ),
        ])
    } else {
        Line::from(vec![
            prompt,
            Span::styled(
                sanitize_terminal_text(query),
                Style::default().fg(theme.text),
            ),
            Span::styled("█", Style::default().fg(theme.accent)),
        ])
    };
    frame.render_widget(Paragraph::new(line), area);
}

/// Renders the active modal overlay (if any) centered over `area`.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    match &state.overlay {
        Overlay::None => {}
        Overlay::Help => render_help_modal(frame, area, state),
        Overlay::QuickSwitcher(sw) => super::switcher::render(frame, area, state, sw),
        Overlay::ThemePicker(picker) => super::theme_picker::render(frame, area, state, picker),
        Overlay::KeymapPicker(picker) => super::keymap_picker::render(frame, area, state, *picker),
        Overlay::StatusPicker(picker) => super::status_picker::render(frame, area, state, *picker),
        Overlay::WorkspacePicker(picker) => {
            super::workspace_picker::render(frame, area, state, *picker);
        }
        Overlay::DeleteConfirm(confirm) => {
            super::delete_confirm::render(frame, area, state, confirm);
        }
        Overlay::ReactionPicker(picker) => {
            super::reaction_picker::render(frame, area, state, picker);
        }
        Overlay::MediaPreview(preview) => {
            super::media_preview::render(frame, area, state, preview);
        }
        Overlay::Search(search) => {
            super::search_modal::render(frame, area, state, search);
        }
        Overlay::NotifySettings(modal) => {
            super::notify_settings::render(frame, area, state, *modal);
        }
        Overlay::DmPicker(picker) => {
            super::dm_picker::render(frame, area, state, picker);
        }
        Overlay::Update(m) => render_update_or_whats_new(
            frame,
            area,
            state,
            UpdateOverlayRef::Update(m, state.spinner_frame),
        ),
        Overlay::WhatsNew(m) => {
            render_update_or_whats_new(frame, area, state, UpdateOverlayRef::WhatsNew(m));
        }
    }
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

fn render_help_modal(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let keys_heading = t!("help_modal.keys_section");
    let cmds_heading = t!("help_modal.commands_section");
    let sections = [
        HelpSection {
            heading: &keys_heading,
            rows: help_keybinding_rows(&state.keymap),
        },
        HelpSection {
            heading: &cmds_heading,
            rows: help_command_rows(),
        },
    ];
    let title = t!("help_modal.title");
    let scroll = t!("help.scroll");
    let close = t!("help_modal.close");
    let labels = HelpModalLabels {
        title: &title,
        scroll: &scroll,
        close: &close,
    };
    let layout = kerm_tui::render_help_modal(
        frame,
        area,
        (&sections, state.help_scroll),
        &labels,
        &state.theme,
    );
    let mut regions = state.layout.get();
    regions.overlay_modal = layout.modal;
    regions.overlay_max_scroll = layout.max_scroll;
    regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}

fn help_keybinding_rows(km: &ChatKeymap) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    push_help_group(
        &mut rows,
        &[
            km.global.primary_key(ChatGlobalAction::QuickSwitcher),
            km.global.primary_key(ChatGlobalAction::Search),
            pair_key(
                km.global.primary_key(ChatGlobalAction::PrevChannel),
                km.global.primary_key(ChatGlobalAction::NextChannel),
            ),
        ],
        "help_modal.key_switcher",
    );
    push_help_group(
        &mut rows,
        &[
            km.common.global.primary_key(CommonGlobalAction::FocusNext),
            km.sidebar.primary_key(ChatSidebarAction::Mute),
            km.composer.primary_key(ChatComposerAction::Newline),
            km.common.global.primary_key(CommonGlobalAction::Dismiss),
        ],
        "help_modal.key_focus",
    );
    push_help_group(
        &mut rows,
        &[
            join_slash(&[
                km.messages.primary_key(ChatMessagesAction::Confirm),
                km.messages.primary_key(ChatMessagesAction::OpenThread),
            ]),
            join_slash(&[
                km.messages.primary_key(ChatMessagesAction::Edit),
                km.messages.primary_key(ChatMessagesAction::Delete),
                km.messages.primary_key(ChatMessagesAction::React),
                km.messages.primary_key(ChatMessagesAction::Copy),
                km.messages.primary_key(ChatMessagesAction::Bookmark),
                km.messages.primary_key(ChatMessagesAction::JumpPermalink),
            ]),
        ],
        "help_modal.key_messages",
    );
    rows
}

fn push_help_group(rows: &mut Vec<(String, String)>, parts: &[Option<String>], i18n_key: &str) {
    let joined: Vec<&str> = parts.iter().flatten().map(String::as_str).collect();
    if !joined.is_empty() {
        rows.push((joined.join(" · "), t!(i18n_key).into_owned()));
    }
}

fn join_slash(parts: &[Option<String>]) -> Option<String> {
    let joined: Vec<&str> = parts.iter().flatten().map(String::as_str).collect();
    (!joined.is_empty()).then(|| joined.join("/"))
}

fn help_command_rows() -> Vec<(String, String)> {
    COMMAND_SPECS
        .iter()
        .filter(|spec| {
            !matches!(
                spec.name,
                "ws" | "unmute" | "saved" | "notify" | "keymap" | "update" | "quit"
            )
        })
        .map(|spec| {
            let (usage, desc) = match spec.name {
                "join" => ("/join | /ws", t!("help_modal.cmd_join_ws")),
                "meet" => ("/meet [target|web|…]", t!(spec.description_key)),
                "mute" => ("/mute | /unmute", t!(spec.description_key)),
                "search" => ("/search | /saved", t!(spec.description_key)),
                "theme" => ("/theme | /keymap", t!("help_modal.cmd_theme_keymap")),
                "mouse" => (
                    "/mouse | /notify | /update",
                    t!("help_modal.cmd_mouse_notify"),
                ),
                "logout" => ("/logout | /quit | /q", t!("help_modal.cmd_logout_quit")),
                _ => (spec.usage, t!(spec.description_key)),
            };
            (usage.to_owned(), desc.into_owned())
        })
        .collect()
}

/// Renders a centered rounded filterable picker frame, records its modal rect, renders its
/// footer, and returns the inner results list [`Rect`].
pub(super) fn render_filterable_picker_chrome(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    spec: &FilterableModalSpec<'_>,
    footer: &[(&str, &str)],
) -> Rect {
    let modal = render_filterable_modal_shell(frame, area, spec, &state.theme);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal.outer;
    state.layout.set(regions);
    render_modal_footer(frame, modal.footer, footer, state);
    modal.results
}
