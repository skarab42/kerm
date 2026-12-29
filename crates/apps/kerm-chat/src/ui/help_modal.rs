//! Scrollable `/help` modal rendering keybindings and slash commands for `kerm-chat`.

mod commands;

use kerm_tui::{CommonGlobalAction, HelpModalLabels, HelpSection};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use self::commands::help_command_rows;
use crate::{
    keymap::{
        ChatComposerAction, ChatGlobalAction, ChatKeymap, ChatMessagesAction, ChatSidebarAction,
    },
    state::AppState,
    ui::help_bar::pair_key,
};

/// Renders the centered `/help` modal with dynamic keymap bindings and slash commands.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
    let (keys_h, cmds_h) = (
        t!("help_modal.keys_section"),
        t!("help_modal.commands_section"),
    );
    let (title, scroll, close) = (
        t!("help_modal.title"),
        t!("help.scroll"),
        t!("help_modal.close"),
    );
    let sections = [
        HelpSection {
            heading: &keys_h,
            rows: help_keybinding_rows(&state.keymap),
        },
        HelpSection {
            heading: &cmds_h,
            rows: help_command_rows(),
        },
    ];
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
        (&state.theme, &state.keymap.common),
    );
    let mut regions = state.layout.get();
    regions.overlay_modal = layout.modal;
    regions.overlay_max_scroll = layout.max_scroll;
    regions.modal_cancel_btn = layout.cancel_btn.unwrap_or_default();
    state.layout.set(regions);
}

fn help_keybinding_rows(km: &ChatKeymap) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    push_help_group_sep(
        &mut rows,
        &help_switcher_key_parts(km),
        "·",
        "help_modal.key_switcher",
    );
    push_help_group_sep(
        &mut rows,
        &help_sidebar_category_key_parts(km),
        "·",
        "help_modal.key_sidebar_categories",
    );
    push_help_group_sep(
        &mut rows,
        &help_focus_key_parts(km),
        " · ",
        "help_modal.key_focus",
    );
    push_help_group_sep(
        &mut rows,
        &help_direct_focus_key_parts(km),
        "·",
        "help_modal.key_direct_focus",
    );
    push_help_group_sep(
        &mut rows,
        &help_composer_format_key_parts(km),
        "·",
        "help_modal.key_composer_format",
    );
    push_help_group_sep(
        &mut rows,
        &help_message_key_parts(km),
        " · ",
        "help_modal.key_messages",
    );
    push_help_group_sep(
        &mut rows,
        &help_post_actions_key_parts(km),
        "·",
        "help_modal.key_post_actions",
    );
    rows
}

fn help_post_actions_key_parts(km: &ChatKeymap) -> [Option<String>; 3] {
    [
        help_post_extra_keys(km),
        km.global.primary_key(ChatGlobalAction::OpenDmPicker),
        join_slash(&[
            km.global.primary_key(ChatGlobalAction::ToggleHelp),
            km.messages
                .primary_key(ChatMessagesAction::OpenHelp)
                .or_else(|| km.sidebar.primary_key(ChatSidebarAction::OpenHelp)),
        ]),
    ]
}

fn help_composer_format_key_parts(km: &ChatKeymap) -> [Option<String>; 2] {
    [
        compact_prefixed_keys(
            &[
                km.composer.primary_key(ChatComposerAction::FormatBold),
                km.composer.primary_key(ChatComposerAction::FormatItalic),
            ],
            "Ctrl+",
        ),
        compact_prefixed_keys(
            &[
                km.composer.primary_key(ChatComposerAction::FormatLink),
                km.composer.primary_key(ChatComposerAction::FormatCode),
                km.composer
                    .primary_key(ChatComposerAction::ToggleMarkdownPreview),
            ],
            "Ctrl+Alt+",
        ),
    ]
}

fn compact_prefixed_keys(keys: &[Option<String>], prefix: &str) -> Option<String> {
    let present: Vec<&str> = keys.iter().flatten().map(String::as_str).collect();
    if present.is_empty() {
        return None;
    }
    if present.len() >= 2 && present.iter().all(|k| k.starts_with(prefix)) {
        let suffixes: Vec<&str> = present
            .iter()
            .filter_map(|k| k.strip_prefix(prefix))
            .collect();
        return Some(format!("{prefix}{}", suffixes.join("/")));
    }
    Some(present.join("/"))
}

fn help_direct_focus_key_parts(km: &ChatKeymap) -> [Option<String>; 3] {
    [
        join_sep(
            &[
                join_slash(&[
                    km.common.global.primary_key(CommonGlobalAction::FocusNext),
                    direct_focus_keys(km),
                ]),
                km.messages
                    .primary_key(ChatMessagesAction::FocusComposer)
                    .or_else(|| km.sidebar.primary_key(ChatSidebarAction::FocusComposer)),
            ],
            " · ",
        ),
        join_slash(&[
            pair_key(
                km.composer.primary_key(ChatComposerAction::ScheduleMessage),
                km.composer.primary_key(ChatComposerAction::MessagePriority),
            ),
            km.global.primary_key(ChatGlobalAction::ToggleChannelInfo),
        ]),
        pair_key(
            km.messages.primary_key(ChatMessagesAction::ScrollLeft),
            km.messages.primary_key(ChatMessagesAction::ScrollRight),
        ),
    ]
}

fn help_switcher_key_parts(km: &ChatKeymap) -> [Option<String>; 3] {
    [
        km.global.primary_key(ChatGlobalAction::QuickSwitcher),
        join_slash(&[
            km.global.primary_key(ChatGlobalAction::Search),
            km.global.primary_key(ChatGlobalAction::OpenMentions),
        ]),
        join_slash(&[
            km.global.primary_key(ChatGlobalAction::OpenThreads),
            km.global.primary_key(ChatGlobalAction::OpenDrafts),
            km.global.primary_key(ChatGlobalAction::OpenPinned),
        ]),
    ]
}

fn help_sidebar_category_key_parts(km: &ChatKeymap) -> [Option<String>; 5] {
    [
        join_slash(&[
            km.sidebar.primary_key(ChatSidebarAction::OpenActions),
            km.sidebar.primary_key(ChatSidebarAction::Mute),
            km.sidebar
                .primary_key(ChatSidebarAction::ChannelNotifications),
        ]),
        join_slash(&[
            km.sidebar.primary_key(ChatSidebarAction::Favorite),
            km.sidebar.primary_key(ChatSidebarAction::MoveChannel),
            km.sidebar.primary_key(ChatSidebarAction::CloseConversation),
        ]),
        join_slash(&[
            km.sidebar.primary_key(ChatSidebarAction::CreateCategory),
            km.sidebar.primary_key(ChatSidebarAction::RenameCategory),
            km.sidebar.primary_key(ChatSidebarAction::DeleteCategory),
        ]),
        join_slash(&[
            km.sidebar.primary_key(ChatSidebarAction::SortCategory),
            km.sidebar.primary_key(ChatSidebarAction::MarkCategoryRead),
            km.sidebar
                .primary_key(ChatSidebarAction::ToggleUnreadsSection),
        ]),
        pair_key(
            km.sidebar.primary_key(ChatSidebarAction::ReorderCategoryUp),
            km.sidebar
                .primary_key(ChatSidebarAction::ReorderCategoryDown),
        ),
    ]
}

fn help_focus_key_parts(km: &ChatKeymap) -> [Option<String>; 4] {
    [
        pair_key(
            km.global.primary_key(ChatGlobalAction::PrevChannel),
            km.global.primary_key(ChatGlobalAction::NextChannel),
        ),
        pair_key(
            km.global.primary_key(ChatGlobalAction::PrevUnreadChannel),
            km.global.primary_key(ChatGlobalAction::NextUnreadChannel),
        ),
        km.global.primary_key(ChatGlobalAction::ToggleUnreadFilter),
        km.global.primary_key(ChatGlobalAction::MarkAllRead),
    ]
}

fn help_message_key_parts(km: &ChatKeymap) -> [Option<String>; 2] {
    [
        join_slash(&[
            km.messages.primary_key(ChatMessagesAction::Confirm),
            km.messages.primary_key(ChatMessagesAction::OpenThread),
        ]),
        join_slash(&[
            km.messages.primary_key(ChatMessagesAction::Edit),
            km.messages.primary_key(ChatMessagesAction::EditHistory),
            km.messages.primary_key(ChatMessagesAction::Delete),
            km.messages.primary_key(ChatMessagesAction::React),
            km.messages.primary_key(ChatMessagesAction::Copy),
            km.messages.primary_key(ChatMessagesAction::Bookmark),
            km.messages.primary_key(ChatMessagesAction::PinPost),
            km.messages.primary_key(ChatMessagesAction::Remind),
            km.messages.primary_key(ChatMessagesAction::AcknowledgePost),
            km.messages
                .primary_key(ChatMessagesAction::ViewAcknowledgements),
        ]),
    ]
}

fn help_post_extra_keys(km: &ChatKeymap) -> Option<String> {
    join_slash(&[
        km.messages.primary_key(ChatMessagesAction::ForwardPost),
        km.messages.primary_key(ChatMessagesAction::MoveThread),
        km.messages.primary_key(ChatMessagesAction::JumpPermalink),
        km.messages.primary_key(ChatMessagesAction::MarkUnread),
        km.messages.primary_key(ChatMessagesAction::CopyPermalink),
        km.messages.primary_key(ChatMessagesAction::CopyPostId),
        km.messages
            .primary_key(ChatMessagesAction::ToggleTranscript),
    ])
}

fn direct_focus_keys(km: &ChatKeymap) -> Option<String> {
    let keys = [
        km.global.primary_key(ChatGlobalAction::FocusSidebar),
        km.global.primary_key(ChatGlobalAction::FocusMessages),
        km.global.primary_key(ChatGlobalAction::FocusComposer),
        km.global.primary_key(ChatGlobalAction::FocusThreadMessages),
        km.global.primary_key(ChatGlobalAction::FocusThreadComposer),
    ];
    if keys
        .iter()
        .zip(["Alt+1", "Alt+2", "Alt+3", "Alt+4", "Alt+5"])
        .all(|(k, expected)| k.as_deref() == Some(expected))
    {
        return Some("Alt+1..5".to_owned());
    }
    join_slash(&keys)
}

fn push_help_group_sep(
    rows: &mut Vec<(String, String)>,
    parts: &[Option<String>],
    sep: &str,
    i18n_key: &str,
) {
    if let Some(left) = join_sep(parts, sep) {
        rows.push((left, t!(i18n_key).into_owned()));
    }
}

fn join_slash(parts: &[Option<String>]) -> Option<String> {
    join_sep(parts, "/")
}

fn join_sep(parts: &[Option<String>], sep: &str) -> Option<String> {
    let joined: Vec<&str> = parts.iter().flatten().map(String::as_str).collect();
    (!joined.is_empty()).then(|| joined.join(sep))
}
