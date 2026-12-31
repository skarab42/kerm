//! UI-agnostic, locale-agnostic post forwarding eligibility, target filtering, message assembly,
//! and preview summary helpers.

#[cfg(test)]
mod tests;

use std::{collections::HashMap, hash::BuildHasher};

use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    post::Post,
    user::User,
};
use uuid::Uuid;

use crate::{
    channel_lifecycle::channel_display_name,
    domain::ChannelEntry,
    lookup::{dm_picker_candidates, filtered_switcher_entries},
    messages::{is_deleted_post, post_voice_transcript_text},
    model::is_deactivated_dm,
    permalink::build_post_permalink,
    validation::{PostLengthStatus, check_post_length},
};

/// Reason why a post cannot be forwarded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForwardBlockReason {
    /// Ephemeral (only-visible-to-you) posts have no shareable permalink.
    EphemeralPost,
    /// System notices (`system_*`) cannot be forwarded.
    SystemPost,
    /// Soft-deleted posts (`delete_at > 0`) cannot be forwarded.
    DeletedPost,
    /// No active workspace subdomain is available to construct a permalink.
    MissingWorkspace,
    /// Source channel metadata is unavailable.
    ChannelUnavailable,
    /// Direct messages and group messages cannot be forwarded.
    DirectOrGroupChannel,
    /// Posts in archived private channels cannot be forwarded (private posts can only be
    /// forwarded within their own channel, which is read-only once archived).
    ArchivedPrivateChannel,
}

/// Privacy scope governing eligible forwarding destinations for a post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForwardPrivacy {
    /// Post originates from a public channel and may be forwarded to any active joined channel,
    /// active DM/GM, or new 1-on-1 DM.
    Public,
    /// Post originates from a private channel and is hard-locked to forwarding within that same
    /// private channel (matching Mattermost / kChat privacy rules).
    PrivateChannel {
        /// Source private channel UUID.
        channel_id: Uuid,
        /// Resolved display name of the source private channel.
        channel_name: String,
    },
}

/// Outcome of checking whether a post may be forwarded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForwardEligibility {
    /// Post is eligible to be forwarded with the resolved privacy scope and permalink URL.
    Allowed {
        /// Privacy scope controlling allowed destination targets.
        privacy: ForwardPrivacy,
        /// Canonical kChat permalink URL appended to the forwarded message.
        permalink: String,
    },
    /// Post cannot be forwarded for the given reason.
    Blocked(ForwardBlockReason),
}

/// Candidate destination row inside the Forward Post picker.
#[derive(Debug, Clone, Copy)]
pub enum ForwardTarget<'a> {
    /// Existing active joined channel, DM, or GM.
    ExistingChannel(&'a ChannelEntry),
    /// Active cached workspace user without an existing 1-on-1 DM.
    NewDm(&'a User),
}

/// Checks whether `post` in `source_channel` under `subdomain` is eligible to be forwarded.
#[must_use]
pub fn check_forward_eligibility(
    post: &Post,
    source_channel: Option<&Channel>,
    subdomain: &str,
) -> ForwardEligibility {
    if post.is_ephemeral() {
        return ForwardEligibility::Blocked(ForwardBlockReason::EphemeralPost);
    }
    if post.is_system() {
        return ForwardEligibility::Blocked(ForwardBlockReason::SystemPost);
    }
    if is_deleted_post(post) {
        return ForwardEligibility::Blocked(ForwardBlockReason::DeletedPost);
    }
    let Some(permalink) = build_post_permalink(subdomain, post.id) else {
        return ForwardEligibility::Blocked(ForwardBlockReason::MissingWorkspace);
    };
    let Some(channel) = source_channel else {
        return ForwardEligibility::Blocked(ForwardBlockReason::ChannelUnavailable);
    };
    let privacy = match channel.kind {
        ChannelType::Public => ForwardPrivacy::Public,
        ChannelType::Private if channel.is_archived() => {
            return ForwardEligibility::Blocked(ForwardBlockReason::ArchivedPrivateChannel);
        }
        ChannelType::Private => ForwardPrivacy::PrivateChannel {
            channel_id: channel.id,
            channel_name: channel_display_name(channel).to_owned(),
        },
        ChannelType::Direct | ChannelType::Group => {
            return ForwardEligibility::Blocked(ForwardBlockReason::DirectOrGroupChannel);
        }
    };
    ForwardEligibility::Allowed { privacy, permalink }
}

/// Returns eligible forwarding destinations matching `raw_query` under `privacy`.
///
/// - Under [`ForwardPrivacy::PrivateChannel`], hard-locks the destination list to the single
///   active source private channel entry (if present and non-archived).
/// - Under [`ForwardPrivacy::Public`], returns matching active joined channels, active DMs/GMs
///   (excluding archived channels and 1-on-1 DMs with deactivated users), followed by active
///   cached users without an existing 1-on-1 DM.
#[must_use]
pub fn filtered_forward_targets<'a, S: BuildHasher>(
    privacy: &ForwardPrivacy,
    entries: &'a [ChannelEntry],
    users: &'a HashMap<Uuid, User, S>,
    me_id: Option<Uuid>,
    raw_query: &str,
) -> Vec<ForwardTarget<'a>> {
    match privacy {
        ForwardPrivacy::PrivateChannel { channel_id, .. } => entries
            .iter()
            .find(|entry| entry.channel.id == *channel_id && !entry.channel.is_archived())
            .map(ForwardTarget::ExistingChannel)
            .into_iter()
            .collect(),
        ForwardPrivacy::Public => {
            let mut targets: Vec<ForwardTarget<'a>> = filtered_switcher_entries(entries, raw_query)
                .into_iter()
                .filter(|entry| is_forwardable_entry(entry, users, me_id))
                .map(ForwardTarget::ExistingChannel)
                .collect();
            let new_dms = dm_picker_candidates(&[], users, entries, me_id, raw_query)
                .into_iter()
                .filter(|candidate| candidate.existing_dm_id.is_none())
                .map(|candidate| ForwardTarget::NewDm(candidate.user));
            targets.extend(new_dms);
            targets
        }
    }
}

fn is_forwardable_entry<S: BuildHasher>(
    entry: &ChannelEntry,
    users: &HashMap<Uuid, User, S>,
    me_id: Option<Uuid>,
) -> bool {
    !entry.channel.is_archived() && !is_deactivated_dm(&entry.channel, me_id, users)
}

/// Assembles the forwarded post body by appending `permalink` after an optional `comment`.
///
/// Outer whitespace is trimmed from `comment`. When `comment` is empty or whitespace-only,
/// returns `permalink` alone; otherwise joins them with a blank line (`"\n\n"`).
#[must_use]
pub fn build_forwarded_message(comment: &str, permalink: &str) -> String {
    let trimmed = comment.trim();
    if trimmed.is_empty() {
        permalink.to_owned()
    } else {
        format!("{trimmed}\n\n{permalink}")
    }
}

/// Validates the assembled forwarded message (`comment` + `permalink`) against `max_post_size`
/// (`MaxPostSize`).
#[must_use]
pub fn check_forwarded_message_length(
    comment: &str,
    permalink: &str,
    max_post_size: usize,
) -> PostLengthStatus {
    let body = build_forwarded_message(comment, permalink);
    check_post_length(&body, max_post_size)
}

/// Builds a compact preview summary for a post being forwarded.
///
/// Prefers trimmed `post.message` when non-empty, falling back to a voice transcript via
/// [`post_voice_transcript_text`], then structured email or webhook attachment summary via
/// [`Post::fallback_summary`], and finally an empty string.
#[must_use]
pub fn build_forward_preview_summary(post: &Post) -> String {
    let trimmed = post.message.trim();
    if !trimmed.is_empty() {
        return trimmed.to_owned();
    }
    if let Some(transcript) = post_voice_transcript_text(post) {
        return transcript.into_owned();
    }
    post.fallback_summary()
        .map(|summary| summary.trim().to_owned())
        .filter(|summary| !summary.is_empty())
        .unwrap_or_default()
}
