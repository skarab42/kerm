//! Contextual sidebar Actions menu definitions and action-list builders.

use kerm_chat_api::models::channel::ChannelType;

use super::SidebarRowContext;
use crate::channel_lifecycle::{is_lifecycle_manageable_channel, toggled_channel_privacy};

/// Contextual action available in the sidebar Actions menu for a [`SidebarRowContext`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarMenuAction {
    /// Move the selected channel to another sidebar category.
    MoveChannel,
    /// Toggle favorite status on the selected channel.
    ToggleFavorite {
        /// `true` when the channel is currently favorited.
        currently_favorited: bool,
    },
    /// Toggle mute status on the selected channel or custom category.
    ToggleMute {
        /// `true` when the target is currently muted.
        currently_muted: bool,
    },
    /// Open per-channel notification preferences.
    ChannelNotifications,
    /// Open the Channel Info & Members panel for the selected channel.
    ChannelInfo,
    /// Hide/close the selected direct or group message from the sidebar.
    CloseConversation,
    /// Convert the selected group message into a private channel.
    ConvertGroupToPrivate,
    /// Open the workspace channel browser modal (`/browse`).
    BrowseChannels,
    /// Open the Create Channel modal (`/channel create`).
    CreateChannel,
    /// Rename the selected public or private channel.
    RenameChannel,
    /// Edit the selected public or private channel's header/topic.
    EditChannelHeader,
    /// Edit the selected public or private channel's purpose.
    EditChannelPurpose,
    /// Convert the selected channel between public and private.
    ConvertChannelPrivacy {
        /// Target channel visibility (`Private` or `Public`).
        target: ChannelType,
    },
    /// Archive the selected public or private channel.
    ArchiveChannel,
    /// Rename the selected custom category.
    RenameCategory,
    /// Choose the sorting mode for the selected category.
    SortCategory,
    /// Mark all unread channels in the selected category or section as read.
    MarkCategoryRead,
    /// Enter interactive Move/Reorder mode for the selected category or channel.
    MoveReorder,
    /// Delete the selected custom category.
    DeleteCategory,
    /// Create a new custom sidebar category.
    CreateCategory,
    /// Toggle the optional top `UNREADS` sidebar section.
    ToggleUnreadsSection {
        /// `true` when the `UNREADS` section is currently enabled.
        currently_enabled: bool,
    },
}

/// Returns the ordered list of contextual [`SidebarMenuAction`]s available for `ctx`.
///
/// Rows without contextual sidebar actions (`ThreadsView`, `DraftsView`, `ShowMore`) return
/// an empty vector. When `is_guest` is `true`, guest-forbidden actions (such as converting a
/// group message to a private channel) are omitted.
#[must_use]
pub fn available_sidebar_actions(
    ctx: &SidebarRowContext,
    show_unread_section: bool,
    is_guest: bool,
) -> Vec<SidebarMenuAction> {
    match ctx {
        SidebarRowContext::Channel {
            kind,
            favorited,
            muted,
            can_move_reorder,
            ..
        } => channel_actions(
            ChannelActionInput {
                kind: *kind,
                favorited: *favorited,
                muted: *muted,
                can_move_reorder: *can_move_reorder,
            },
            is_guest,
        ),
        SidebarRowContext::CustomCategory {
            muted, can_reorder, ..
        } => category_actions(Some(*muted), *can_reorder, show_unread_section),
        SidebarRowContext::StandardCategory { can_reorder, .. } => {
            category_actions(None, *can_reorder, show_unread_section)
        }
        SidebarRowContext::VirtualSection { .. } => vec![
            SidebarMenuAction::MarkCategoryRead,
            SidebarMenuAction::BrowseChannels,
            SidebarMenuAction::CreateChannel,
            SidebarMenuAction::CreateCategory,
            SidebarMenuAction::ToggleUnreadsSection {
                currently_enabled: show_unread_section,
            },
        ],
        SidebarRowContext::ThreadsView
        | SidebarRowContext::DraftsView
        | SidebarRowContext::ShowMore { .. } => Vec::new(),
    }
}

#[derive(Clone, Copy)]
struct ChannelActionInput {
    kind: ChannelType,
    favorited: bool,
    muted: bool,
    can_move_reorder: bool,
}

fn channel_actions(input: ChannelActionInput, is_guest: bool) -> Vec<SidebarMenuAction> {
    let mut actions = Vec::with_capacity(14);
    actions.push(SidebarMenuAction::MoveChannel);
    if input.can_move_reorder {
        actions.push(SidebarMenuAction::MoveReorder);
    }
    actions.push(SidebarMenuAction::ToggleFavorite {
        currently_favorited: input.favorited,
    });
    actions.push(SidebarMenuAction::ToggleMute {
        currently_muted: input.muted,
    });
    actions.push(SidebarMenuAction::ChannelNotifications);
    actions.push(SidebarMenuAction::ChannelInfo);
    if matches!(input.kind, ChannelType::Direct | ChannelType::Group) {
        actions.push(SidebarMenuAction::CloseConversation);
    }
    if input.kind == ChannelType::Group && !is_guest {
        actions.push(SidebarMenuAction::ConvertGroupToPrivate);
    }
    if is_lifecycle_manageable_channel(input.kind) {
        actions.push(SidebarMenuAction::RenameChannel);
        actions.push(SidebarMenuAction::EditChannelHeader);
        actions.push(SidebarMenuAction::EditChannelPurpose);
        if let Some(target) = toggled_channel_privacy(input.kind) {
            actions.push(SidebarMenuAction::ConvertChannelPrivacy { target });
        }
        actions.push(SidebarMenuAction::ArchiveChannel);
    }
    actions.push(SidebarMenuAction::BrowseChannels);
    actions.push(SidebarMenuAction::CreateChannel);
    actions.push(SidebarMenuAction::CreateCategory);
    actions
}

fn category_actions(
    custom_muted: Option<bool>,
    can_reorder: bool,
    show_unread_section: bool,
) -> Vec<SidebarMenuAction> {
    let mut actions = Vec::with_capacity(10);
    if custom_muted.is_some() {
        actions.push(SidebarMenuAction::RenameCategory);
    }
    actions.push(SidebarMenuAction::SortCategory);
    if let Some(currently_muted) = custom_muted {
        actions.push(SidebarMenuAction::ToggleMute { currently_muted });
    }
    actions.push(SidebarMenuAction::MarkCategoryRead);
    if can_reorder {
        actions.push(SidebarMenuAction::MoveReorder);
    }
    if custom_muted.is_some() {
        actions.push(SidebarMenuAction::DeleteCategory);
    }
    actions.push(SidebarMenuAction::BrowseChannels);
    actions.push(SidebarMenuAction::CreateChannel);
    actions.push(SidebarMenuAction::CreateCategory);
    actions.push(SidebarMenuAction::ToggleUnreadsSection {
        currently_enabled: show_unread_section,
    });
    actions
}
