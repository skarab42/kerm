//! Parameter payloads for message reminder effects.

use std::collections::HashSet;

use kerm_chat_api::{ReminderTarget, Subdomain};
use uuid::Uuid;

/// Parameters for loading the authenticated user's active reminders (`GET /api/v4/users/me/reminders`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct LoadRemindersParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// User IDs already cached locally to avoid redundant author lookups.
    pub(crate) known_user_ids: HashSet<Uuid>,
}

/// Parameters for setting a reminder on a post (`POST /api/v4/users/me/posts/{post_id}/reminder`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SetPostReminderParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Target post ID.
    pub(crate) post_id: Uuid,
    /// Reminder target time (server preset or custom Unix seconds).
    pub(crate) target: ReminderTarget,
}

/// Parameters for canceling/deleting a reminder (`DELETE /api/v4/users/me/reminders/{reminder_id}`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DeleteReminderParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Reminder ID to cancel.
    pub(crate) reminder_id: Uuid,
}
