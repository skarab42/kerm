//! Built-in `kerm-chat` preset binding matrices (`default`, `vim`) and inheritance helpers.

use std::collections::BTreeMap;

use kerm_tui::{
    CommonComposerAction, CommonNavAction, Keymap, KeymapPreset,
    keymap::{common_composer_defaults, common_nav_defaults},
};

use super::{
    ChatChannelInfoAction, ChatComposerAction, ChatDraftsAction, ChatEditHistoryAction,
    ChatGlobalAction, ChatMessagesAction, ChatModalAction, ChatPinnedAction, ChatRemindersAction,
    ChatSidebarAction, ChatThreadsAction,
};

const GLOBAL_SHARED: &[(ChatGlobalAction, &[&str])] = &[
    (ChatGlobalAction::QuickSwitcher, &["Ctrl+K"]),
    (ChatGlobalAction::ToggleHelp, &["Ctrl+/", "F1"]),
    (ChatGlobalAction::OpenDmPicker, &["Ctrl+Shift+K"]),
    (ChatGlobalAction::Search, &["Ctrl+F"]),
    (ChatGlobalAction::OpenMentions, &["Ctrl+Shift+M"]),
    (ChatGlobalAction::OpenThreads, &["Ctrl+T"]),
    (ChatGlobalAction::OpenDrafts, &["Alt+d"]),
    (ChatGlobalAction::OpenPinned, &["Alt+p"]),
    (
        ChatGlobalAction::ToggleChannelInfo,
        &["Ctrl+Alt+I", "Alt+i"],
    ),
    (ChatGlobalAction::ToggleUnreadFilter, &["Ctrl+Shift+U"]),
    (ChatGlobalAction::MarkAllRead, &["Alt+Esc"]),
    (ChatGlobalAction::FocusSidebar, &["Alt+1"]),
    (ChatGlobalAction::FocusMessages, &["Alt+2"]),
    (ChatGlobalAction::FocusComposer, &["Alt+3", "Ctrl+Shift+L"]),
    (ChatGlobalAction::FocusThreadMessages, &["Alt+4"]),
    (ChatGlobalAction::FocusThreadComposer, &["Alt+5"]),
];

pub(super) fn build_global_defaults(preset: KeymapPreset) -> Keymap<ChatGlobalAction> {
    let mut entries = GLOBAL_SHARED.to_vec();
    match preset {
        KeymapPreset::Default => entries.extend_from_slice(&[
            (ChatGlobalAction::PrevChannel, &["Alt+Up"]),
            (ChatGlobalAction::NextChannel, &["Alt+Down"]),
            (ChatGlobalAction::PrevUnreadChannel, &["Alt+Shift+Up"]),
            (ChatGlobalAction::NextUnreadChannel, &["Alt+Shift+Down"]),
        ]),
        KeymapPreset::Vim => entries.extend_from_slice(&[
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
    }
    Keymap::from_defaults(&entries)
}

const SIDEBAR_SHARED: &[(ChatSidebarAction, &[&str])] = &[
    (ChatSidebarAction::Mute, &["m"]),
    (ChatSidebarAction::ChannelNotifications, &["n"]),
    (ChatSidebarAction::CloseConversation, &["x"]),
    (ChatSidebarAction::Favorite, &["f"]),
    (ChatSidebarAction::MoveChannel, &["M"]),
    (ChatSidebarAction::CreateCategory, &["c"]),
    (ChatSidebarAction::RenameCategory, &["r"]),
    (ChatSidebarAction::DeleteCategory, &["d", "Delete"]),
    (ChatSidebarAction::SortCategory, &["s"]),
    (ChatSidebarAction::MarkCategoryRead, &["R"]),
    (ChatSidebarAction::ToggleUnreadsSection, &["u"]),
    (ChatSidebarAction::OpenActions, &["a"]),
    (ChatSidebarAction::FocusComposer, &["i"]),
    (ChatSidebarAction::OpenHelp, &["?"]),
];

const SIDEBAR_DEFAULT: &[(ChatSidebarAction, &[&str])] = &[
    (ChatSidebarAction::ToggleSection, &["Space"]),
    (ChatSidebarAction::ReorderCategoryUp, &["Shift+Up"]),
    (ChatSidebarAction::ReorderCategoryDown, &["Shift+Down"]),
    (ChatSidebarAction::SearchLocal, &[]),
];

const SIDEBAR_VIM: &[(ChatSidebarAction, &[&str])] = &[
    (ChatSidebarAction::ToggleSection, &["Space", "z a"]),
    (ChatSidebarAction::ReorderCategoryUp, &["K", "Shift+Up"]),
    (ChatSidebarAction::ReorderCategoryDown, &["J", "Shift+Down"]),
    (ChatSidebarAction::SearchLocal, &["/"]),
];

const SIDEBAR_VARIANTS: [BindingList<ChatSidebarAction>; 2] = [SIDEBAR_DEFAULT, SIDEBAR_VIM];

pub(super) fn build_sidebar_defaults(preset: KeymapPreset) -> Keymap<ChatSidebarAction> {
    build_nav_pane_defaults(preset, nav_to_sidebar, SIDEBAR_SHARED, &SIDEBAR_VARIANTS)
}

const MESSAGES_SHARED: &[(ChatMessagesAction, &[&str])] = &[
    (ChatMessagesAction::OpenThread, &["t"]),
    (ChatMessagesAction::Edit, &["e"]),
    (ChatMessagesAction::Copy, &["y"]),
    (ChatMessagesAction::CopyCode, &["Y"]),
    (ChatMessagesAction::EditHistory, &["E"]),
    (ChatMessagesAction::Delete, &["d", "Delete"]),
    (ChatMessagesAction::React, &["r"]),
    (ChatMessagesAction::Bookmark, &["b"]),
    (ChatMessagesAction::PinPost, &["P"]),
    (ChatMessagesAction::AcknowledgePost, &["a"]),
    (ChatMessagesAction::ViewAcknowledgements, &["A"]),
    (ChatMessagesAction::Remind, &["m"]),
    (ChatMessagesAction::ForwardPost, &["F"]),
    (ChatMessagesAction::MoveThread, &["W"]),
    (ChatMessagesAction::MarkUnread, &["U"]),
    (ChatMessagesAction::CopyPermalink, &["K"]),
    (ChatMessagesAction::CopyPostId, &["I"]),
    (ChatMessagesAction::PreviewMedia, &["v"]),
    (ChatMessagesAction::OpenMedia, &["o"]),
    (ChatMessagesAction::SaveMedia, &["s"]),
    (ChatMessagesAction::ToggleTranscript, &["Space"]),
    (ChatMessagesAction::ViewInfoCard, &["C"]),
    (ChatMessagesAction::FocusComposer, &["i"]),
    (ChatMessagesAction::OpenHelp, &["?"]),
];

const MESSAGES_DEFAULT: &[(ChatMessagesAction, &[&str])] = &[
    (ChatMessagesAction::ScrollLeft, &["Shift+Left"]),
    (ChatMessagesAction::ScrollRight, &["Shift+Right"]),
    (ChatMessagesAction::JumpPermalink, &["g"]),
    (ChatMessagesAction::SearchLocal, &[]),
];

const MESSAGES_VIM: &[(ChatMessagesAction, &[&str])] = &[
    (ChatMessagesAction::ScrollLeft, &["H", "Shift+Left"]),
    (ChatMessagesAction::ScrollRight, &["L", "Shift+Right"]),
    (ChatMessagesAction::JumpPermalink, &["g f"]),
    (ChatMessagesAction::SearchLocal, &["/"]),
];

const MESSAGES_VARIANTS: [BindingList<ChatMessagesAction>; 2] = [MESSAGES_DEFAULT, MESSAGES_VIM];

pub(super) fn build_messages_defaults(preset: KeymapPreset) -> Keymap<ChatMessagesAction> {
    build_nav_pane_defaults(preset, nav_to_messages, MESSAGES_SHARED, &MESSAGES_VARIANTS)
}

const THREADS_SHARED: &[(ChatThreadsAction, &[&str])] = &[
    (ChatThreadsAction::OpenInChannel, &["o"]),
    (ChatThreadsAction::ToggleRead, &["m"]),
    (ChatThreadsAction::MarkAllRead, &["a"]),
    (ChatThreadsAction::Unfollow, &["f"]),
    (ChatThreadsAction::CopyPermalink, &["K"]),
    (ChatThreadsAction::FocusComposer, &["i"]),
    (ChatThreadsAction::OpenHelp, &["?"]),
];

const THREADS_VARIANTS: [BindingList<ChatThreadsAction>; 2] = [
    &[(ChatThreadsAction::SearchLocal, &[])],
    &[(ChatThreadsAction::SearchLocal, &["/"])],
];

pub(super) fn build_threads_defaults(preset: KeymapPreset) -> Keymap<ChatThreadsAction> {
    build_nav_pane_defaults(preset, nav_to_threads, THREADS_SHARED, &THREADS_VARIANTS)
}

const DRAFTS_SHARED: &[(ChatDraftsAction, &[&str])] = &[
    (ChatDraftsAction::Edit, &["e"]),
    (ChatDraftsAction::Reschedule, &["r"]),
    (ChatDraftsAction::SendNow, &["s"]),
    (ChatDraftsAction::Delete, &["d", "Delete"]),
    (ChatDraftsAction::Open, &["o"]),
    (ChatDraftsAction::OpenHelp, &["?"]),
];

const DRAFTS_VARIANTS: [BindingList<ChatDraftsAction>; 2] = [
    &[(ChatDraftsAction::SearchLocal, &[])],
    &[(ChatDraftsAction::SearchLocal, &["/"])],
];

pub(super) fn build_drafts_defaults(preset: KeymapPreset) -> Keymap<ChatDraftsAction> {
    build_nav_pane_defaults(preset, nav_to_drafts, DRAFTS_SHARED, &DRAFTS_VARIANTS)
}

type BindingList<A> = &'static [(A, &'static [&'static str])];

fn build_nav_pane_defaults<A: Copy + Eq + Ord + std::hash::Hash + std::fmt::Debug>(
    preset: KeymapPreset,
    convert: impl Fn(CommonNavAction) -> Option<A>,
    shared: BindingList<A>,
    variants: &[BindingList<A>; 2],
) -> Keymap<A> {
    let idx = match preset {
        KeymapPreset::Default => 0,
        KeymapPreset::Vim => 1,
    };
    let mut entries = inherit_defaults(common_nav_defaults(preset), convert);
    entries.extend_from_slice(shared);
    entries.extend_from_slice(variants[idx]);
    Keymap::from_defaults(&entries)
}

pub(super) fn build_composer_defaults(preset: KeymapPreset) -> Keymap<ChatComposerAction> {
    let mut entries = inherit_defaults(common_composer_defaults(preset), |a| {
        Some(common_to_chat_composer(a))
    });
    entries.extend_from_slice(&[
        (ChatComposerAction::EditLastPost, &["Ctrl+E"]),
        (ChatComposerAction::PasteAttachment, &["Ctrl+V"]),
        (
            ChatComposerAction::ScheduleMessage,
            &["Alt+Shift+S", "Alt+s"],
        ),
        (ChatComposerAction::MessagePriority, &["Alt+m"]),
        (ChatComposerAction::FormatBold, &["Ctrl+B"]),
        (ChatComposerAction::FormatItalic, &["Ctrl+I"]),
        (ChatComposerAction::FormatLink, &["Ctrl+Alt+K"]),
        (ChatComposerAction::FormatCode, &["Ctrl+Alt+C"]),
        (ChatComposerAction::FormatStrikethrough, &["Ctrl+Shift+X"]),
        (ChatComposerAction::FormatOrderedList, &["Alt+Shift+7"]),
        (ChatComposerAction::FormatUnorderedList, &["Alt+Shift+8"]),
        (ChatComposerAction::FormatBlockquote, &["Alt+Shift+9"]),
        (ChatComposerAction::ToggleMarkdownPreview, &["Ctrl+Alt+P"]),
    ]);
    Keymap::from_defaults(&entries)
}

pub(super) const CHAT_MODALS_DEFAULTS: &[(ChatModalAction, &[&str])] = &[
    (ChatModalAction::ClearCustomStatus, &["x", "Delete"]),
    (ChatModalAction::UnsavePost, &["Ctrl+D"]),
    (ChatModalAction::ToggleHideJoined, &["Ctrl+H"]),
    (ChatModalAction::FileOpen, &["Ctrl+O"]),
    (ChatModalAction::FileJumpToPost, &["Ctrl+G"]),
    (ChatModalAction::AckToggle, &["a"]),
];

pub(super) const fn chat_pinned_defaults(
    preset: KeymapPreset,
) -> &'static [(ChatPinnedAction, &'static [&'static str])] {
    match preset {
        KeymapPreset::Default => &[
            (ChatPinnedAction::Jump, &["g"]),
            (ChatPinnedAction::Unpin, &["P", "d", "Delete"]),
        ],
        KeymapPreset::Vim => &[
            (ChatPinnedAction::Jump, &[]),
            (ChatPinnedAction::Unpin, &["P", "d", "Delete"]),
        ],
    }
}

pub(super) const CHAT_REMINDERS_DEFAULTS: &[(ChatRemindersAction, &[&str])] = &[
    (ChatRemindersAction::Open, &["o"]),
    (ChatRemindersAction::Delete, &["d", "Delete"]),
];

pub(super) const CHAT_CHANNEL_INFO_DEFAULTS: &[(ChatChannelInfoAction, &[&str])] = &[
    (ChatChannelInfoAction::FileSave, &["s"]),
    (ChatChannelInfoAction::MembersFilter, &["/"]),
    (ChatChannelInfoAction::MembersAdd, &["a", "+"]),
    (ChatChannelInfoAction::MembersToggleAdmin, &["r"]),
    (ChatChannelInfoAction::MembersRemove, &["d", "Delete"]),
];

pub(super) const CHAT_EDIT_HISTORY_DEFAULTS: &[(ChatEditHistoryAction, &[&str])] = &[
    (ChatEditHistoryAction::ToggleDiff, &["d", "D"]),
    (ChatEditHistoryAction::Restore, &["r", "R"]),
];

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

macro_rules! define_basic_nav_converter {
    ($fn_name:ident, $target:ty) => {
        pub(super) const fn $fn_name(action: CommonNavAction) -> Option<$target> {
            match action {
                CommonNavAction::MoveUp => Some(<$target>::MoveUp),
                CommonNavAction::MoveDown => Some(<$target>::MoveDown),
                CommonNavAction::MoveLeft => Some(<$target>::MoveLeft),
                CommonNavAction::MoveRight => Some(<$target>::MoveRight),
                CommonNavAction::JumpTop => Some(<$target>::JumpTop),
                CommonNavAction::JumpBottom => Some(<$target>::JumpBottom),
                CommonNavAction::Confirm => Some(<$target>::Confirm),
                CommonNavAction::PageUp
                | CommonNavAction::PageDown
                | CommonNavAction::HalfPageUp
                | CommonNavAction::HalfPageDown
                | CommonNavAction::Cancel => None,
            }
        }
    };
}

define_basic_nav_converter!(nav_to_sidebar, ChatSidebarAction);
define_basic_nav_converter!(nav_to_threads, ChatThreadsAction);
define_basic_nav_converter!(nav_to_drafts, ChatDraftsAction);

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
