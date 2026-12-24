//! Built-in `kerm-chat` preset binding matrices (`default`, `vim`, `vscode`) and inheritance helpers.

use std::collections::BTreeMap;

use kerm_tui::{
    CommonComposerAction, CommonNavAction, Keymap, KeymapPreset,
    keymap::{common_composer_defaults, common_nav_defaults},
};

use super::{
    ChatComposerAction, ChatGlobalAction, ChatMessagesAction, ChatModalAction, ChatSidebarAction,
};

const GLOBAL_SHARED: &[(ChatGlobalAction, &[&str])] = &[
    (ChatGlobalAction::OpenDmPicker, &["Ctrl+Shift+K"]),
    (ChatGlobalAction::Search, &["Ctrl+F"]),
    (ChatGlobalAction::OpenThreads, &["Ctrl+T"]),
    (ChatGlobalAction::OpenDrafts, &["Alt+d"]),
    (ChatGlobalAction::OpenPinned, &["Alt+p"]),
    (ChatGlobalAction::ToggleUnreadFilter, &["Ctrl+Shift+U"]),
    (ChatGlobalAction::MarkAllRead, &["Alt+Esc"]),
    (ChatGlobalAction::FocusSidebar, &["Alt+1"]),
    (ChatGlobalAction::FocusMessages, &["Alt+2"]),
    (ChatGlobalAction::FocusComposer, &["Alt+3"]),
    (ChatGlobalAction::FocusThreadMessages, &["Alt+4"]),
    (ChatGlobalAction::FocusThreadComposer, &["Alt+5"]),
];

pub(super) fn build_global_defaults(preset: KeymapPreset) -> Keymap<ChatGlobalAction> {
    let mut entries = GLOBAL_SHARED.to_vec();
    match preset {
        KeymapPreset::Default => entries.extend_from_slice(&[
            (ChatGlobalAction::QuickSwitcher, &["Ctrl+K"]),
            (ChatGlobalAction::ToggleHelp, &["Ctrl+/", "F1"]),
            (ChatGlobalAction::PrevChannel, &["Alt+Up"]),
            (ChatGlobalAction::NextChannel, &["Alt+Down"]),
            (ChatGlobalAction::PrevUnreadChannel, &["Alt+Shift+Up"]),
            (ChatGlobalAction::NextUnreadChannel, &["Alt+Shift+Down"]),
        ]),
        KeymapPreset::Vim => entries.extend_from_slice(&[
            (ChatGlobalAction::QuickSwitcher, &["Ctrl+K"]),
            (ChatGlobalAction::ToggleHelp, &["Ctrl+/", "F1"]),
            (ChatGlobalAction::PrevChannel, &["Alt+k", "Alt+Up"]),
            (ChatGlobalAction::NextChannel, &["Alt+j", "Alt+Down"]),
            (
                ChatGlobalAction::PrevUnreadChannel,
                &["Alt+K", "Alt+Shift+Up"],
            ),
            (
                ChatGlobalAction::NextUnreadChannel,
                &["Alt+J", "Alt+Shift+Down"],
            ),
        ]),
        KeymapPreset::Vscode => entries.extend_from_slice(&[
            (ChatGlobalAction::QuickSwitcher, &["Ctrl+P", "Ctrl+K"]),
            (ChatGlobalAction::ToggleHelp, &["F1", "Ctrl+/"]),
            (ChatGlobalAction::PrevChannel, &["Alt+Up"]),
            (ChatGlobalAction::NextChannel, &["Alt+Down"]),
            (ChatGlobalAction::PrevUnreadChannel, &["Alt+Shift+Up"]),
            (ChatGlobalAction::NextUnreadChannel, &["Alt+Shift+Down"]),
        ]),
    }
    Keymap::from_defaults(&entries)
}

pub(super) fn build_sidebar_defaults(preset: KeymapPreset) -> Keymap<ChatSidebarAction> {
    let mut entries = inherit_defaults(common_nav_defaults(preset), nav_to_sidebar);
    let extra: &[(ChatSidebarAction, &[&str])] = match preset {
        KeymapPreset::Default => &[
            (ChatSidebarAction::ToggleSection, &["Space"]),
            (ChatSidebarAction::Mute, &["m"]),
            (ChatSidebarAction::ChannelNotifications, &["n"]),
            (ChatSidebarAction::Favorite, &["f"]),
            (ChatSidebarAction::MoveChannel, &["M"]),
            (ChatSidebarAction::ReorderCategoryUp, &["Shift+Up"]),
            (ChatSidebarAction::ReorderCategoryDown, &["Shift+Down"]),
            (ChatSidebarAction::CreateCategory, &["c"]),
            (ChatSidebarAction::RenameCategory, &["r"]),
            (ChatSidebarAction::DeleteCategory, &["d", "Delete"]),
            (ChatSidebarAction::SearchLocal, &[]),
        ],
        KeymapPreset::Vscode => &[
            (ChatSidebarAction::ToggleSection, &["Space"]),
            (ChatSidebarAction::Mute, &["m"]),
            (ChatSidebarAction::ChannelNotifications, &["n"]),
            (ChatSidebarAction::Favorite, &["f"]),
            (ChatSidebarAction::MoveChannel, &["M"]),
            (ChatSidebarAction::ReorderCategoryUp, &["Shift+Up"]),
            (ChatSidebarAction::ReorderCategoryDown, &["Shift+Down"]),
            (ChatSidebarAction::CreateCategory, &["c"]),
            (ChatSidebarAction::RenameCategory, &["F2", "r"]),
            (ChatSidebarAction::DeleteCategory, &["Delete", "d"]),
            (ChatSidebarAction::SearchLocal, &[]),
        ],
        KeymapPreset::Vim => &[
            (ChatSidebarAction::ToggleSection, &["Space", "z a"]),
            (ChatSidebarAction::Mute, &["m"]),
            (ChatSidebarAction::ChannelNotifications, &["n"]),
            (ChatSidebarAction::Favorite, &["f"]),
            (ChatSidebarAction::MoveChannel, &["M"]),
            (ChatSidebarAction::ReorderCategoryUp, &["K", "Shift+Up"]),
            (ChatSidebarAction::ReorderCategoryDown, &["J", "Shift+Down"]),
            (ChatSidebarAction::CreateCategory, &["c"]),
            (ChatSidebarAction::RenameCategory, &["r"]),
            (ChatSidebarAction::DeleteCategory, &["d", "Delete"]),
            (ChatSidebarAction::SearchLocal, &["/"]),
        ],
    };
    entries.extend_from_slice(extra);
    entries.push((ChatSidebarAction::FocusComposer, &["i"]));
    entries.push((ChatSidebarAction::OpenHelp, &["?"]));
    Keymap::from_defaults(&entries)
}

const MESSAGES_SHARED: &[(ChatMessagesAction, &[&str])] = &[
    (ChatMessagesAction::OpenThread, &["t"]),
    (ChatMessagesAction::React, &["r"]),
    (ChatMessagesAction::Bookmark, &["b"]),
    (ChatMessagesAction::PinPost, &["P"]),
    (ChatMessagesAction::Remind, &["m"]),
    (ChatMessagesAction::MarkUnread, &["U"]),
    (ChatMessagesAction::CopyPermalink, &["K"]),
    (ChatMessagesAction::CopyPostId, &["I"]),
    (ChatMessagesAction::PreviewMedia, &["v"]),
    (ChatMessagesAction::OpenMedia, &["o"]),
    (ChatMessagesAction::SaveMedia, &["s"]),
    (ChatMessagesAction::ToggleTranscript, &["Space"]),
    (ChatMessagesAction::FocusComposer, &["i"]),
    (ChatMessagesAction::OpenHelp, &["?"]),
];

pub(super) fn build_messages_defaults(preset: KeymapPreset) -> Keymap<ChatMessagesAction> {
    let mut entries = inherit_defaults(common_nav_defaults(preset), nav_to_messages);
    entries.extend_from_slice(MESSAGES_SHARED);
    let variant: &[(ChatMessagesAction, &[&str])] = match preset {
        KeymapPreset::Default => &[
            (ChatMessagesAction::ScrollLeft, &["Shift+Left", "H"]),
            (ChatMessagesAction::ScrollRight, &["Shift+Right", "L"]),
            (ChatMessagesAction::JumpPermalink, &["g"]),
            (ChatMessagesAction::Edit, &["e"]),
            (ChatMessagesAction::Delete, &["d"]),
            (ChatMessagesAction::Copy, &["y"]),
            (ChatMessagesAction::SearchLocal, &[]),
        ],
        KeymapPreset::Vim => &[
            (ChatMessagesAction::ScrollLeft, &["H", "Shift+Left"]),
            (ChatMessagesAction::ScrollRight, &["L", "Shift+Right"]),
            (ChatMessagesAction::JumpPermalink, &["g f"]),
            (ChatMessagesAction::Edit, &["e"]),
            (ChatMessagesAction::Delete, &["d"]),
            (ChatMessagesAction::Copy, &["y"]),
            (ChatMessagesAction::SearchLocal, &["/"]),
        ],
        KeymapPreset::Vscode => &[
            (ChatMessagesAction::ScrollLeft, &["Shift+Left"]),
            (ChatMessagesAction::ScrollRight, &["Shift+Right"]),
            (ChatMessagesAction::JumpPermalink, &["g"]),
            (ChatMessagesAction::Edit, &["F2", "e"]),
            (ChatMessagesAction::Delete, &["Delete", "d"]),
            (ChatMessagesAction::Copy, &["Ctrl+Shift+C", "y"]),
            (ChatMessagesAction::SearchLocal, &[]),
        ],
    };
    entries.extend_from_slice(variant);
    Keymap::from_defaults(&entries)
}

pub(super) fn build_composer_defaults(preset: KeymapPreset) -> Keymap<ChatComposerAction> {
    let mut entries = inherit_defaults(common_composer_defaults(preset), |a| {
        Some(common_to_chat_composer(a))
    });
    entries.extend_from_slice(&[
        (ChatComposerAction::EditLastPost, &["Ctrl+E"]),
        (ChatComposerAction::PasteAttachment, &["Ctrl+V"]),
        (ChatComposerAction::ScheduleMessage, &["Alt+s"]),
    ]);
    Keymap::from_defaults(&entries)
}

pub(super) const fn chat_modals_defaults() -> &'static [(ChatModalAction, &'static [&'static str])]
{
    &[
        (ChatModalAction::ClearCustomStatus, &["x", "Delete"]),
        (ChatModalAction::UnsavePost, &["Ctrl+D"]),
    ]
}

fn inherit_defaults<S: Copy, D>(
    source: &'static [(S, &'static [&'static str])],
    convert: impl Fn(S) -> Option<D>,
) -> Vec<(D, &'static [&'static str])> {
    source
        .iter()
        .filter_map(|&(action, specs)| Some((convert(action)?, specs)))
        .collect()
}

pub(super) fn map_overrides<S: Copy, D: Ord>(
    source: &BTreeMap<S, Vec<String>>,
    convert: impl Fn(S) -> Option<D>,
) -> BTreeMap<D, Vec<String>> {
    source
        .iter()
        .filter_map(|(&action, specs)| Some((convert(action)?, specs.clone())))
        .collect()
}

pub(super) const fn nav_to_sidebar(action: CommonNavAction) -> Option<ChatSidebarAction> {
    match action {
        CommonNavAction::MoveUp => Some(ChatSidebarAction::MoveUp),
        CommonNavAction::MoveDown => Some(ChatSidebarAction::MoveDown),
        CommonNavAction::MoveLeft => Some(ChatSidebarAction::MoveLeft),
        CommonNavAction::MoveRight => Some(ChatSidebarAction::MoveRight),
        CommonNavAction::JumpTop => Some(ChatSidebarAction::JumpTop),
        CommonNavAction::JumpBottom => Some(ChatSidebarAction::JumpBottom),
        CommonNavAction::Confirm => Some(ChatSidebarAction::Confirm),
        CommonNavAction::PageUp
        | CommonNavAction::PageDown
        | CommonNavAction::HalfPageUp
        | CommonNavAction::HalfPageDown
        | CommonNavAction::Cancel => None,
    }
}

pub(super) const fn nav_to_messages(action: CommonNavAction) -> Option<ChatMessagesAction> {
    match action {
        CommonNavAction::MoveUp => Some(ChatMessagesAction::MoveUp),
        CommonNavAction::MoveDown => Some(ChatMessagesAction::MoveDown),
        CommonNavAction::MoveLeft => Some(ChatMessagesAction::MoveLeft),
        CommonNavAction::MoveRight => Some(ChatMessagesAction::MoveRight),
        CommonNavAction::PageUp => Some(ChatMessagesAction::PageUp),
        CommonNavAction::PageDown => Some(ChatMessagesAction::PageDown),
        CommonNavAction::HalfPageUp => Some(ChatMessagesAction::HalfPageUp),
        CommonNavAction::HalfPageDown => Some(ChatMessagesAction::HalfPageDown),
        CommonNavAction::JumpTop => Some(ChatMessagesAction::JumpTop),
        CommonNavAction::JumpBottom => Some(ChatMessagesAction::JumpBottom),
        CommonNavAction::Confirm => Some(ChatMessagesAction::Confirm),
        CommonNavAction::Cancel => None,
    }
}

pub(super) const fn common_to_chat_composer(action: CommonComposerAction) -> ChatComposerAction {
    match action {
        CommonComposerAction::Send => ChatComposerAction::Send,
        CommonComposerAction::Newline => ChatComposerAction::Newline,
        CommonComposerAction::ClearInput => ChatComposerAction::ClearInput,
        CommonComposerAction::HistoryPrev => ChatComposerAction::HistoryPrev,
        CommonComposerAction::HistoryNext => ChatComposerAction::HistoryNext,
    }
}
