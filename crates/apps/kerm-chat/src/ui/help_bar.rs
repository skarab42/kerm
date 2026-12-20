//! Responsive key-hint help bar and modal footer builder driven by the active [`ChatKeymap`].

mod message_hints;

pub(crate) use kerm_tui::build_help_bar_line;
use kerm_tui::{CommonGlobalAction, build_responsive_help_bar, modal_footer_esc_rect};
use ratatui::{Frame, layout::Rect, widgets::Paragraph};
use rust_i18n::t;

use self::message_hints::{selected_message_help_entries, selected_post_for_help};
use crate::{
    keymap::{
        ChatComposerAction, ChatGlobalAction, ChatKeymap, ChatMessagesAction, ChatSidebarAction,
    },
    state::{AppState, DraftsTab, FocusPane, SidebarMuteTarget},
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
        km.composer.primary_key(ChatComposerAction::ScheduleMessage),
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
    for (key, label) in [
        (
            km.global.primary_key(ChatGlobalAction::QuickSwitcher),
            "help.quick_switcher",
        ),
        (
            km.global.primary_key(ChatGlobalAction::Search),
            "help.search",
        ),
        (
            km.common.global.primary_key(CommonGlobalAction::FocusNext),
            "help.focus",
        ),
        (
            km.common.global.primary_key(CommonGlobalAction::Quit),
            "help.quit",
        ),
    ] {
        push_key(&mut items, key, label);
    }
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
        FocusPane::DraftsList => drafts_list_help_entries(state.drafts_view.tab),
        FocusPane::ThreadMessages if selected_post.is_some() => {
            selected_message_help_entries(state, selected_post, true)
        }
        FocusPane::ThreadMessages => thread_idle_help_entries(km),
        FocusPane::ThreadComposer => composer_help_entries(km, true),
    }
}

fn composer_help_entries(km: &ChatKeymap, in_thread: bool) -> Vec<(String, String)> {
    let send_label = if in_thread { "help.reply" } else { "help.send" };
    let mut items = Vec::new();
    push_key(
        &mut items,
        km.composer.primary_key(ChatComposerAction::Send),
        send_label,
    );
    push_key(
        &mut items,
        km.composer.primary_key(ChatComposerAction::Newline),
        "help.newline",
    );
    push_key(
        &mut items,
        km.composer.primary_key(ChatComposerAction::ScheduleMessage),
        "help.schedule",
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
    if let Some(muted) = selected_sidebar_mute_state(state) {
        push_key(
            &mut items,
            km.sidebar.primary_key(ChatSidebarAction::Mute),
            if muted { "help.unmute" } else { "help.mute" },
        );
        if state.selected_channel_id().is_some() {
            push_key(
                &mut items,
                km.sidebar
                    .primary_key(ChatSidebarAction::ChannelNotifications),
                "help.notify",
            );
        }
    }
    items
}

fn push_messages_scroll_key(items: &mut Vec<(String, String)>, km: &ChatKeymap) {
    push_key(
        items,
        pair_key(
            km.messages.primary_key(ChatMessagesAction::MoveUp),
            km.messages.primary_key(ChatMessagesAction::MoveDown),
        ),
        "help.scroll",
    );
}

fn push_msg(
    items: &mut Vec<(String, String)>,
    km: &ChatKeymap,
    action: ChatMessagesAction,
    i18n_key: &str,
) {
    push_key(items, km.messages.primary_key(action), i18n_key);
}

fn messages_idle_help_entries(km: &ChatKeymap) -> Vec<(String, String)> {
    let mut items = Vec::new();
    push_messages_scroll_key(&mut items, km);
    push_msg(
        &mut items,
        km,
        ChatMessagesAction::FocusComposer,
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

fn drafts_list_help_entries(tab: DraftsTab) -> Vec<(String, String)> {
    const DRAFTS_KEYS: &[(&str, &str)] = &[
        ("↵", "help.open"),
        ("←/→", "drafts_view.help_tab"),
        ("d", "help.delete"),
        ("Esc", "help.back"),
    ];
    const SCHEDULED_KEYS: &[(&str, &str)] = &[
        ("↵/e", "help.edit"),
        ("r", "drafts_view.help_reschedule"),
        ("s", "drafts_view.help_send_now"),
        ("d", "help.delete"),
        ("o", "help.open"),
        ("←/→", "drafts_view.help_tab"),
    ];
    let pairs = match tab {
        DraftsTab::Drafts => DRAFTS_KEYS,
        DraftsTab::Scheduled => SCHEDULED_KEYS,
    };
    pairs
        .iter()
        .map(|&(k, key)| (k.to_owned(), t!(key).into_owned()))
        .collect()
}

fn threads_list_help_entries() -> Vec<(String, String)> {
    vec![
        ("↵".to_owned(), t!("help.open").into_owned()),
        ("←/→".to_owned(), t!("threads.help_filter").into_owned()),
        ("m".to_owned(), t!("threads.help_read").into_owned()),
        ("a".to_owned(), t!("threads.help_mark_all").into_owned()),
        ("f".to_owned(), t!("threads.help_unfollow").into_owned()),
        ("K".to_owned(), t!("help.copy_link").into_owned()),
        ("o".to_owned(), t!("threads.help_channel").into_owned()),
        ("i".to_owned(), t!("help.write").into_owned()),
    ]
}

fn thread_idle_help_entries(km: &ChatKeymap) -> Vec<(String, String)> {
    let mut items = Vec::new();
    push_messages_scroll_key(&mut items, km);
    push_msg(&mut items, km, ChatMessagesAction::Confirm, "help.reply");
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::Dismiss),
        "help.close",
    );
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
