//! Workspace-level TEA action and snapshot types.

use std::collections::HashMap;

use kerm_chat_api::models::{
    channel::{
        BatchUpdatedCategory, CategorySorting, ChannelCategory, UpdateChannelNotifyPropsRequest,
    },
    command::CommandResponse,
    conference::Conference,
    draft::Draft,
    emoji::CustomEmoji,
    server::Server,
    user::{CurrentUser, CustomStatus, PresenceState, User, UserStatus},
};
use kerm_chat_core::loader::{ChannelsRefreshSnapshot, LoadError};
pub(crate) use kerm_chat_core::model::WorkspaceSnapshot;
use kerm_core::UpdateEvent;
use uuid::Uuid;

use super::super::params::{CategoriesUpdateOrigin, CategoryUpdateOrigin, ChannelNotifyOrigin};

/// Outcome of one provisional workspace request.
#[derive(Debug)]
pub(crate) struct WorkspaceSwitchOutcome {
    pub(crate) request_id: u64,
    pub(crate) result: Result<Box<WorkspaceSnapshot>, LoadError>,
    pub(crate) env_path_display: String,
}

/// Workspace, session, presence, and top-level API/auth result actions.
#[derive(Debug)]
pub(crate) enum WorkspaceAction {
    Loaded {
        generation: u64,
        snapshot: Box<WorkspaceSnapshot>,
    },
    SwitchCompleted(WorkspaceSwitchOutcome),
    ChannelsRefreshed {
        generation: u64,
        snapshot: Box<ChannelsRefreshSnapshot>,
    },
    ChannelStatsLoaded {
        generation: u64,
        channel_id: Uuid,
        broadcast_check_request_id: Option<u64>,
        member_count: Option<u64>,
    },
    StatusesRefreshed {
        generation: u64,
        statuses: HashMap<Uuid, PresenceState>,
    },
    MeRefreshed {
        generation: u64,
        me: Box<CurrentUser>,
    },
    UsersRefreshed {
        generation: u64,
        users: Vec<User>,
    },
    CustomEmojisRefreshed {
        generation: u64,
        emojis: Vec<CustomEmoji>,
    },
    DeletedPostsRefreshed {
        generation: u64,
        channel_id: Uuid,
        post_ids: Vec<Uuid>,
    },
    DraftsRefreshed {
        generation: u64,
        drafts: Vec<Draft>,
    },
    ServersRefreshed {
        generation: u64,
        servers: Vec<Server>,
    },
    ConferencesRefreshed {
        generation: u64,
        conferences: Vec<Conference>,
    },
    StatusUpdated {
        generation: u64,
        status: UserStatus,
    },
    CustomStatusUpdated {
        generation: u64,
        status: Option<CustomStatus>,
    },
    ChannelNotifyPropsUpdated {
        generation: u64,
        request: UpdateChannelNotifyPropsRequest,
        origin: ChannelNotifyOrigin,
    },
    ChannelNotifyPropsFailed {
        generation: u64,
        channel_id: Uuid,
        message: String,
    },
    CategoryCreated {
        generation: u64,
        category: ChannelCategory,
    },
    CategoryCreateFailed {
        generation: u64,
        from_modal: bool,
        message: String,
    },
    CategoryUpdated {
        generation: u64,
        category: ChannelCategory,
        origin: CategoryUpdateOrigin,
    },
    CategoryUpdateFailed {
        generation: u64,
        category_id: String,
        rollback_collapsed: Option<bool>,
        rollback_display_name: Option<String>,
        rollback_sorting: Option<CategorySorting>,
        message: String,
    },
    CategoryDeleted {
        generation: u64,
        category_id: String,
        display_name: String,
    },
    CategoryDeleteFailed {
        generation: u64,
        rollback_categories: Vec<ChannelCategory>,
        rollback_order: Vec<String>,
        message: String,
    },
    CategoriesUpdated {
        generation: u64,
        categories: Vec<BatchUpdatedCategory>,
        origin: CategoriesUpdateOrigin,
    },
    CategoriesUpdateFailed {
        generation: u64,
        rollback_categories: Vec<ChannelCategory>,
        message: String,
    },
    CategoryOrderUpdated {
        generation: u64,
        order: Vec<String>,
    },
    CategoryOrderUpdateFailed {
        generation: u64,
        rollback_order: Vec<String>,
        message: String,
    },
    ChannelsMarkedRead {
        generation: u64,
        category_title: String,
        channel_ids: Vec<Uuid>,
    },
    ChannelsMarkReadFailed {
        generation: u64,
        message: String,
    },
    ShowUnreadSectionUpdated {
        generation: u64,
        enabled: bool,
    },
    ShowUnreadSectionUpdateFailed {
        generation: u64,
        previous: bool,
        message: String,
    },
    CollapsePreviewsUpdateFailed {
        generation: u64,
        previous: bool,
        message: String,
    },
    CommandExecuted {
        generation: u64,
        channel_id: Uuid,
        root_id: Option<Uuid>,
        command_name: String,
        response: Box<CommandResponse>,
    },
    CommandFailed {
        generation: u64,
        command_name: String,
        not_found: bool,
        message: String,
    },
    MarkViewedFailed {
        channel_id: Uuid,
        post_id: Uuid,
    },
    AuthFailed {
        generation: u64,
        reason: String,
        env_path_display: String,
    },
    LoggedOut {
        generation: u64,
        message: String,
        is_error: bool,
        env_path_display: String,
    },
    ApiError {
        generation: u64,
        channel_id: Option<Uuid>,
        request_id: Option<u64>,
        message: String,
    },
    KeymapsReloaded(kerm_tui::KeymapRegistry),
    KeymapFileResult(kerm_tui::KeymapFileOutcome),
    ThemesReloaded(kerm_tui::ThemeRegistry),
    ThemeFileResult(kerm_tui::ThemeFileOutcome),
    Update(UpdateEvent),
}
