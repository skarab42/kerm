//! Scrollable `/help` modal rendering keybindings and slash commands for `kerm-chat`.

use kerm_tui::{CommonGlobalAction, HelpModalLabels, HelpSection};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use crate::{
    command::command_specs,
    keymap::{
        ChatComposerAction, ChatGlobalAction, ChatKeymap, ChatMessagesAction, ChatSidebarAction,
    },
    state::AppState,
    ui::help_bar::pair_key,
};

const HELP_CMD_OVERRIDES: &[(&str, &str, Option<&str>)] = &[
    (
        "join",
        "/join|/browse|/ws|/fav|/category|/unreads",
        Some("help_modal.cmd_join_ws"),
    ),
    (
        "channel",
        "/channel|/rename|/archive|/privacy",
        Some("help_modal.cmd_channel_manage"),
    ),
    (
        "msg",
        "/msg|/close|/me|/meet",
        Some("help_modal.cmd_msg_me"),
    ),
    (
        "mute",
        "/mute | /unmute | /pin | /pins",
        Some("help_modal.cmd_mute_pin"),
    ),
    (
        "search",
        "/search|/mentions|/saved|/reminders",
        Some("help_modal.cmd_search_saved"),
    ),
    (
        "drafts",
        "/drafts | /schedule | /attach",
        Some("help_modal.cmd_drafts_schedule"),
    ),
    (
        "theme",
        "/status | /theme | /keymap",
        Some("help_modal.cmd_theme_keymap"),
    ),
    (
        "mouse",
        "/mouse | /notify | /update",
        Some("help_modal.cmd_mouse_notify"),
    ),
    (
        "help",
        "/clear | /help | /?",
        Some("help_modal.cmd_clear_help"),
    ),
    (
        "logout",
        "/logout | /quit | /q",
        Some("help_modal.cmd_logout_quit"),
    ),
];

/// Renders the centered `/help` modal with dynamic keymap bindings and slash commands.
pub(super) fn render(frame: &mut Frame<'_>, area: Rect, state: &AppState) {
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
    push_help_group(&mut rows, &help_focus_key_parts(km), "help_modal.key_focus");
    push_help_group(
        &mut rows,
        &help_direct_focus_key_parts(km),
        "help_modal.key_direct_focus",
    );
    push_help_group(
        &mut rows,
        &help_message_key_parts(km),
        "help_modal.key_messages",
    );
    push_help_group_sep(
        &mut rows,
        &[
            help_post_extra_keys(km),
            km.global.primary_key(ChatGlobalAction::OpenDmPicker),
            join_slash(&[
                km.global.primary_key(ChatGlobalAction::ToggleHelp),
                km.messages
                    .primary_key(ChatMessagesAction::OpenHelp)
                    .or_else(|| km.sidebar.primary_key(ChatSidebarAction::OpenHelp)),
            ]),
        ],
        "·",
        "help_modal.key_post_actions",
    );
    rows
}

fn help_direct_focus_key_parts(km: &ChatKeymap) -> [Option<String>; 4] {
    [
        join_slash(&[
            km.common.global.primary_key(CommonGlobalAction::FocusNext),
            direct_focus_keys(km),
        ]),
        km.messages
            .primary_key(ChatMessagesAction::FocusComposer)
            .or_else(|| km.sidebar.primary_key(ChatSidebarAction::FocusComposer)),
        km.composer.primary_key(ChatComposerAction::ScheduleMessage),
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
            km.messages.primary_key(ChatMessagesAction::Delete),
            km.messages.primary_key(ChatMessagesAction::React),
            km.messages.primary_key(ChatMessagesAction::Copy),
            km.messages.primary_key(ChatMessagesAction::Bookmark),
            km.messages.primary_key(ChatMessagesAction::PinPost),
            km.messages.primary_key(ChatMessagesAction::Remind),
        ]),
    ]
}

fn help_post_extra_keys(km: &ChatKeymap) -> Option<String> {
    join_slash(&[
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

fn push_help_group(rows: &mut Vec<(String, String)>, parts: &[Option<String>], i18n_key: &str) {
    push_help_group_sep(rows, parts, " · ", i18n_key);
}

fn push_help_group_sep(
    rows: &mut Vec<(String, String)>,
    parts: &[Option<String>],
    sep: &str,
    i18n_key: &str,
) {
    let joined: Vec<&str> = parts.iter().flatten().map(String::as_str).collect();
    if !joined.is_empty() {
        rows.push((joined.join(sep), t!(i18n_key).into_owned()));
    }
}

fn join_slash(parts: &[Option<String>]) -> Option<String> {
    let joined: Vec<&str> = parts.iter().flatten().map(String::as_str).collect();
    (!joined.is_empty()).then(|| joined.join("/"))
}

fn help_command_rows() -> Vec<(String, String)> {
    command_specs()
        .iter()
        .filter(|spec| {
            !matches!(
                spec.name,
                "browse"
                    | "rename"
                    | "header"
                    | "purpose"
                    | "archive"
                    | "unarchive"
                    | "privacy"
                    | "ws"
                    | "status"
                    | "close"
                    | "me"
                    | "meet"
                    | "unmute"
                    | "fav"
                    | "category"
                    | "unreads"
                    | "mentions"
                    | "saved"
                    | "pin"
                    | "pins"
                    | "reminders"
                    | "threads"
                    | "schedule"
                    | "attach"
                    | "notify"
                    | "keymap"
                    | "update"
                    | "clear"
                    | "quit"
            )
        })
        .map(|spec| {
            if let Some(&(_, usage, desc_key)) = HELP_CMD_OVERRIDES
                .iter()
                .find(|&&(name, _, _)| name == spec.name)
            {
                (
                    usage.to_owned(),
                    t!(desc_key.unwrap_or(spec.description_key)).into_owned(),
                )
            } else {
                (spec.usage.to_owned(), t!(spec.description_key).into_owned())
            }
        })
        .collect()
}
