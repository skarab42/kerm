//! Dynamic keybinding row builders for each section of the `kerm-chat` `/help` modal.

use kerm_tui::{CommonGlobalAction, CommonNavAction, Keymap};

use super::{KeyGroup, RowBuilder, join_sep};
use crate::{
    keymap::{
        ChatComposerAction, ChatDraftsAction, ChatGlobalAction, ChatKeymap, ChatMessagesAction,
        ChatSidebarAction, ChatThreadsAction,
    },
    ui::help_bar::pair_key,
};

const GLOBAL_TOP_GROUPS: &[KeyGroup<ChatGlobalAction>] = {
    use ChatGlobalAction as G;
    &[
        (&[G::QuickSwitcher], "global_switcher"),
        (&[G::OpenDmPicker], "global_dm_picker"),
        (&[G::Search, G::OpenMentions], "global_search_mentions"),
        (
            &[G::OpenThreads, G::OpenDrafts, G::OpenPinned],
            "global_views",
        ),
        (&[G::ToggleChannelInfo], "global_channel_info"),
    ]
};

const SIDEBAR_GROUPS: &[KeyGroup<ChatSidebarAction>] = {
    use ChatSidebarAction as S;
    &[
        (&[S::ToggleSection], "sidebar_toggle_section"),
        (&[S::OpenActions], "sidebar_actions"),
        (
            &[S::Favorite, S::Mute, S::ChannelNotifications],
            "sidebar_fav_mute_notify",
        ),
        (
            &[S::MoveChannel, S::CloseConversation],
            "sidebar_move_close",
        ),
        (
            &[S::CreateCategory, S::RenameCategory, S::DeleteCategory],
            "sidebar_categories",
        ),
        (
            &[
                S::SortCategory,
                S::MarkCategoryRead,
                S::ToggleUnreadsSection,
            ],
            "sidebar_sort_read_unreads",
        ),
    ]
};

const MESSAGES_GROUPS: &[KeyGroup<ChatMessagesAction>] = {
    use ChatMessagesAction as M;
    &[
        (&[M::Confirm, M::OpenThread], "messages_thread"),
        (
            &[M::Edit, M::EditHistory, M::Delete],
            "messages_edit_delete",
        ),
        (
            &[M::React, M::Bookmark, M::PinPost, M::Remind],
            "messages_react_save_pin",
        ),
        (
            &[M::AcknowledgePost, M::ViewAcknowledgements],
            "messages_ack",
        ),
        (
            &[M::ForwardPost, M::MoveThread, M::JumpPermalink],
            "messages_forward_move_jump",
        ),
        (
            &[
                M::MarkUnread,
                M::Copy,
                M::CopyCode,
                M::CopyPermalink,
                M::CopyPostId,
            ],
            "messages_unread_copy",
        ),
        (
            &[M::PreviewMedia, M::OpenMedia, M::SaveMedia],
            "messages_media",
        ),
        (&[M::ToggleTranscript], "messages_transcript"),
        (&[M::ViewInfoCard], "messages_info_card"),
    ]
};

const THREADS_GROUPS: &[KeyGroup<ChatThreadsAction>] = {
    use ChatThreadsAction as T;
    &[
        (
            &[T::OpenInChannel, T::ToggleRead, T::MarkAllRead],
            "views_threads_nav",
        ),
        (&[T::Unfollow, T::CopyPermalink], "views_threads_manage"),
    ]
};

const DRAFTS_GROUPS: &[KeyGroup<ChatDraftsAction>] = {
    use ChatDraftsAction as D;
    &[
        (&[D::Edit, D::Reschedule, D::SendNow], "views_drafts_edit"),
        (&[D::Delete, D::Open], "views_drafts_manage"),
    ]
};

pub(super) fn keybinding_sections(km: &ChatKeymap) -> [Vec<(String, String)>; 5] {
    use ChatMessagesAction as M;
    use ChatSidebarAction as S;
    [
        global_rows(km),
        pane_rows(
            &km.sidebar,
            SIDEBAR_GROUPS,
            (
                (S::ReorderCategoryUp, S::ReorderCategoryDown),
                "sidebar_reorder",
            ),
            (S::SearchLocal, "sidebar_search"),
        ),
        pane_rows(
            &km.messages,
            MESSAGES_GROUPS,
            ((M::ScrollLeft, M::ScrollRight), "messages_pan"),
            (M::SearchLocal, "messages_search"),
        ),
        composer_rows(km),
        views_rows(km),
    ]
}

fn global_rows(km: &ChatKeymap) -> Vec<(String, String)> {
    use ChatGlobalAction as G;
    let mut b = RowBuilder::default();
    b.groups(&km.global, " · ", GLOBAL_TOP_GROUPS);
    b.pair(
        &km.global,
        (G::PrevChannel, G::NextChannel),
        "global_channel_nav",
    );
    b.pair(
        &km.global,
        (G::PrevUnreadChannel, G::NextUnreadChannel),
        "global_unread_nav",
    );
    b.groups(
        &km.global,
        " · ",
        &[(
            &[G::ToggleUnreadFilter, G::MarkAllRead],
            "global_unread_mark_all",
        )],
    );
    push_global_focus_and_nav_rows(km, &mut b);
    b.rows
}

fn push_global_focus_and_nav_rows(km: &ChatKeymap, b: &mut RowBuilder) {
    use CommonGlobalAction as CG;
    b.pair(
        &km.common.global,
        (CG::FocusNext, CG::FocusPrev),
        "global_focus_cycle",
    );
    let focus_composer = km
        .messages
        .primary_key(ChatMessagesAction::FocusComposer)
        .or_else(|| km.sidebar.primary_key(ChatSidebarAction::FocusComposer));
    b.sep(
        &[direct_focus_keys(km), focus_composer],
        " · ",
        "global_focus_direct",
    );
    push_global_nav_rows(km, b);
    let open_help = km
        .messages
        .primary_key(ChatMessagesAction::OpenHelp)
        .or_else(|| km.sidebar.primary_key(ChatSidebarAction::OpenHelp));
    let help_key = join_sep(
        &[
            km.global.primary_key(ChatGlobalAction::ToggleHelp),
            open_help,
        ],
        ", ",
    );
    b.sep(
        &[
            help_key,
            km.common.global.primary_key(CG::Redraw),
            km.common.global.primary_key(CG::Quit),
        ],
        " · ",
        "global_help_redraw_quit",
    );
}

fn push_global_nav_rows(km: &ChatKeymap, b: &mut RowBuilder) {
    use CommonNavAction as CN;
    let nav_pair = |a, b_act| {
        pair_key(
            km.common.nav.primary_key(a),
            km.common.nav.primary_key(b_act),
        )
    };
    b.sep(
        &[
            nav_pair(CN::MoveUp, CN::MoveDown),
            nav_pair(CN::PageUp, CN::PageDown),
        ],
        " · ",
        "global_move_page",
    );
    b.pair(
        &km.common.nav,
        (CN::HalfPageUp, CN::HalfPageDown),
        "global_half_page",
    );
    b.pair(
        &km.common.nav,
        (CN::JumpTop, CN::JumpBottom),
        "global_jump_bounds",
    );
}

fn pane_rows<A: Copy + Eq + Ord + std::hash::Hash + std::fmt::Debug>(
    keymap: &Keymap<A>,
    groups: &[KeyGroup<A>],
    pair_row: ((A, A), &str),
    search_row: (A, &str),
) -> Vec<(String, String)> {
    let mut b = RowBuilder::default();
    b.groups(keymap, " / ", groups);
    b.pair(keymap, pair_row.0, pair_row.1);
    b.push(keymap.primary_key(search_row.0), search_row.1);
    b.rows
}

fn composer_rows(km: &ChatKeymap) -> Vec<(String, String)> {
    use ChatComposerAction as C;
    let mut b = RowBuilder::default();
    b.groups(
        &km.composer,
        " / ",
        &[(&[C::Send, C::Newline], "composer_send_newline")],
    );
    let history = pair_key(
        km.composer.primary_key(C::HistoryPrev),
        km.composer.primary_key(C::HistoryNext),
    );
    b.sep(
        &[km.composer.primary_key(C::ClearInput), history],
        " · ",
        "composer_clear_history",
    );
    b.groups(
        &km.composer,
        " · ",
        &[
            (
                &[C::EditLastPost, C::PasteAttachment],
                "composer_edit_paste",
            ),
            (
                &[C::ScheduleMessage, C::MessagePriority],
                "composer_schedule_priority",
            ),
        ],
    );
    push_composer_format_rows(km, &mut b);
    b.rows
}

fn push_composer_format_rows(km: &ChatKeymap, b: &mut RowBuilder) {
    use ChatComposerAction as C;
    let bold_italic = compact_prefixed(&km.composer, &[C::FormatBold, C::FormatItalic], "Ctrl+");
    b.sep(
        &[bold_italic, km.composer.primary_key(C::FormatStrikethrough)],
        " · ",
        "composer_format_text",
    );
    b.push(
        compact_prefixed(&km.composer, &[C::FormatLink, C::FormatCode], "Ctrl+Alt+"),
        "composer_format_link_code",
    );
    let blocks = compact_prefixed(
        &km.composer,
        &[
            C::FormatOrderedList,
            C::FormatUnorderedList,
            C::FormatBlockquote,
        ],
        "Alt+Shift+",
    );
    b.push(blocks, "composer_format_blocks");
    b.push(
        km.composer.primary_key(C::ToggleMarkdownPreview),
        "composer_preview",
    );
}

fn views_rows(km: &ChatKeymap) -> Vec<(String, String)> {
    let mut b = RowBuilder::default();
    b.groups(&km.threads, " / ", THREADS_GROUPS);
    b.groups(&km.drafts, " / ", DRAFTS_GROUPS);
    b.rows
}

fn compact_prefixed<A: Copy + Eq + Ord + std::hash::Hash + std::fmt::Debug>(
    keymap: &Keymap<A>,
    actions: &[A],
    prefix: &str,
) -> Option<String> {
    let keys: Vec<Option<String>> = actions.iter().map(|&a| keymap.primary_key(a)).collect();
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
    join_sep(&keys, "/")
}
