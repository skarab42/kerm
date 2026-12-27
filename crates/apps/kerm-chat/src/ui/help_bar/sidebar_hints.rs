//! Contextual help-bar key hints and drop priorities for the sidebar pane.

use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::sidebar::{SidebarRowContext, resolve_sidebar_row_context};
use kerm_tui::modal_cancel_key;

use super::{pair_key, push_key};
use crate::{
    keymap::{ChatKeymap, ChatSidebarAction},
    state::AppState,
};

pub(super) fn sidebar_move_help_entries(state: &AppState) -> Vec<(String, String)> {
    let km = &state.keymap;
    let mut items = Vec::with_capacity(3);
    push_key(
        &mut items,
        pair_key(
            km.sidebar.primary_key(ChatSidebarAction::MoveUp),
            km.sidebar.primary_key(ChatSidebarAction::MoveDown),
        ),
        "help.move_channel",
    );
    push_key(
        &mut items,
        km.sidebar.primary_key(ChatSidebarAction::Confirm),
        "help.save",
    );
    push_key(&mut items, modal_cancel_key(&km.common), "help.cancel");
    items
}

pub(super) fn sidebar_help_entries(state: &AppState) -> Vec<(String, String)> {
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

    let ctx = resolve_sidebar_row_context(
        &state.sidebar_rows,
        state.selected_row,
        &state.categories,
        &state.category_order,
    );
    push_context_hints(&mut items, km, ctx.as_ref());
    push_key(
        &mut items,
        km.sidebar.primary_key(ChatSidebarAction::FocusComposer),
        "help.write",
    );
    items
}

pub(super) fn sidebar_drop_priority(km: &ChatKeymap) -> Vec<String> {
    [
        ChatSidebarAction::FocusComposer,
        ChatSidebarAction::CloseConversation,
        ChatSidebarAction::ChannelNotifications,
        ChatSidebarAction::Favorite,
        ChatSidebarAction::MoveChannel,
        ChatSidebarAction::DeleteCategory,
        ChatSidebarAction::CreateCategory,
        ChatSidebarAction::ToggleUnreadsSection,
        ChatSidebarAction::SortCategory,
        ChatSidebarAction::RenameCategory,
    ]
    .into_iter()
    .filter_map(|action| km.sidebar.primary_key(action))
    .collect()
}

fn push_context_hints(
    items: &mut Vec<(String, String)>,
    km: &ChatKeymap,
    ctx: Option<&SidebarRowContext>,
) {
    for (action, i18n_key) in context_hint_pairs(ctx) {
        push_key(items, km.sidebar.primary_key(action), i18n_key);
    }
}

fn channel_hint_pairs(
    kind: ChannelType,
    favorited: bool,
    muted: bool,
) -> Vec<(ChatSidebarAction, &'static str)> {
    let mut pairs = vec![
        (ChatSidebarAction::Confirm, "help.open"),
        (ChatSidebarAction::MoveChannel, "help.move_channel"),
        (
            ChatSidebarAction::Favorite,
            if favorited { "help.unfav" } else { "help.fav" },
        ),
        (
            ChatSidebarAction::Mute,
            if muted { "help.unmute" } else { "help.mute" },
        ),
        (ChatSidebarAction::ChannelNotifications, "help.notify"),
    ];
    if matches!(kind, ChannelType::Direct | ChannelType::Group) {
        pairs.push((ChatSidebarAction::CloseConversation, "help.close"));
    }
    pairs.push((ChatSidebarAction::OpenActions, "help.actions"));
    pairs
}

fn context_hint_pairs(ctx: Option<&SidebarRowContext>) -> Vec<(ChatSidebarAction, &'static str)> {
    match ctx {
        Some(SidebarRowContext::Channel {
            kind,
            favorited,
            muted,
            ..
        }) => channel_hint_pairs(*kind, *favorited, *muted),
        Some(SidebarRowContext::CustomCategory { muted, .. }) => vec![
            (ChatSidebarAction::Confirm, "help.toggle"),
            (ChatSidebarAction::RenameCategory, "help.rename"),
            (ChatSidebarAction::SortCategory, "help.sort"),
            (
                ChatSidebarAction::Mute,
                if *muted { "help.unmute" } else { "help.mute" },
            ),
            (ChatSidebarAction::DeleteCategory, "help.delete"),
            (ChatSidebarAction::OpenActions, "help.actions"),
        ],
        Some(SidebarRowContext::StandardCategory { .. }) => vec![
            (ChatSidebarAction::Confirm, "help.toggle"),
            (ChatSidebarAction::SortCategory, "help.sort"),
            (ChatSidebarAction::MarkCategoryRead, "help.read"),
            (ChatSidebarAction::CreateCategory, "help.new_category"),
            (ChatSidebarAction::OpenActions, "help.actions"),
        ],
        Some(SidebarRowContext::VirtualSection { .. }) => vec![
            (ChatSidebarAction::Confirm, "help.toggle"),
            (ChatSidebarAction::MarkCategoryRead, "help.read"),
            (ChatSidebarAction::ToggleUnreadsSection, "help.unreads"),
            (ChatSidebarAction::OpenActions, "help.actions"),
        ],
        Some(SidebarRowContext::ShowMore { .. }) => {
            vec![(ChatSidebarAction::Confirm, "help.expand")]
        }
        Some(SidebarRowContext::ThreadsView | SidebarRowContext::DraftsView) | None => {
            vec![(ChatSidebarAction::Confirm, "help.open")]
        }
    }
}
