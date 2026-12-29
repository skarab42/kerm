//! Thread-safe in-memory workspace state and Pusher broadcast hub.

mod channel_info;
mod conferences;
mod edit_history;
mod extras;
mod move_thread;
mod posts;
mod threads;
mod users;
mod workspace;

use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, PoisonError, RwLock},
};

use kerm_chat_api::models::{
    post::PostPriority,
    user::{CustomStatus, PresenceState},
};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;
use uuid::Uuid;

pub(crate) use self::{
    channel_info::{ChannelGroupRecord, ChannelRosterEntry, PendingGuestRecord},
    conferences::ConferenceRecord,
    extras::{ChannelSearchParams, FileInfoRecord, ReminderRecord},
    move_thread::MoveThreadError,
    posts::{NewPostInput, PostsPageParams},
    threads::ThreadsFilter,
    workspace::{UpdateCategoryInput, UpsertDraftInput},
};
use crate::seed;

/// Outbound Pusher event fanned out to subscribed WebSocket clients.
#[derive(Debug, Clone)]
pub(crate) struct PusherBroadcast {
    /// Target Pusher channel (e.g. `private-team.<team_id>` or `presence-channel.<channel_id>`).
    pub(crate) channel: String,
    /// Pusher event name (e.g. `posted`, `post_edited`, `post_deleted`, `reaction_added`).
    pub(crate) event: String,
    /// JSON event payload (encoded as JSON string on the Pusher wire).
    pub(crate) data: Value,
}

/// Serializable user profile stored in the demo workspace.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct UserRecord {
    pub(crate) id: Uuid,
    pub(crate) user_id: u64,
    pub(crate) username: String,
    pub(crate) email: String,
    pub(crate) first_name: String,
    pub(crate) last_name: String,
    pub(crate) nickname: String,
    pub(crate) locale: String,
    pub(crate) is_bot: bool,
    pub(crate) delete_at: u64,
    pub(crate) props: BTreeMap<String, Value>,
}

/// Serializable presence status for a user.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct StatusRecord {
    pub(crate) user_id: Uuid,
    pub(crate) status: PresenceState,
    pub(crate) manual: bool,
    pub(crate) last_activity_at: u64,
}

/// Serializable channel record.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ChannelRecord {
    pub(crate) id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) team_id: Option<Uuid>,
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) display_name: String,
    pub(crate) name: String,
    pub(crate) header: String,
    pub(crate) purpose: String,
    pub(crate) last_post_at: u64,
    pub(crate) last_root_post_at: u64,
    pub(crate) total_msg_count: u64,
    pub(crate) total_msg_count_root: u64,
    pub(crate) creator_id: Uuid,
    pub(crate) delete_at: u64,
}

/// Serializable channel membership snapshot for the current user.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct MemberRecord {
    pub(crate) channel_id: Uuid,
    pub(crate) user_id: Uuid,
    pub(crate) last_viewed_at: u64,
    pub(crate) msg_count: u64,
    pub(crate) mention_count: u64,
    pub(crate) msg_count_root: u64,
    pub(crate) mention_count_root: u64,
    pub(crate) urgent_mention_count: u64,
    pub(crate) notify_props: BTreeMap<String, Value>,
}

/// Serializable sidebar category record.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct CategoryRecord {
    pub(crate) id: String,
    pub(crate) user_id: Uuid,
    pub(crate) team_id: Uuid,
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) display_name: String,
    pub(crate) channel_ids: Vec<Uuid>,
    pub(crate) muted: bool,
    pub(crate) collapsed: bool,
}

/// Serializable emoji reaction record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct ReactionRecord {
    pub(crate) user_id: Uuid,
    pub(crate) post_id: Uuid,
    pub(crate) emoji_name: String,
    pub(crate) create_at: u64,
}

/// Serializable structured metadata attached to a post.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct PostMetadataRecord {
    pub(crate) embeds: Vec<Value>,
    pub(crate) files: Vec<Value>,
    pub(crate) reactions: Vec<ReactionRecord>,
}

/// Serializable chat post record.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PostRecord {
    pub(crate) id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) user_id: Uuid,
    pub(crate) root_id: String,
    pub(crate) original_id: String,
    pub(crate) message: String,
    #[serde(rename = "type")]
    pub(crate) kind: String,
    pub(crate) create_at: u64,
    pub(crate) update_at: u64,
    pub(crate) edit_at: u64,
    pub(crate) delete_at: u64,
    pub(crate) is_pinned: bool,
    pub(crate) reply_count: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) last_reply_at: Option<u64>,
    pub(crate) file_ids: Vec<String>,
    pub(crate) props: BTreeMap<String, Value>,
    pub(crate) metadata: PostMetadataRecord,
}

/// Serializable composer draft record.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct DraftRecord {
    pub(crate) id: Uuid,
    pub(crate) user_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) root_id: String,
    pub(crate) message: String,
    pub(crate) create_at: u64,
    pub(crate) update_at: u64,
    pub(crate) delete_at: u64,
    pub(crate) file_ids: Vec<String>,
    pub(crate) props: BTreeMap<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) priority: Option<PostPriority>,
}

/// Serializable custom emoji record.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct CustomEmojiRecord {
    pub(crate) id: String,
    pub(crate) name: String,
}

/// Per-thread tracking state for the CRT Threads inbox.
#[derive(Debug, Clone)]
pub(crate) struct ThreadState {
    pub(crate) following: bool,
    pub(crate) last_viewed_at: u64,
    pub(crate) unread_replies: u64,
    pub(crate) unread_mentions: u64,
}

/// Full mutable in-memory state of the demo workspace.
#[derive(Debug)]
pub(crate) struct MockState {
    pub(crate) team_id: Uuid,
    pub(crate) team_name: String,
    pub(crate) team_display_name: String,
    pub(crate) me_id: Uuid,
    pub(crate) users: BTreeMap<Uuid, UserRecord>,
    pub(crate) statuses: BTreeMap<Uuid, StatusRecord>,
    pub(crate) channels: BTreeMap<Uuid, ChannelRecord>,
    pub(crate) members: BTreeMap<Uuid, MemberRecord>,
    pub(crate) channel_roster: BTreeMap<Uuid, Vec<ChannelRosterEntry>>,
    pub(crate) channel_groups: BTreeMap<Uuid, Vec<ChannelGroupRecord>>,
    pub(crate) pending_guests: Vec<PendingGuestRecord>,
    pub(crate) categories: Vec<CategoryRecord>,
    pub(crate) category_order: Vec<String>,
    pub(crate) posts: BTreeMap<Uuid, PostRecord>,
    pub(crate) post_edit_history: BTreeMap<Uuid, Vec<PostRecord>>,
    pub(crate) files: Vec<FileInfoRecord>,
    pub(crate) reminders: Vec<ReminderRecord>,
    pub(crate) drafts: Vec<DraftRecord>,
    pub(crate) threads: BTreeMap<Uuid, ThreadState>,
    pub(crate) flagged_posts: HashSet<Uuid>,
    pub(crate) custom_emojis: Vec<CustomEmojiRecord>,
    pub(crate) conferences: BTreeMap<String, ConferenceRecord>,
    pub(crate) next_seq: u128,
    pub(crate) clock_ms: u64,
}

impl MockState {
    pub(crate) const fn next_id(&mut self) -> Uuid {
        self.next_seq = self.next_seq.saturating_add(1);
        Uuid::from_u128(self.next_seq)
    }

    pub(crate) const fn next_timestamp_ms(&mut self) -> u64 {
        self.clock_ms = self.clock_ms.saturating_add(1_000);
        self.clock_ms
    }

    pub(crate) fn team_channel_name(&self) -> String {
        format!("private-team.{}", self.team_id)
    }
}

/// Shared handle to the demo store and Pusher broadcast channel.
#[derive(Debug, Clone)]
pub(crate) struct MockStore {
    state: Arc<RwLock<MockState>>,
    events_tx: broadcast::Sender<PusherBroadcast>,
}

impl MockStore {
    pub(crate) fn new_seeded() -> Self {
        let (events_tx, _) = broadcast::channel(256);
        Self {
            state: Arc::new(RwLock::new(seed::build_mock_state())),
            events_tx,
        }
    }

    pub(crate) fn subscribe_events(&self) -> broadcast::Receiver<PusherBroadcast> {
        self.events_tx.subscribe()
    }

    pub(crate) fn broadcast(&self, event: PusherBroadcast) {
        if self.events_tx.send(event).is_err() {
            tracing::debug!("no active demo WebSocket subscribers for broadcast event");
        }
    }

    pub(crate) fn read<R>(&self, f: impl FnOnce(&MockState) -> R) -> R {
        f(&self.state.read().unwrap_or_else(PoisonError::into_inner))
    }

    pub(crate) fn write<R>(&self, f: impl FnOnce(&mut MockState) -> R) -> R {
        f(&mut self.state.write().unwrap_or_else(PoisonError::into_inner))
    }

    pub(crate) fn broadcast_typing(&self, channel_id: Uuid, user_id: Uuid) {
        let data = json!({
            "action": "client-user_typing",
            "seq": 1,
            "data": {
                "channel_id": channel_id,
                "parent_id": "",
                "user_id": user_id,
            }
        });
        self.broadcast(PusherBroadcast {
            channel: format!("presence-channel.{channel_id}"),
            event: "client-user_typing".to_owned(),
            data,
        });
    }

    pub(crate) fn set_custom_status(&self, status: Option<&CustomStatus>) {
        let (team_channel, me_id) = self.write(|state| {
            if let Some(me) = state.users.get_mut(&state.me_id) {
                match status {
                    Some(custom) => match serde_json::to_string(custom) {
                        Ok(encoded) => {
                            me.props
                                .insert("customStatus".to_owned(), Value::String(encoded));
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "failed to serialize demo custom status");
                        }
                    },
                    None => {
                        me.props.remove("customStatus");
                    }
                }
            }
            (state.team_channel_name(), state.me_id)
        });
        self.broadcast(PusherBroadcast {
            channel: team_channel,
            event: "custom_status_changed".to_owned(),
            data: json!({ "user_id": me_id }),
        });
    }
}

pub(crate) fn canonical_dm_name(a: Uuid, b: Uuid) -> String {
    let a_str = a.to_string();
    let b_str = b.to_string();
    if a_str <= b_str {
        format!("{a_str}__{b_str}")
    } else {
        format!("{b_str}__{a_str}")
    }
}

pub(crate) fn to_json_value<T: Serialize>(value: &T, kind: &'static str) -> Option<Value> {
    match serde_json::to_value(value) {
        Ok(val) => Some(val),
        Err(err) => {
            tracing::warn!(kind, error = %err, "failed to serialize demo record");
            None
        }
    }
}

pub(crate) fn retain_removed<T>(items: &mut Vec<T>, keep: impl FnMut(&T) -> bool) -> bool {
    let before = items.len();
    items.retain(keep);
    items.len() != before
}

pub(crate) fn serialize_or_empty<T: Serialize>(value: Option<&T>) -> Value {
    value
        .and_then(|v| to_json_value(v, "record"))
        .unwrap_or_else(|| json!({}))
}
