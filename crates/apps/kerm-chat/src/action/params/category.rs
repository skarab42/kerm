//! TEA effect parameter payloads for sidebar category batch updates and reordering.

use kerm_chat_api::{
    Subdomain,
    models::channel::{ChannelCategory, UpdateChannelCategoryRequest},
};
use uuid::Uuid;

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
