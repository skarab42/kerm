//! Effect parameter structs for scheduled-post mutations.

use std::collections::BTreeMap;

use kerm_chat_api::{Subdomain, models::post::PostPriority};
use kerm_chat_core::attachments::PendingAttachment;
use uuid::Uuid;

use crate::state::ScheduleSource;

/// Parameters for creating a scheduled post (uploading pending attachments first if any).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CreateScheduledPostParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Authenticated user ID.
    pub(crate) user_id: Uuid,
    /// Target channel ID.
    pub(crate) channel_id: Uuid,
    /// Optional root post ID for thread replies.
    pub(crate) root_id: Option<Uuid>,
    /// Message body.
    pub(crate) message: String,
    /// Pending local attachments to upload before scheduling.
    pub(crate) attachments: Vec<PendingAttachment>,
    /// Optional normalized message priority (`None` for standard or thread scheduled posts).
    pub(crate) priority: Option<PostPriority>,
    /// Target delivery timestamp in Unix milliseconds.
    pub(crate) scheduled_at: u64,
    /// Originating composer or command so it can be cleared on success.
    pub(crate) source: Option<ScheduleSource>,
}

/// Parameters for updating an existing scheduled post (`PUT /api/v4/posts/schedule/{id}`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct UpdateScheduledPostParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Scheduled post ID.
    pub(crate) id: Uuid,
    /// Authenticated user ID.
    pub(crate) user_id: Uuid,
    /// Target channel ID.
    pub(crate) channel_id: Uuid,
    /// Optional root post ID for thread replies.
    pub(crate) root_id: Option<Uuid>,
    /// Updated message body.
    pub(crate) message: String,
    /// Existing attached file IDs.
    pub(crate) file_ids: Vec<String>,
    /// Existing post properties.
    pub(crate) props: BTreeMap<String, serde_json::Value>,
    /// Optional normalized message priority (`None` for standard or thread scheduled posts).
    pub(crate) priority: Option<PostPriority>,
    /// Updated delivery timestamp in Unix milliseconds.
    pub(crate) scheduled_at: u64,
}

/// Parameters for deleting/cancelling a scheduled post (`DELETE /api/v4/posts/schedule/{id}`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DeleteScheduledPostParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Scheduled post ID.
    pub(crate) id: Uuid,
}

/// Parameters for immediately sending a scheduled post and removing its schedule entry.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SendScheduledNowParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Scheduled post ID to delete after immediate delivery succeeds.
    pub(crate) scheduled_id: Uuid,
    /// Target channel ID.
    pub(crate) channel_id: Uuid,
    /// Optional root post ID for thread replies.
    pub(crate) root_id: Option<Uuid>,
    /// Message body.
    pub(crate) message: String,
    /// Existing attached file IDs.
    pub(crate) file_ids: Vec<String>,
    /// Optional normalized message priority (`None` for standard or thread scheduled posts).
    pub(crate) priority: Option<PostPriority>,
}
