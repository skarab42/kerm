//! Responsive key-hint help bar and modal footer builder driven by the active [`ChatKeymap`].

mod message_hints;
mod modal_footer;
mod sidebar_hints;

pub(crate) use kerm_tui::build_help_bar_line;
pub(super) use kerm_tui::pair_key;
use kerm_tui::{
    CommonGlobalAction, build_responsive_help_bar, modal_cancel_key, modal_filterable_cancel_key,
    modal_footer_key_rect,
};
use ratatui::{Frame, layout::Rect, widgets::Paragraph};
use rust_i18n::t;

pub(crate) use self::modal_footer::{
    FooterKey, ModalNavMode, push_footer_key, push_footer_literal, render_footer_spec,
    render_nav_confirm_cancel_footer, render_nav_tab_confirm_cancel_footer,
    render_owned_modal_footer,
};
use self::{
    message_hints::{message_drop_priority, selected_message_help_entries, selected_post_for_help},
    sidebar_hints::{sidebar_drop_priority, sidebar_help_entries, sidebar_move_help_entries},
};
use crate::{
    keymap::{ChatComposerAction, ChatGlobalAction, ChatKeymap, ChatMessagesAction},
    state::{AppState, DraftsTab, FocusPane},
};

/// Renders the bottom help bar, adapting spacing and optional items to `area.width`.
pub(super) fn render_help_bar(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let entries = help_bar_entries(state);
    let drop_keys = help_bar_drop_priority(state);
    let drop_refs: Vec<&str> = drop_keys.iter().map(String::as_str).collect();
    let bindings: Vec<(&str, &str)> = entries
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let line = build_responsive_help_bar(&bindings, area.width, &drop_refs, &state.theme);
    frame.render_widget(Paragraph::new(line), area);
}

fn help_bar_drop_priority(state: &AppState) -> Vec<String> {
    let km = &state.keymap;
    let mut keys: Vec<String> = [
        km.composer
            .primary_key(ChatComposerAction::ToggleMarkdownPreview),
        km.composer.primary_key(ChatComposerAction::MessagePriority),
        km.composer.primary_key(ChatComposerAction::ScheduleMessage),
        km.common.global.primary_key(CommonGlobalAction::FocusNext),
        km.common.global.primary_key(CommonGlobalAction::Quit),
        km.global.primary_key(ChatGlobalAction::Search),
        km.global.primary_key(ChatGlobalAction::QuickSwitcher),
    ]
    .into_iter()
    .flatten()
    .collect();
    if state.focus == FocusPane::Sidebar {
        keys.extend(sidebar_drop_priority(km));
    } else if matches!(state.focus, FocusPane::Messages | FocusPane::ThreadMessages) {
        keys.extend(message_drop_priority(km));
    }
    keys
}

fn help_bar_entries(state: &AppState) -> Vec<(String, String)> {
    if state.focus == FocusPane::Sidebar && state.sidebar_move.is_some() {
        return sidebar_move_help_entries(state);
    }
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
    push_key(
        &mut items,
        km.composer
            .primary_key(ChatComposerAction::ToggleMarkdownPreview),
        "help.preview",
    );
    if !in_thread {
        push_key(
            &mut items,
            km.composer.primary_key(ChatComposerAction::MessagePriority),
            "help.priority",
        );
    }
    if in_thread {
        push_key(
            &mut items,
            km.common.global.primary_key(CommonGlobalAction::Dismiss),
            "help.close",
        );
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

fn push_key(items: &mut Vec<(String, String)>, key: Option<String>, i18n_key: &str) {
    if let Some(key) = key {
        items.push((key, t!(i18n_key).into_owned()));
    }
}

/// Renders a modal footer help bar, dropping intermediate hints before the trailing cancel
/// cue on narrow widths, and records the active cancel cue's hit-rect in `modal_cancel_btn`.
pub(crate) fn render_modal_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    bindings: &[(&str, &str)],
    state: &AppState,
) {
    let max_width = usize::from(area.width);
    let mut fitted = bindings.to_vec();
    let mut line = build_help_bar_line(&fitted, &state.theme);
    while fitted.len() > 1 && line.width() > max_width {
        fitted.remove(fitted.len() - 2);
        line = build_help_bar_line(&fitted, &state.theme);
    }
    let common = &state.keymap.common;
    let rect = modal_cancel_key(common)
        .as_deref()
        .and_then(|key| modal_footer_cancel_rect(area, &fitted, key))
        .or_else(|| {
            modal_filterable_cancel_key(common)
                .as_deref()
                .and_then(|key| modal_footer_cancel_rect(area, &fitted, key))
        });
    let mut regions = state.layout.get();
    regions.modal_cancel_btn = rect.unwrap_or_default();
    state.layout.set(regions);
    frame.render_widget(Paragraph::new(line), area);
}

fn modal_footer_cancel_rect(
    area: Rect,
    bindings: &[(&str, &str)],
    cancel_key: &str,
) -> Option<Rect> {
    modal_footer_key_rect(area, bindings, cancel_key).or_else(|| {
        let matched = bindings.iter().map(|&(k, _)| k).find(|&k| {
            k.strip_suffix(cancel_key)
                .is_some_and(|prefix| prefix.ends_with('/'))
        })?;
        modal_footer_key_rect(area, bindings, matched)
    })
}
