//! Mock `move_thread` operation emitting `system_wrangler` posts.

use std::collections::BTreeMap;

use kerm_chat_api::models::post::WRANGLER_POST_TYPE;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    MockState, MockStore, PostMetadataRecord, PostRecord, PusherBroadcast,
    posts::{parse_optional_root_id, update_channel_and_thread_counters},
    to_json_value,
};

/// Domain errors returned by [`MockStore::move_thread`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoveThreadError {
    /// Target post does not exist or has been deleted.
    PostNotFound,
    /// Target channel does not exist or has been deleted.
    ChannelNotFound,
    /// Target channel is not a distinct public (`O`) or private (`P`) channel.
    InvalidTargetChannel,
}

impl MockStore {
    pub(crate) fn move_thread(
        &self,
        post_id: Uuid,
        target_channel_id: Uuid,
    ) -> Result<(), MoveThreadError> {
        let (source_post, target_post, team_channel) = self.write(|state| {
            let source_post = state
                .posts
                .get(&post_id)
                .filter(|post| post.delete_at == 0)
                .ok_or(MoveThreadError::PostNotFound)?;
            let source_channel_id = source_post.channel_id;
            let root_id = parse_optional_root_id(&source_post.root_id).unwrap_or(source_post.id);

            let target_channel = state
                .channels
                .get(&target_channel_id)
                .filter(|ch| ch.delete_at == 0)
                .ok_or(MoveThreadError::ChannelNotFound)?;
            let is_valid_kind = matches!(target_channel.kind.as_str(), "O" | "P");
            if !is_valid_kind || target_channel_id == source_channel_id {
                return Err(MoveThreadError::InvalidTargetChannel);
            }

            let root_str = root_id.to_string();
            let moved_ids: Vec<Uuid> = state
                .posts
                .values()
                .filter(|p| p.delete_at == 0 && (p.id == root_id || p.root_id == root_str))
                .map(|p| p.id)
                .collect();

            let move_ts = state.next_timestamp_ms();
            for id in &moved_ids {
                if let Some(post) = state.posts.get_mut(id) {
                    post.channel_id = target_channel_id;
                    post.update_at = move_ts;
                }
            }

            let moved_count = moved_ids.len() as u64;
            let source_wrangler =
                insert_source_wrangler_post(state, source_channel_id, root_id, moved_count);
            let target_wrangler = insert_target_wrangler_post(state, target_channel_id, root_id);
            Ok((source_wrangler, target_wrangler, state.team_channel_name()))
        })?;

        for post in [source_post, target_post] {
            if let Some(post_val) = to_json_value(&post, "wrangler_post") {
                self.broadcast(PusherBroadcast {
                    channel: team_channel.clone(),
                    event: "posted".to_owned(),
                    data: json!({
                        "channel_id": post.channel_id,
                        "post": post_val.to_string(),
                    }),
                });
            }
        }
        Ok(())
    }
}

fn insert_source_wrangler_post(
    state: &mut MockState,
    source_channel_id: Uuid,
    root_id: Uuid,
    moved_count: u64,
) -> PostRecord {
    let translation_id = if moved_count > 1 {
        "app.post.move_thread_command.channel.multiple_messages"
    } else {
        "app.post.move_thread_command.channel.one_message"
    };
    let message = if moved_count > 1 {
        format!("A thread with {moved_count} messages was moved to another channel.")
    } else {
        "A message was moved to another channel.".to_owned()
    };
    let permalink = format!(
        "https://{}.kchat.infomaniak.com/{}/pl/{root_id}",
        state.team_name, state.team_name
    );
    let mut props = BTreeMap::new();
    props.insert(
        "TranslationID".to_owned(),
        Value::String(translation_id.to_owned()),
    );
    props.insert("NumMessages".to_owned(), Value::from(moved_count));
    props.insert("MovedThreadPermalink".to_owned(), Value::String(permalink));

    insert_wrangler_post(state, source_channel_id, None, message, props)
}

fn insert_target_wrangler_post(
    state: &mut MockState,
    target_channel_id: Uuid,
    root_id: Uuid,
) -> PostRecord {
    let mut props = BTreeMap::new();
    props.insert(
        "TranslationID".to_owned(),
        Value::String("app.post.move_thread.from_another_channel".to_owned()),
    );
    insert_wrangler_post(
        state,
        target_channel_id,
        Some(root_id),
        "This thread was moved from another channel.".to_owned(),
        props,
    )
}

fn insert_wrangler_post(
    state: &mut MockState,
    channel_id: Uuid,
    root_id: Option<Uuid>,
    message: String,
    props: BTreeMap<String, Value>,
) -> PostRecord {
    let id = state.next_id();
    let ts = state.next_timestamp_ms();
    let me_id = state.me_id;
    let is_root = root_id.is_none();
    let post = PostRecord {
        id,
        channel_id,
        user_id: me_id,
        root_id: root_id.map_or_default(|r| r.to_string()),
        original_id: String::new(),
        message,
        kind: WRANGLER_POST_TYPE.to_owned(),
        create_at: ts,
        update_at: ts,
        edit_at: 0,
        delete_at: 0,
        is_pinned: false,
        reply_count: 0,
        last_reply_at: None,
        file_ids: Vec::new(),
        props,
        metadata: PostMetadataRecord::default(),
    };
    state.posts.insert(id, post.clone());
    update_channel_and_thread_counters(state, channel_id, root_id, ts, is_root);
    post
}
