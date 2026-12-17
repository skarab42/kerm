//! Responsive key-hint help bar and modal footer builder driven by the active [`ChatKeymap`].

pub(crate) use kerm_tui::build_help_bar_line;
use kerm_tui::{CommonGlobalAction, build_responsive_help_bar, modal_footer_esc_rect};
use ratatui::{Frame, layout::Rect, widgets::Paragraph};
use rust_i18n::t;

use crate::{
    keymap::{
        ChatComposerAction, ChatGlobalAction, ChatKeymap, ChatMessagesAction, ChatSidebarAction,
    },
    state::{AppState, FocusPane, SidebarMuteTarget},
};

/// Renders the bottom help bar, adapting spacing and optional items to `area.width`.
pub(super) fn render_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let entries = help_bar_entries(state);
    let drop_keys = global_drop_priority(&state.keymap);
    let drop_refs: Vec<&str> = drop_keys.iter().map(String::as_str).collect();
    let bindings: Vec<(&str, &str)> = entries
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let line = build_responsive_help_bar(&bindings, area.width, &drop_refs, &state.theme);
    frame.render_widget(Paragraph::new(line), area);
}

fn global_drop_priority(km: &ChatKeymap) -> Vec<String> {
    [
        km.common.global.primary_key(CommonGlobalAction::FocusNext),
        km.common.global.primary_key(CommonGlobalAction::Quit),
        km.global.primary_key(ChatGlobalAction::Search),
        km.global.primary_key(ChatGlobalAction::QuickSwitcher),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn help_bar_entries(state: &AppState) -> Vec<(String, String)> {
    let km = &state.keymap;
    let mut items = pane_help_entries(state);
    push_key(
        &mut items,
        km.global.primary_key(ChatGlobalAction::QuickSwitcher),
        "help.quick_switcher",
    );
    push_key(
        &mut items,
        km.global.primary_key(ChatGlobalAction::Search),
        "help.search",
    );
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::FocusNext),
        "help.focus",
    );
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::Quit),
        "help.quit",
    );
    // Always keep `/?` last and pinned as the discovery escape hatch on narrow terminals.
    items.push(("/?".to_owned(), t!("help.help_cmd").into_owned()));
    items
}

fn pane_help_entries(state: &AppState) -> Vec<(String, String)> {
    let km = &state.keymap;
    let selected_post = selected_post_for_help(state);
    match state.focus {
        FocusPane::Composer => composer_help_entries(km, false),
        FocusPane::Sidebar => sidebar_help_entries(state),
        FocusPane::Messages if selected_post.is_some() => {
            selected_message_help_entries(state, selected_post, false)
        }
        FocusPane::Messages => messages_idle_help_entries(km),
        FocusPane::ThreadsList => threads_list_help_entries(),
        FocusPane::ThreadMessages if selected_post.is_some() => {
            selected_message_help_entries(state, selected_post, true)
        }
        FocusPane::ThreadMessages => thread_idle_help_entries(km),
        FocusPane::ThreadComposer => composer_help_entries(km, true),
    }
}

fn composer_help_entries(km: &ChatKeymap, in_thread: bool) -> Vec<(String, String)> {
    let mut items = Vec::new();
    push_key(
        &mut items,
        km.composer.primary_key(ChatComposerAction::Send),
        if in_thread { "help.reply" } else { "help.send" },
    );
    push_key(
        &mut items,
        km.composer.primary_key(ChatComposerAction::Newline),
        "help.newline",
    );
    if in_thread {
        push_key(
            &mut items,
            km.common.global.primary_key(CommonGlobalAction::Dismiss),
            "help.close",
        );
    }
    items
}

fn sidebar_help_entries(state: &AppState) -> Vec<(String, String)> {
    let km = &state.keymap;
    let mut items = Vec::new();
    push_key(
        &mut items,
        pair_key(
            km.sidebar.primary_key(ChatSidebarAction::MoveUp),
            km.sidebar.primary_key(ChatSidebarAction::MoveDown),
        ),
        "help.nav",
    );
    push_key(
        &mut items,
        km.sidebar.primary_key(ChatSidebarAction::Confirm),
        "help.open",
    );
    push_key(
        &mut items,
        km.sidebar.primary_key(ChatSidebarAction::FocusComposer),
        "help.write",
    );
    if state.selected_draft_entry().is_some() {
        push_key(
            &mut items,
            km.sidebar.primary_key(ChatSidebarAction::DeleteDraft),
            "help.delete",
        );
    } else if let Some(muted) = selected_sidebar_mute_state(state) {
        push_key(
            &mut items,
            km.sidebar.primary_key(ChatSidebarAction::Mute),
            if muted { "help.unmute" } else { "help.mute" },
        );
    }
    items
}

fn messages_idle_help_entries(km: &ChatKeymap) -> Vec<(String, String)> {
    let mut items = Vec::new();
    push_key(
        &mut items,
        pair_key(
            km.messages.primary_key(ChatMessagesAction::MoveUp),
            km.messages.primary_key(ChatMessagesAction::MoveDown),
        ),
        "help.scroll",
    );
    push_key(
        &mut items,
        km.messages.primary_key(ChatMessagesAction::FocusComposer),
        "help.write",
    );
    push_key(
        &mut items,
        km.messages
            .primary_key(ChatMessagesAction::Confirm)
            .or_else(|| km.messages.primary_key(ChatMessagesAction::OpenThread)),
        "help.thread",
    );
    push_key(
        &mut items,
        pair_key(
            km.global.primary_key(ChatGlobalAction::PrevChannel),
            km.global.primary_key(ChatGlobalAction::NextChannel),
        ),
        "help.switch",
    );
    items
}

fn threads_list_help_entries() -> Vec<(String, String)> {
    vec![
        ("↵".to_owned(), t!("help.open").into_owned()),
        ("←/→".to_owned(), t!("threads.help_filter").into_owned()),
        ("m".to_owned(), t!("threads.help_read").into_owned()),
        ("a".to_owned(), t!("threads.help_mark_all").into_owned()),
        ("f".to_owned(), t!("threads.help_unfollow").into_owned()),
        ("o".to_owned(), t!("threads.help_channel").into_owned()),
        ("i".to_owned(), t!("help.write").into_owned()),
    ]
}

fn thread_idle_help_entries(km: &ChatKeymap) -> Vec<(String, String)> {
    let mut items = Vec::new();
    push_key(
        &mut items,
        pair_key(
            km.messages.primary_key(ChatMessagesAction::MoveUp),
            km.messages.primary_key(ChatMessagesAction::MoveDown),
        ),
        "help.scroll",
    );
    push_key(
        &mut items,
        km.messages.primary_key(ChatMessagesAction::Confirm),
        "help.reply",
    );
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::Dismiss),
        "help.close",
    );
    items
}

fn selected_message_help_entries(
    state: &AppState,
    post: Option<&kerm_chat_api::models::post::Post>,
    in_thread: bool,
) -> Vec<(String, String)> {
    let km = &state.keymap;
    let mut items = Vec::new();
    if !in_thread {
        push_key(
            &mut items,
            km.messages.primary_key(ChatMessagesAction::OpenThread),
            "help.thread",
        );
    }
    for (action, label) in [
        (ChatMessagesAction::Edit, "help.edit"),
        (ChatMessagesAction::Delete, "help.delete"),
        (ChatMessagesAction::React, "help.react"),
        (ChatMessagesAction::Copy, "help.copy"),
        (ChatMessagesAction::Bookmark, "help.bookmark"),
    ] {
        push_key(&mut items, km.messages.primary_key(action), label);
    }
    append_media_help_keys(&mut items, state, post);
    if in_thread {
        push_key(
            &mut items,
            km.common.global.primary_key(CommonGlobalAction::Dismiss),
            "help.close",
        );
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
    items: &mut Vec<(String, String)>,
    state: &AppState,
    post: Option<&kerm_chat_api::models::post::Post>,
) {
    let Some(post) = post else {
        return;
    };
    let km = &state.keymap;
    let subdomain = state.active_server().map_or("", |s| s.name.as_str());
    if !kerm_chat_core::attachments::extract_permalink_targets(post, subdomain).is_empty() {
        push_key(
            items,
            km.messages.primary_key(ChatMessagesAction::JumpPermalink),
            "help.goto",
        );
    }
    if kerm_chat_core::attachments::post_has_previewable(post) {
        push_key(
            items,
            km.messages.primary_key(ChatMessagesAction::PreviewMedia),
            "help.preview",
        );
    }
    if kerm_chat_core::attachments::post_has_openable(post) {
        push_key(
            items,
            km.messages.primary_key(ChatMessagesAction::OpenMedia),
            "help.open",
        );
    }
    if kerm_chat_core::attachments::first_post_file(post).is_some() {
        push_key(
            items,
            km.messages.primary_key(ChatMessagesAction::SaveMedia),
            "help.save",
        );
    }
}

fn push_key(items: &mut Vec<(String, String)>, key: Option<String>, i18n_key: &str) {
    if let Some(key) = key {
        items.push((key, t!(i18n_key).into_owned()));
    }
}

/// Formats a complementary key pair compactly (e.g. `Alt+↑` + `Alt+↓` -> `Alt+↑/↓`, `k` + `j` -> `k/j`).
pub(super) fn pair_key(first: Option<String>, second: Option<String>) -> Option<String> {
    match (first, second) {
        (Some(a), Some(b)) => {
            if let (Some((pa, ka)), Some((pb, kb))) = (a.rsplit_once('+'), b.rsplit_once('+'))
                && pa == pb
            {
                return Some(format!("{pa}+{ka}/{kb}"));
            }
            Some(format!("{a}/{b}"))
        }
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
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
