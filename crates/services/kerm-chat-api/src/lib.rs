//! Pure HTTP client and domain types for the `kerm` chat service.

pub mod client;
pub mod error;
pub mod hosts;
pub mod models;
pub mod quirks;
pub mod validation;

pub use client::{
    ChannelPostsQuery, ChatClient, PostPageCursor, RetryPolicy, SearchOptions, ThreadListQuery,
    ThreadPostsQuery,
};
pub use error::ApiError;
pub use hosts::HostResolver;
pub use kerm_core::BearerToken;
pub use models::{
    channel::{
        BatchUpdatedCategory, CategorySorting, ChannelAutoFollowThreads, ChannelGroup,
        ChannelIgnoreMentions, ChannelMarkUnread, ChannelNotifyLevel, ChannelNotifyProps,
        ChannelStats, ChannelThreadNotify, ConvertGroupMessageRequest,
        CreateChannelCategoryRequest, CreateChannelRequest, PatchChannelRequest,
        PendingGuestInvite, SearchChannelsRequest, UpdateChannelNotifyPropsRequest,
        UpdateChannelPrivacyRequest, UpdateSchemeRolesRequest,
    },
    command::{CommandResponse, CommandResponseType, CommandSuggestion, ExecuteCommandRequest},
    conference::{Conference, ConferenceJoin},
    config::ClientConfig,
    draft::{Draft, UpsertDraftRequest},
    post::{
        CreatePostMetadata, PostAcknowledgement, PostImage, PostPriority, PostPriorityLevel,
        WRANGLER_POST_TYPE, WranglerPostInfo, WranglerTranslation,
    },
    reminder::{CloudLimits, PostReminder, ReminderPreset, ReminderTarget, SetPostReminderRequest},
    scheduled::{
        CreateScheduledPostRequest, ScheduledPost, ScheduledPostsResponse,
        UpdateScheduledPostRequest,
    },
    search::{FileSearchResults, PostSearchResults},
    user::UserPreference,
};
pub use url::Url;
pub use validation::{MAX_GROUP_CHANNEL_USERS, MIN_GROUP_CHANNEL_USERS, Subdomain};
