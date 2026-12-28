//! UI-agnostic, locale-agnostic thread-moving eligibility and destination filtering helpers.

#[cfg(test)]
mod tests;

use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    post::Post,
};
use uuid::Uuid;

pub use crate::forward::build_forward_preview_summary as build_move_thread_preview_summary;
use crate::{
    channel_lifecycle::channel_display_name, domain::ChannelEntry,
    lookup::filtered_switcher_entries, messages::is_deleted_post,
};

/// Reason why a post's thread cannot be moved to another channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveThreadBlockReason {
    /// Ephemeral (only-visible-to-you) posts cannot be moved.
    EphemeralPost,
    /// System notices (`system_*`) cannot be moved.
    SystemPost,
    /// Soft-deleted posts (`delete_at > 0`) cannot be moved.
    DeletedPost,
    /// Source channel metadata is unavailable.
    ChannelUnavailable,
    /// Direct messages and group messages cannot be moved.
    DirectOrGroupChannel,
    /// Posts in archived channels cannot be moved.
    ArchivedChannel,
}

/// Outcome of checking whether a post's thread may be moved to another channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveThreadEligibility {
    /// Thread is eligible to be moved.
    Allowed {
        /// Thread root post UUID (`post.root_id.unwrap_or(post.id)`).
        root_post_id: Uuid,
        /// Source channel UUID containing the thread.
        source_channel_id: Uuid,
        /// Resolved display name of the source channel.
        source_channel_name: String,
    },
    /// Thread cannot be moved for the given reason.
    Blocked(MoveThreadBlockReason),
}

/// Checks whether the thread containing `post` in `source_channel` is eligible to be moved.
///
/// Moving either a root post or any reply in a thread resolves `root_post_id` to the thread root
/// (`post.root_id.unwrap_or(post.id)`).
#[must_use]
pub fn check_move_thread_eligibility(
    post: &Post,
    source_channel: Option<&Channel>,
) -> MoveThreadEligibility {
    let blocked = match (post.is_ephemeral(), post.is_system(), is_deleted_post(post)) {
        (true, _, _) => Some(MoveThreadBlockReason::EphemeralPost),
        (_, true, _) => Some(MoveThreadBlockReason::SystemPost),
        (_, _, true) => Some(MoveThreadBlockReason::DeletedPost),
        (false, false, false) => None,
    };
    if let Some(reason) = blocked {
        return MoveThreadEligibility::Blocked(reason);
    }

    let Some(channel) = source_channel else {
        return MoveThreadEligibility::Blocked(MoveThreadBlockReason::ChannelUnavailable);
    };
    match channel.kind {
        ChannelType::Direct | ChannelType::Group => {
            return MoveThreadEligibility::Blocked(MoveThreadBlockReason::DirectOrGroupChannel);
        }
        ChannelType::Public | ChannelType::Private if channel.is_archived() => {
            return MoveThreadEligibility::Blocked(MoveThreadBlockReason::ArchivedChannel);
        }
        ChannelType::Public | ChannelType::Private => {}
    }

    MoveThreadEligibility::Allowed {
        root_post_id: post.root_id.unwrap_or(post.id),
        source_channel_id: channel.id,
        source_channel_name: channel_display_name(channel).to_owned(),
    }
}

/// Returns eligible destination channels matching `raw_query` for moving a thread out of
/// `source_channel_id`.
///
/// Reuses [`filtered_switcher_entries`] and retains only active (non-archived), joined
/// public or private channels other than `source_channel_id`.
#[must_use]
pub fn filtered_move_thread_targets<'a>(
    source_channel_id: Uuid,
    entries: &'a [ChannelEntry],
    raw_query: &str,
) -> Vec<&'a ChannelEntry> {
    filtered_switcher_entries(entries, raw_query)
        .into_iter()
        .filter(|entry| {
            entry.channel.id != source_channel_id
                && !entry.channel.is_archived()
                && matches!(
                    entry.channel.kind,
                    ChannelType::Public | ChannelType::Private
                )
        })
        .collect()
}
