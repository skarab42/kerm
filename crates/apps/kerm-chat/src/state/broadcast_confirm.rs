//! State types for large-channel broadcast mention (`@all`/`@channel`/`@here`) confirmation.

use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::BroadcastMention;
use uuid::Uuid;

/// Originating composer target for a pending or confirmed broadcast mention send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BroadcastSendTarget {
    /// Main channel composer.
    Channel { channel_id: Uuid },
    /// Thread reply composer.
    Thread {
        channel_id: Uuid,
        root_post_id: Uuid,
    },
}

impl BroadcastSendTarget {
    /// Returns the channel UUID associated with this send target.
    #[must_use]
    pub(crate) const fn channel_id(self) -> Uuid {
        match self {
            Self::Channel { channel_id } | Self::Thread { channel_id, .. } => channel_id,
        }
    }
}

/// Pending plain-message send awaiting an on-demand `GET /channels/:id/stats` response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingBroadcastSend {
    pub(crate) request_id: u64,
    pub(crate) target: BroadcastSendTarget,
    pub(crate) raw_trimmed: String,
    pub(crate) message: String,
    pub(crate) mentions: Vec<BroadcastMention>,
}

/// Interactive confirmation modal state before notifying a large public or private channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BroadcastConfirmState {
    pub(crate) target: BroadcastSendTarget,
    pub(crate) channel_name: String,
    pub(crate) channel_kind: ChannelType,
    pub(crate) member_count: u64,
    pub(crate) raw_trimmed: String,
    pub(crate) message: String,
    pub(crate) mentions: Vec<BroadcastMention>,
}
