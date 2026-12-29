//! Post edit-history snapshot, lookup, restore-version, and post-info operations on [`MockStore`].

use serde_json::{Value, json};
use uuid::Uuid;

use super::{MockState, MockStore, PostRecord, PusherBroadcast, to_json_value};

/// Records a snapshot of `previous` in `state.post_edit_history` under `previous.id` with a fresh
/// revision UUID and `original_id = previous.id`.
pub(super) fn snapshot_post_revision(state: &mut MockState, previous: &PostRecord) {
    let mut revision = previous.clone();
    revision.id = state.next_id();
    revision.original_id = previous.id.to_string();
    state
        .post_edit_history
        .entry(previous.id)
        .or_default()
        .push(revision);
}

impl MockStore {
    /// Returns the edit-history revision list (`[live_post, newest_rev, ..., oldest_rev]`) for
    /// `post_id`, or `None` if the post does not exist or has been deleted.
    pub(crate) fn get_post_edit_history(&self, post_id: Uuid) -> Option<Value> {
        self.read(|state| {
            let live = state.posts.get(&post_id).filter(|p| p.delete_at == 0)?;
            let mut revisions: Vec<&PostRecord> = vec![live];
            if let Some(history) = state.post_edit_history.get(&post_id) {
                revisions.extend(history.iter().rev());
            }
            to_json_value(&revisions, "post_edit_history")
        })
    }

    /// Snapshots the current live post into edit history, restores `message` from `version_id`,
    /// updates `edit_at`/`update_at`, broadcasts `post_edited` over Pusher, and returns the
    /// updated live post JSON.
    pub(crate) fn restore_post_version(&self, post_id: Uuid, version_id: Uuid) -> Option<Value> {
        let (post, team_channel) = self.write(|state| {
            let previous = state
                .posts
                .get(&post_id)
                .filter(|p| p.delete_at == 0)?
                .clone();
            let restored_message = state
                .post_edit_history
                .get(&post_id)?
                .iter()
                .find(|rev| rev.id == version_id)?
                .message
                .clone();

            snapshot_post_revision(state, &previous);
            let ts = state.next_timestamp_ms();
            let live = state.posts.get_mut(&post_id)?;
            live.message = restored_message;
            live.edit_at = ts;
            live.update_at = ts;
            Some((live.clone(), state.team_channel_name()))
        })?;

        let post_val = to_json_value(&post, "post")?;
        self.broadcast(PusherBroadcast {
            channel: team_channel,
            event: "post_edited".to_owned(),
            data: json!({
                "channel_id": post.channel_id,
                "post": post_val.to_string(),
            }),
        });
        Some(post_val)
    }

    /// Returns live post metadata (`GET /api/v4/posts/:postId/info`), matching [`Self::get_post`]
    /// for non-deleted posts.
    pub(crate) fn get_post_info(&self, post_id: Uuid) -> Option<Value> {
        self.get_post(post_id)
    }
}
