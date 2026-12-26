//! Headless composer draft store, sorting, clear policy, and channel draft protection.

use std::{
    cmp::Reverse,
    collections::HashMap,
    time::{SystemTime, UNIX_EPOCH},
};

use kerm_chat_api::models::{draft::Draft, post::PostPriority};
use uuid::Uuid;

use crate::{
    domain::{DraftEntry, DraftKey},
    messages::normalize_scoped_priority,
};

/// Controls whether a successful post send should delete the target's saved draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftClearPolicy {
    /// Never delete a saved draft (e.g. `/msg` or `/me`).
    Keep,
    /// Delete the draft only if it still matches the snapshot captured at submit time
    /// or the sent message itself (e.g. flushed while in flight).
    IfUnchanged(Option<String>),
}

impl DraftClearPolicy {
    /// Returns `true` when `current` draft text should be cleared after sending `sent_message`.
    #[must_use]
    pub fn should_clear(&self, current: &str, sent_message: &str) -> bool {
        let Self::IfUnchanged(snapshot) = self else {
            return false;
        };
        snapshot.as_deref() == Some(current) || current.trim() == sent_message.trim()
    }
}

/// Action required by the caller after syncing a composer buffer against [`DraftStore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftSyncAction {
    /// No local or remote change is needed.
    None,
    /// Local draft changed; caller should persist `message` and `priority` remotely.
    Upsert {
        /// Draft markdown message body.
        message: String,
        /// Optional normalized message priority (`None` for standard or thread drafts).
        priority: Option<PostPriority>,
    },
    /// Local draft was removed; caller should delete it remotely (with rollback info).
    Delete(DraftEntry),
}

/// Headless store for active workspace channel and thread composer drafts.
#[derive(Debug, Default, Clone)]
pub struct DraftStore {
    entries: HashMap<DraftKey, DraftEntry>,
    /// Channel ID whose empty composer must not erase a saved draft (e.g. after `/msg` or `/me`).
    pub protected_channel_draft: Option<Uuid>,
}

impl DraftStore {
    /// Creates an empty [`DraftStore`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all stored drafts and any channel draft protection.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.protected_channel_draft = None;
    }

    /// Replaces all workspace drafts with active entries from `drafts`.
    pub fn set_from_api(&mut self, drafts: Vec<Draft>) {
        self.entries.clear();
        for draft in drafts {
            if draft.is_active_draft() {
                let entry = DraftEntry::from_api(draft);
                self.entries.insert(entry.key(), entry);
            }
        }
    }

    /// Returns `true` when there are no active drafts.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the number of stored drafts.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns the stored draft entry for `(channel_id, root_id)`, if any.
    #[must_use]
    pub fn get(&self, channel_id: Uuid, root_id: Option<Uuid>) -> Option<&DraftEntry> {
        self.entries.get(&(channel_id, root_id))
    }

    /// Returns `true` when `channel_id` has an active channel-level draft.
    #[must_use]
    pub fn has_channel_draft(&self, channel_id: Uuid) -> bool {
        self.entries.contains_key(&(channel_id, None))
    }

    /// Returns the stored draft message for `(channel_id, root_id)`, if any.
    #[must_use]
    pub fn message(&self, channel_id: Uuid, root_id: Option<Uuid>) -> Option<&str> {
        self.entries
            .get(&(channel_id, root_id))
            .map(|entry| entry.message.as_str())
    }

    /// Returns the stored draft entry if present and not awaiting a retryable failed delete.
    #[must_use]
    pub fn restorable_draft(&self, channel_id: Uuid, root_id: Option<Uuid>) -> Option<&DraftEntry> {
        self.entries
            .get(&(channel_id, root_id))
            .filter(|entry| !entry.delete_failed)
    }

    /// Returns the stored draft message if present and not awaiting a retryable failed delete.
    #[must_use]
    pub fn restorable_message(&self, channel_id: Uuid, root_id: Option<Uuid>) -> Option<&str> {
        self.restorable_draft(channel_id, root_id)
            .map(|entry| entry.message.as_str())
    }

    /// Returns `true` when `(channel_id, root_id)` is a restored draft pending retryable deletion.
    #[must_use]
    pub fn is_failed_delete(&self, channel_id: Uuid, root_id: Option<Uuid>) -> bool {
        self.entries
            .get(&(channel_id, root_id))
            .is_some_and(|entry| entry.delete_failed)
    }

    /// Updates or inserts a local draft when `message` or normalized `priority` differs from the
    /// stored value. Returns `true` if the stored draft changed.
    pub fn upsert_local(
        &mut self,
        channel_id: Uuid,
        root_id: Option<Uuid>,
        message: String,
        priority: Option<PostPriority>,
    ) -> bool {
        self.upsert_local_at((channel_id, root_id), message, priority, current_unix_ms())
    }

    /// Deterministic variant of [`Self::upsert_local`] taking an explicit Unix millisecond timestamp.
    pub fn upsert_local_at(
        &mut self,
        key: DraftKey,
        message: String,
        priority: Option<PostPriority>,
        update_at: u64,
    ) -> bool {
        let (channel_id, root_id) = key;
        let priority = normalize_scoped_priority(root_id, priority);
        if self.entries.get(&key).is_some_and(|existing| {
            !existing.delete_failed && existing.message == message && existing.priority == priority
        }) {
            return false;
        }
        self.entries.insert(
            key,
            DraftEntry {
                channel_id,
                root_id,
                message,
                priority,
                update_at,
                delete_failed: false,
            },
        );
        true
    }

    /// Removes and returns a local draft if present.
    pub fn take_local(&mut self, channel_id: Uuid, root_id: Option<Uuid>) -> Option<DraftEntry> {
        self.entries.remove(&(channel_id, root_id))
    }

    /// Restores a draft entry whose server deletion failed unless a newer draft already exists.
    /// Returns `true` when the entry was restored.
    pub fn restore_failed_delete(&mut self, entry: DraftEntry) -> bool {
        let key = entry.key();
        if self.entries.contains_key(&key) {
            return false;
        }
        self.entries.insert(key, entry);
        true
    }

    /// Removes and returns the stored draft if `policy` permits clearing it for `sent_message`.
    pub fn take_if_unchanged(
        &mut self,
        channel_id: Uuid,
        root_id: Option<Uuid>,
        policy: &DraftClearPolicy,
        sent_message: &str,
    ) -> Option<DraftEntry> {
        let current = self.message(channel_id, root_id)?;
        if policy.should_clear(current, sent_message) {
            self.take_local(channel_id, root_id)
        } else {
            None
        }
    }

    /// Syncs a channel-level composer value and optional priority, respecting
    /// `protected_channel_draft`.
    pub fn sync_channel_value(
        &mut self,
        channel_id: Uuid,
        text: &str,
        priority: Option<PostPriority>,
    ) -> DraftSyncAction {
        if text.trim().is_empty() && self.protected_channel_draft == Some(channel_id) {
            return DraftSyncAction::None;
        }
        self.protected_channel_draft = None;
        self.sync_value(channel_id, None, text, priority)
    }

    /// Syncs a channel or thread composer value and optional priority into local draft state.
    pub fn sync_value(
        &mut self,
        channel_id: Uuid,
        root_id: Option<Uuid>,
        text: &str,
        priority: Option<PostPriority>,
    ) -> DraftSyncAction {
        if text.trim().is_empty() {
            if self.is_failed_delete(channel_id, root_id) {
                return DraftSyncAction::None;
            }
            return self
                .take_local(channel_id, root_id)
                .map_or(DraftSyncAction::None, DraftSyncAction::Delete);
        }
        let normalized = normalize_scoped_priority(root_id, priority);
        if !self.upsert_local(channel_id, root_id, text.to_owned(), normalized.clone()) {
            return DraftSyncAction::None;
        }
        DraftSyncAction::Upsert {
            message: text.to_owned(),
            priority: normalized,
        }
    }

    /// Returns all stored drafts sorted by `update_at` descending, then `(channel_id, root_id)`.
    #[must_use]
    pub fn sorted_entries(&self) -> Vec<DraftEntry> {
        let mut sorted: Vec<DraftEntry> = self.entries.values().cloned().collect();
        sorted.sort_by_key(|d| (Reverse(d.update_at), d.channel_id, d.root_id));
        sorted
    }
}

fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::post::{PostPriority, PostPriorityLevel};
    use uuid::Uuid;

    use super::{DraftClearPolicy, DraftStore, DraftSyncAction};

    #[test]
    fn protected_channel_draft_prevents_empty_flush_delete() {
        let ch = Uuid::from_u128(1);
        let mut store = DraftStore::new();
        assert!(store.upsert_local_at((ch, None), "keep me".to_owned(), None, 100));
        store.protected_channel_draft = Some(ch);

        assert_eq!(
            store.sync_channel_value(ch, "   ", None),
            DraftSyncAction::None
        );
        assert_eq!(store.message(ch, None), Some("keep me"));

        assert_eq!(
            store.sync_channel_value(ch, "updated", None),
            DraftSyncAction::Upsert {
                message: "updated".to_owned(),
                priority: None,
            }
        );
        assert_eq!(store.protected_channel_draft, None);
    }

    #[test]
    fn clear_policy_and_sorting_behave_deterministically() {
        let ch1 = Uuid::from_u128(1);
        let ch2 = Uuid::from_u128(2);
        let mut store = DraftStore::new();
        store.upsert_local_at((ch1, None), "older".to_owned(), None, 10);
        store.upsert_local_at((ch2, None), "newer".to_owned(), None, 20);

        let sorted = store.sorted_entries();
        assert_eq!(
            sorted.iter().map(|d| d.channel_id).collect::<Vec<_>>(),
            vec![ch2, ch1]
        );

        let keep = DraftClearPolicy::Keep;
        assert!(store.take_if_unchanged(ch2, None, &keep, "newer").is_none());

        let unchanged = DraftClearPolicy::IfUnchanged(Some("newer".to_owned()));
        assert!(
            store
                .take_if_unchanged(ch2, None, &unchanged, "newer")
                .is_some()
        );
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn sync_triggers_upsert_when_priority_changes_and_normalizes_flags() {
        let ch = Uuid::from_u128(10);
        let mut store = DraftStore::new();
        let important_raw = PostPriority {
            priority: PostPriorityLevel::Important,
            requested_ack: true,
            persistent_notifications: true,
        };
        let important = PostPriority {
            priority: PostPriorityLevel::Important,
            requested_ack: true,
            persistent_notifications: false,
        };

        assert_eq!(
            store.sync_channel_value(ch, "deploy soon", None),
            DraftSyncAction::Upsert {
                message: "deploy soon".to_owned(),
                priority: None,
            }
        );
        // Standard priority normalizes to None -> no-op.
        assert_eq!(
            store.sync_channel_value(
                ch,
                "deploy soon",
                Some(PostPriority {
                    priority: PostPriorityLevel::Standard,
                    requested_ack: true,
                    persistent_notifications: false,
                })
            ),
            DraftSyncAction::None
        );
        // Priority-only change triggers Upsert with normalized flags; identical sync is a no-op.
        assert_eq!(
            store.sync_channel_value(ch, "deploy soon", Some(important_raw)),
            DraftSyncAction::Upsert {
                message: "deploy soon".to_owned(),
                priority: Some(important.clone()),
            }
        );
        assert_eq!(
            store.sync_channel_value(ch, "deploy soon", Some(important)),
            DraftSyncAction::None
        );
    }

    #[test]
    fn restorable_draft_returns_priority_and_empty_text_deletes_even_with_priority() {
        let ch = Uuid::from_u128(10);
        let mut store = DraftStore::new();
        let urgent = PostPriority {
            priority: PostPriorityLevel::Urgent,
            requested_ack: true,
            persistent_notifications: true,
        };

        assert_eq!(
            store.sync_channel_value(ch, "outage", Some(urgent.clone())),
            DraftSyncAction::Upsert {
                message: "outage".to_owned(),
                priority: Some(urgent.clone()),
            }
        );
        assert!(
            store
                .restorable_draft(ch, None)
                .is_some_and(|d| d.message == "outage" && d.priority == Some(urgent.clone()))
        );
        // Clearing priority while keeping text triggers Upsert with None.
        assert_eq!(
            store.sync_channel_value(ch, "outage", None),
            DraftSyncAction::Upsert {
                message: "outage".to_owned(),
                priority: None,
            }
        );
        // Clearing text deletes draft even if a priority is passed (no textless drafts).
        assert!(matches!(
            store.sync_channel_value(ch, "   ", Some(urgent)),
            DraftSyncAction::Delete(_)
        ));
        assert!(store.restorable_draft(ch, None).is_none());
    }

    #[test]
    fn thread_draft_strips_priority_and_failed_delete_is_not_restorable() {
        let ch = Uuid::from_u128(11);
        let root = Uuid::from_u128(12);
        let mut store = DraftStore::new();
        let urgent = PostPriority {
            priority: PostPriorityLevel::Urgent,
            requested_ack: true,
            persistent_notifications: true,
        };

        assert_eq!(
            store.sync_value(ch, Some(root), "thread reply", Some(urgent)),
            DraftSyncAction::Upsert {
                message: "thread reply".to_owned(),
                priority: None,
            }
        );
        assert_eq!(
            store
                .restorable_draft(ch, Some(root))
                .and_then(|d| d.priority.clone()),
            None
        );

        let mut failed =
            store
                .take_local(ch, Some(root))
                .unwrap_or_else(|| crate::domain::DraftEntry {
                    channel_id: ch,
                    root_id: Some(root),
                    message: String::new(),
                    priority: None,
                    update_at: 0,
                    delete_failed: false,
                });
        failed.delete_failed = true;
        assert!(store.restore_failed_delete(failed));
        assert!(store.restorable_draft(ch, Some(root)).is_none());
    }

    fn sample_api_draft(
        ch: u128,
        root: Option<u128>,
        msg: &str,
        priority: Option<PostPriority>,
    ) -> kerm_chat_api::models::draft::Draft {
        kerm_chat_api::models::draft::Draft {
            id: None,
            user_id: Uuid::from_u128(1),
            channel_id: Uuid::from_u128(ch),
            root_id: root.map(Uuid::from_u128),
            message: msg.to_owned(),
            create_at: 10,
            update_at: 20,
            delete_at: None,
            scheduled_at: None,
            file_ids: Vec::new(),
            props: std::collections::BTreeMap::new(),
            priority,
        }
    }

    #[test]
    fn set_from_api_normalizes_channel_priority_strips_thread_and_skips_textless() {
        let all_flags = |level| {
            Some(PostPriority {
                priority: level,
                requested_ack: true,
                persistent_notifications: true,
            })
        };
        let mut store = DraftStore::new();
        store.set_from_api(vec![
            sample_api_draft(10, None, "imp", all_flags(PostPriorityLevel::Important)),
            sample_api_draft(11, None, "std", all_flags(PostPriorityLevel::Standard)),
            sample_api_draft(12, Some(99), "reply", all_flags(PostPriorityLevel::Urgent)),
            sample_api_draft(13, None, "   ", all_flags(PostPriorityLevel::Urgent)),
        ]);

        assert_eq!(store.len(), 3);
        assert_eq!(
            store
                .get(Uuid::from_u128(10), None)
                .and_then(|d| d.priority.clone()),
            Some(PostPriority {
                priority: PostPriorityLevel::Important,
                requested_ack: true,
                persistent_notifications: false,
            })
        );
        assert_eq!(
            store
                .get(Uuid::from_u128(11), None)
                .and_then(|d| d.priority.clone()),
            None
        );
        assert_eq!(
            store
                .get(Uuid::from_u128(12), Some(Uuid::from_u128(99)))
                .and_then(|d| d.priority.clone()),
            None
        );
        assert!(store.get(Uuid::from_u128(13), None).is_none());
    }
}
