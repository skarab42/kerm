//! Parameter payloads for server slash-command execution effects.

use kerm_chat_api::Subdomain;
use uuid::Uuid;

/// Parameters for executing a server-side slash command (`POST /api/v4/commands/execute`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ExecuteCommandParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Active team ID.
    pub(crate) team_id: Uuid,
    /// Target channel ID where the command is invoked.
    pub(crate) channel_id: Uuid,
    /// Optional thread root post ID when invoked from an open thread composer.
    pub(crate) root_id: Option<Uuid>,
    /// Full trimmed slash-command line starting with `'/'`.
    pub(crate) command: String,
    /// Leading command token (e.g. `"/header"`) used for localized error/dialog notices.
    pub(crate) command_name: String,
}
