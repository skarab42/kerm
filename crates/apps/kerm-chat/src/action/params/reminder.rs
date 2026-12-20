//! Parameter payloads for message reminder effects.

use kerm_chat_api::{ReminderTarget, Subdomain};
use uuid::Uuid;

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
