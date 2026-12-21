//! Parameter payloads for DM user search and direct-channel creation effects.

use kerm_chat_api::Subdomain;
use uuid::Uuid;

/// Parameters for searching workspace users (`POST /api/v4/users/search`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SearchUsersParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Request fencing ID.
    pub(crate) request_id: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// Search term.
    pub(crate) term: String,
    /// Whether this search originated from a direct `/msg <user>` command.
    pub(crate) direct_command: bool,
    /// Optional message to send immediately once the DM opens.
    pub(crate) pending_message: Option<String>,
}

/// Parameters for debounced server-side `@mention` user search (`POST /api/v4/users/search`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SearchMentionUsersParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// Normalized (trimmed lowercase) mention query term.
    pub(crate) query: String,
}

/// Parameters for creating or retrieving a 1-on-1 direct message channel.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CreateDirectChannelParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Authenticated user ID.
    pub(crate) my_user_id: Uuid,
    /// Target peer user ID.
    pub(crate) target_user_id: Uuid,
    /// Optional message to send immediately once the DM opens.
    pub(crate) pending_message: Option<String>,
}
