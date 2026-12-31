//! TEA effect parameter payloads for sidebar category batch updates and reordering.

use kerm_chat_api::{
    Subdomain,
    models::channel::{
        CategorySorting, ChannelCategory, CreateChannelCategoryRequest,
        UpdateChannelCategoryRequest,
    },
};
use uuid::Uuid;

/// Distinguishes why a single sidebar category update was initiated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CategoryUpdateOrigin {
    /// User toggled or set mute via `m` or `/mute` / `/unmute`.
    Mute,
    /// User toggled, folded, or auto-expanded a collapsible category section.
    Collapse,
    /// User renamed a custom category via `r`/`F2` or `/category rename`.
    Rename,
    /// User changed a category's sort mode via `s` or `/category sort`.
    Sort,
}

/// Parameters for updating a sidebar category's `collapsed`, `muted`, `display_name`, or `sorting`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CategoryUpdateParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// Updated category payload.
    pub(crate) category: UpdateChannelCategoryRequest,
    /// Previous `collapsed` value to restore on failure (`Some` only for optimistic collapse).
    pub(crate) rollback_collapsed: Option<bool>,
    /// Previous `display_name` to restore on failure (`Some` only for optimistic rename).
    pub(crate) rollback_display_name: Option<String>,
    /// Previous `sorting` value to restore on failure (`Some` only for optimistic sort).
    pub(crate) rollback_sorting: Option<CategorySorting>,
    /// Origin used to decide whether a confirmation banner is shown.
    pub(crate) origin: CategoryUpdateOrigin,
}

/// Distinguishes why a batch sidebar category update was initiated, controlling confirmation UX.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CategoriesUpdateOrigin {
    /// Toggled favorite status on `channel_id` (`favorited = true` when added to Favorites).
    FavoriteToggle { channel_id: Uuid, favorited: bool },
    /// Moved `channel_id` into the category described by `target_label`.
    MoveChannel {
        channel_id: Uuid,
        target_label: String,
    },
    /// Committed interactive sidebar Move/Reorder mode for a channel.
    SidebarMove,
}

/// Parameters for batch-updating sidebar categories via `PUT .../categories`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CategoriesUpdateParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// Category payloads to send to the server.
    pub(crate) categories: Vec<UpdateChannelCategoryRequest>,
    /// Previous categories snapshot retained for rollback on failure.
    pub(crate) rollback_categories: Vec<ChannelCategory>,
    /// Origin used to render the localized confirmation banner.
    pub(crate) origin: CategoriesUpdateOrigin,
}

/// Parameters for updating sidebar category display order via `PUT .../categories/order`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CategoryOrderUpdateParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// New ordered list of category IDs.
    pub(crate) order: Vec<String>,
    /// Previous category order retained for rollback on failure.
    pub(crate) rollback_order: Vec<String>,
}

/// Parameters for creating a custom sidebar category via `POST .../categories`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CreateCategoryParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// Creation request payload.
    pub(crate) request: CreateChannelCategoryRequest,
    /// `true` when submitted from `Overlay::CategoryInput` so errors stay inline in the modal.
    pub(crate) from_modal: bool,
    /// Optional workspace cloud plan custom category limit for localized quota error copy.
    pub(crate) quota_limit: Option<u32>,
}

/// Parameters for deleting a custom sidebar category via `DELETE .../categories/:id`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DeleteCategoryParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// Server category ID to delete.
    pub(crate) category_id: String,
    /// Category display name for the localized confirmation banner.
    pub(crate) display_name: String,
    /// Previous categories snapshot retained for rollback on failure.
    pub(crate) rollback_categories: Vec<ChannelCategory>,
    /// Previous category order retained for rollback on failure.
    pub(crate) rollback_order: Vec<String>,
}

/// Parameters for marking multiple channels in a sidebar category/section as read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct MarkChannelsReadParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Display title of the category/section for the localized confirmation banner.
    pub(crate) category_title: String,
    /// Unread channel IDs to mark as read.
    pub(crate) channel_ids: Vec<Uuid>,
}

/// Parameters for persisting `sidebar_settings / show_unread_section` on the server.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SetShowUnreadSectionParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID (used as FIFO queue key alongside `subdomain`).
    pub(crate) team_id: Uuid,
    /// Authenticated user ID.
    pub(crate) user_id: Uuid,
    /// Desired `show_unread_section` flag.
    pub(crate) enabled: bool,
    /// Previous `show_unread_section` flag retained for rollback on failure.
    pub(crate) previous: bool,
}

/// Parameters for persisting `display_settings / collapse_previews` on the server.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SetCollapsePreviewsParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Authenticated user ID.
    pub(crate) user_id: Uuid,
    /// Desired `collapse_previews` flag.
    pub(crate) collapsed: bool,
    /// Previous `collapse_previews` flag retained for rollback on failure.
    pub(crate) previous: bool,
}
