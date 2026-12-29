//! Channel timeline, post mutation, reminder, pin, acknowledgement, and forward result actions.

use kerm_chat_api::{
    ReminderTarget, Subdomain,
    models::{
        post::{Post, PostAcknowledgement, PostList, Reaction},
        user::User,
    },
};
use kerm_chat_core::{
    edit_history::PostRevision,
    loader::{ForwardedPostOutcome, LoadError, LoadedReminders},
};
use uuid::Uuid;

use super::SentPost;
use crate::action::drafts::DraftDeleteFailure;

/// Channel timeline, post mutation, and reaction result actions.
#[derive(Debug)]
pub(crate) enum PostAction {
    ChannelLoaded {
        channel_id: Uuid,
        request_id: u64,
        posts: PostList,
        users: Vec<User>,
        reset_scroll: bool,
        is_around: bool,
    },
    OlderLoaded {
        channel_id: Uuid,
        request_id: u64,
        posts: PostList,
        users: Vec<User>,
    },
    OlderFailed {
        channel_id: Uuid,
        request_id: u64,
        message: String,
    },
    NewerLoaded {
        channel_id: Uuid,
        request_id: u64,
        posts: PostList,
        users: Vec<User>,
    },
    NewerFailed {
        channel_id: Uuid,
        request_id: u64,
        message: String,
    },
    Sent {
        generation: u64,
        sent: Box<SentPost>,
    },
    Updated(Box<Post>),
    Deleted {
        channel_id: Uuid,
        post_id: Uuid,
    },
    ReactionAdded(Reaction),
    ReactionRemoved {
        post_id: Uuid,
        user_id: Uuid,
        emoji_name: String,
    },
    DraftDeleteFailed(Box<DraftDeleteFailure>),
    ForJumpLoaded {
        generation: u64,
        result: Result<Box<Post>, String>,
    },
    ReminderSet {
        generation: u64,
        post_id: Uuid,
        target: ReminderTarget,
        result: Result<(), LoadError>,
    },
    RemindersLoaded {
        generation: u64,
        result: Result<Box<LoadedReminders>, LoadError>,
    },
    ReminderDeleted {
        generation: u64,
        reminder_id: Uuid,
        result: Result<(), LoadError>,
    },
    MarkedUnread {
        generation: u64,
        subdomain: Subdomain,
        team_id: Uuid,
    },
    MarkUnreadFailed {
        generation: u64,
        channel_id: Uuid,
        prev_unread_divider_at: Option<u64>,
        message: String,
    },
    MarkAllReadCompleted {
        generation: u64,
        failed_count: usize,
    },
    SetPinnedSucceeded {
        generation: u64,
        request_id: u64,
        post_id: Uuid,
    },
    /// `(generation, request_id, post_id, localized_error_message)`.
    SetPinnedFailed(u64, u64, Uuid, String),
    PinnedLoaded {
        generation: u64,
        request_id: u64,
        channel_id: Uuid,
        posts: PostList,
        users: Vec<User>,
    },
    /// `(generation, request_id, channel_id, localized_error_message)`.
    PinnedFailed(u64, u64, Uuid, String),
    /// Result of acknowledging (`Ok(Some(ack))`) or unacknowledging (`Ok(None)`) a post.
    AcknowledgementCompleted {
        generation: u64,
        request_id: u64,
        post_id: Uuid,
        user_id: Uuid,
        result: Result<Option<PostAcknowledgement>, String>,
    },
    /// Post was successfully forwarded to a channel or newly created 1-on-1 DM.
    Forwarded {
        generation: u64,
        request_id: u64,
        target_label: String,
        outcome: Box<ForwardedPostOutcome>,
    },
    /// Forwarding a post failed with a localized error message.
    ForwardFailed {
        generation: u64,
        request_id: u64,
        message: String,
    },
    /// Thread was successfully moved to another channel.
    ThreadMoved {
        generation: u64,
        request_id: u64,
        root_post_id: Uuid,
        source_channel_id: Uuid,
        target_channel_id: Uuid,
        target_label: String,
    },
    /// Moving a thread failed with a localized error message.
    MoveThreadFailed {
        generation: u64,
        request_id: u64,
        message: String,
    },
    /// Edit history revisions loaded (or failed) for a post.
    EditHistoryLoaded {
        generation: u64,
        request_id: u64,
        post_id: Uuid,
        result: Result<Vec<PostRevision>, String>,
    },
    /// Historical post version restore completed (or failed).
    VersionRestored {
        generation: u64,
        request_id: u64,
        post_id: Uuid,
        version_number: usize,
        result: Result<Box<Post>, String>,
    },
}
