//! Dynamic help-bar key-hint builders for the dedicated Threads and Drafts views.

use kerm_tui::CommonGlobalAction;

use super::{pair_key, push_key};
use crate::{
    keymap::{ChatDraftsAction, ChatKeymap, ChatThreadsAction},
    state::DraftsTab,
};

pub(super) fn drafts_list_help_entries(km: &ChatKeymap, tab: DraftsTab) -> Vec<(String, String)> {
    let tab_key = pair_key(
        km.drafts.primary_key(ChatDraftsAction::MoveLeft),
        km.drafts.primary_key(ChatDraftsAction::MoveRight),
    );
    match tab {
        DraftsTab::Drafts => drafts_tab_help_entries(km, tab_key),
        DraftsTab::Scheduled => scheduled_tab_help_entries(km, tab_key),
    }
}

fn drafts_tab_help_entries(km: &ChatKeymap, tab_key: Option<String>) -> Vec<(String, String)> {
    let mut items = Vec::new();
    push_key(
        &mut items,
        km.drafts.primary_key(ChatDraftsAction::Confirm),
        "help.open",
    );
    push_key(&mut items, tab_key, "drafts_view.help_tab");
    push_key(
        &mut items,
        km.drafts.primary_key(ChatDraftsAction::Delete),
        "help.delete",
    );
    push_key(
        &mut items,
        km.common.global.primary_key(CommonGlobalAction::Dismiss),
        "help.back",
    );
    items
}

fn scheduled_tab_help_entries(km: &ChatKeymap, tab_key: Option<String>) -> Vec<(String, String)> {
    let mut items = Vec::new();
    push_key(
        &mut items,
        pair_key(
            km.drafts.primary_key(ChatDraftsAction::Confirm),
            km.drafts.primary_key(ChatDraftsAction::Edit),
        ),
        "help.edit",
    );
    for (action, label) in [
        (ChatDraftsAction::Reschedule, "drafts_view.help_reschedule"),
        (ChatDraftsAction::SendNow, "drafts_view.help_send_now"),
        (ChatDraftsAction::Delete, "help.delete"),
        (ChatDraftsAction::Open, "help.open"),
    ] {
        push_key(&mut items, km.drafts.primary_key(action), label);
    }
    push_key(&mut items, tab_key, "drafts_view.help_tab");
    items
}

pub(super) fn threads_list_help_entries(km: &ChatKeymap) -> Vec<(String, String)> {
    let mut items = Vec::new();
    push_key(
        &mut items,
        km.threads.primary_key(ChatThreadsAction::Confirm),
        "help.open",
    );
    push_key(
        &mut items,
        pair_key(
            km.threads.primary_key(ChatThreadsAction::MoveLeft),
            km.threads.primary_key(ChatThreadsAction::MoveRight),
        ),
        "threads.help_filter",
    );
    for (action, label) in [
        (ChatThreadsAction::ToggleRead, "threads.help_read"),
        (ChatThreadsAction::MarkAllRead, "threads.help_mark_all"),
        (ChatThreadsAction::Unfollow, "threads.help_unfollow"),
        (ChatThreadsAction::CopyPermalink, "help.copy_link"),
        (ChatThreadsAction::OpenInChannel, "threads.help_channel"),
        (ChatThreadsAction::FocusComposer, "help.write"),
    ] {
        push_key(&mut items, km.threads.primary_key(action), label);
    }
    items
}
