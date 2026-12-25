//! Effect parameter payloads for channel browsing, Quick Switcher public channel discovery,
//! channel membership join, and group message conversion operations.

use kerm_chat_api::{ConvertGroupMessageRequest, Subdomain};
use kerm_chat_core::channel_lifecycle::BrowseChannelFilter;
use uuid::Uuid;

/// Parameters for converting a group message into a private channel.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ConvertGroupMessageParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Validated conversion request payload.
    pub(crate) request: ConvertGroupMessageRequest,
}

/// Parameters for fetching/searching workspace channels in the `/browse` modal.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct BrowseChannelsParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Monotonic browse request generation counter to drop stale responses.
    pub(crate) search_gen: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Target team UUID.
    pub(crate) team_id: Uuid,
    /// Active browse filter mode.
    pub(crate) filter: BrowseChannelFilter,
    /// Raw search query string.
    pub(crate) query: String,
    /// When `true`, debounce the HTTP request before executing.
    pub(crate) debounced: bool,
}

/// Parameters for fetching unjoined public channels for the `Ctrl+K` Quick Switcher.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SwitcherChannelsParams {
    /// Workspace generation fencing counter.
    pub(crate) generation: u64,
    /// Monotonic switcher request generation counter to drop stale responses.
    pub(crate) search_gen: u64,
    /// Target workspace subdomain.
    pub(crate) subdomain: Subdomain,
    /// Target team UUID.
    pub(crate) team_id: Uuid,
    /// Raw query string (empty triggers `list_public_team_channels`).
    pub(crate) query: String,
    /// When `true`, debounce the HTTP request before executing.
    pub(crate) debounced: bool,
}
