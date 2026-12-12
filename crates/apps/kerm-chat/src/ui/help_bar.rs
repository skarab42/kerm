//! Responsive key-hint help bar and modal footer builder.

pub(crate) use kerm_tui::build_help_bar_line;
use kerm_tui::{build_responsive_help_bar, modal_footer_esc_rect};
use ratatui::{Frame, layout::Rect, widgets::Paragraph};
use rust_i18n::t;

use crate::state::{AppState, FocusPane, SidebarMuteTarget};

const HELP_DROP_PRIORITY: &[&str] = &["Tab", "Ctrl+C", "Ctrl+F", "Ctrl+K"];

/// Renders the bottom help bar, adapting spacing and optional items to `area.width`.
pub(super) fn render_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let entries = help_bar_entries(state);
    let bindings: Vec<(&str, &str)> = entries.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let line = build_responsive_help_bar(&bindings, area.width, HELP_DROP_PRIORITY, &state.theme);
    frame.render_widget(Paragraph::new(line), area);
}

fn help_bar_entries(state: &AppState) -> Vec<(&'static str, String)> {
    let mut items = pane_help_entries(state);
    items.push(("Ctrl+K", t!("help.quick_switcher").into_owned()));
    items.push(("Ctrl+F", t!("help.search").into_owned()));
    items.push(("Tab", t!("help.focus").into_owned()));
    items.push(("Ctrl+C", t!("help.quit").into_owned()));
    // Always keep `/?` last and pinned as the discovery escape hatch on narrow terminals.
    items.push(("/?", t!("help.help_cmd").into_owned()));
    items
}

fn pane_help_entries(state: &AppState) -> Vec<(&'static str, String)> {
    let selected_post = selected_post_for_help(state);
    let pairs: Vec<(&'static str, &'static str)> = match state.focus {
        FocusPane::Composer => vec![("↵", "help.send"), ("Shift+↵", "help.newline")],
        FocusPane::Sidebar => sidebar_help_entries(state),
        FocusPane::Messages if selected_post.is_some() => {
            let mut items = vec![
                ("↵", "help.thread"),
                ("e", "help.edit"),
                ("d", "help.delete"),
                ("r", "help.react"),
                ("y", "help.copy"),
                ("b", "help.bookmark"),
            ];
            append_media_help_keys(&mut items, selected_post);
            items
        }
        FocusPane::Messages => vec![
            ("↑/↓", "help.scroll"),
            ("↵", "help.thread"),
            ("Alt+↑/↓", "help.switch"),
        ],
        FocusPane::ThreadMessages if selected_post.is_some() => {
            let mut items = vec![
                ("e", "help.edit"),
                ("d", "help.delete"),
                ("r", "help.react"),
                ("y", "help.copy"),
                ("b", "help.bookmark"),
            ];
            append_media_help_keys(&mut items, selected_post);
            items.push(("Esc", "help.close"));
            items
        }
        FocusPane::ThreadMessages => vec![
            ("↑/↓", "help.scroll"),
            ("↵", "help.reply"),
            ("Esc", "help.close"),
        ],
        FocusPane::ThreadComposer => vec![
            ("↵", "help.reply"),
            ("Shift+↵", "help.newline"),
            ("Esc", "help.close"),
        ],
    };
    pairs
        .into_iter()
        .map(|(key, i18n_key)| (key, t!(i18n_key).into_owned()))
        .collect()
}

fn sidebar_help_entries(state: &AppState) -> Vec<(&'static str, &'static str)> {
    let mut items = vec![("↑/↓", "help.nav"), ("↵", "help.open")];
    if state.selected_draft_entry().is_some() {
        items.push(("d", "help.delete"));
    } else if let Some(muted) = selected_sidebar_mute_state(state) {
        items.push(("m", if muted { "help.unmute" } else { "help.mute" }));
    }
    items
}

fn selected_sidebar_mute_state(state: &AppState) -> Option<bool> {
    state
        .selected_sidebar_mute_target()
        .map(|target| match target {
            SidebarMuteTarget::Channel { muted, .. }
            | SidebarMuteTarget::Category { muted, .. } => muted,
        })
}

fn selected_post_for_help(state: &AppState) -> Option<&kerm_chat_api::models::post::Post> {
    let in_thread = match state.focus {
        FocusPane::Messages => false,
        FocusPane::ThreadMessages => true,
        _ => return None,
    };
    state.selected_post(in_thread)
}

fn append_media_help_keys(
    items: &mut Vec<(&'static str, &'static str)>,
    post: Option<&kerm_chat_api::models::post::Post>,
) {
    let Some(post) = post else {
        return;
    };
    if !post.permalink_embeds().is_empty() {
        items.push(("g", "help.goto"));
    }
    if crate::attachments::post_has_previewable(post) {
        items.push(("v", "help.preview"));
    }
    if crate::attachments::post_has_openable(post) {
        items.push(("o", "help.open"));
    }
    if crate::attachments::first_post_file(post).is_some() {
        items.push(("s", "help.save"));
    }
}

/// Renders a modal footer help bar and records the `"Esc"` cue's hit-rect in `modal_cancel_btn`.
pub(crate) fn render_modal_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    bindings: &[(&str, &str)],
    state: &AppState,
) {
    if let Some(rect) = modal_footer_esc_rect(area, bindings) {
        let mut regions = state.layout.get();
        regions.modal_cancel_btn = rect;
        state.layout.set(regions);
    }
    let line = build_help_bar_line(bindings, &state.theme);
    frame.render_widget(Paragraph::new(line), area);
}
