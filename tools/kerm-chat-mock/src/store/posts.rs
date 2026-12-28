//! Post CRUD, pagination, and reaction operations on [`MockStore`].

use std::collections::BTreeMap;

use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    MockState, MockStore, PostMetadataRecord, PostRecord, PusherBroadcast, ReactionRecord,
    ThreadState, threads::build_post_list_json, to_json_value,
};

/// Parameters for paginating channel posts.
#[derive(Debug, Default)]
pub(crate) struct PostsPageParams {
    pub(crate) before: Option<Uuid>,
    pub(crate) after: Option<Uuid>,
    pub(crate) around: Option<Uuid>,
    pub(crate) per_page: usize,
}

/// Parameters for creating a new post.
#[derive(Debug)]
pub(crate) struct NewPostInput {
    pub(crate) channel_id: Uuid,
    pub(crate) message: String,
    pub(crate) root_id: Option<Uuid>,
    pub(crate) file_ids: Vec<String>,
}

impl MockStore {
    pub(crate) fn list_channel_posts(&self, channel_id: Uuid, params: &PostsPageParams) -> Value {
        self.read(|state| {
            let mut all = collect_channel_posts(state, channel_id);
            all.sort_by(|a, b| b.create_at.cmp(&a.create_at).then_with(|| b.id.cmp(&a.id)));
            let limit = params.per_page.clamp(1, 200);
            let slice = slice_posts_page(&all, params, limit);
            build_post_list_json(slice, &all)
        })
    }

    pub(crate) fn get_post(&self, post_id: Uuid) -> Option<Value> {
        self.read(|state| {
            state
                .posts
                .get(&post_id)
                .filter(|post| post.delete_at == 0)
                .and_then(|post| to_json_value(post, "post"))
        })
    }

    pub(crate) fn get_post_thread(&self, post_id: Uuid) -> Option<Value> {
        self.read(|state| {
            let target = state.posts.get(&post_id).filter(|p| p.delete_at == 0)?;
            let root_id = parse_optional_root_id(&target.root_id).unwrap_or(target.id);
            let root_str = root_id.to_string();
            let mut list: Vec<&PostRecord> = state
                .posts
                .values()
                .filter(|p| p.delete_at == 0 && (p.id == root_id || p.root_id == root_str))
                .collect();
            list.sort_by(|a, b| b.create_at.cmp(&a.create_at).then_with(|| b.id.cmp(&a.id)));
            Some(build_post_list_json(&list, &list))
        })
    }

    pub(crate) fn create_post(&self, input: NewPostInput) -> Option<Value> {
        let (post, team_channel) = self.write(|state| {
            if !state.channels.contains_key(&input.channel_id) {
                return None;
            }
            let post = insert_new_post(state, input);
            Some((post, state.team_channel_name()))
        })?;

        let post_val = to_json_value(&post, "post")?;
        self.broadcast(PusherBroadcast {
            channel: team_channel,
            event: "posted".to_owned(),
            data: json!({
                "channel_id": post.channel_id,
                "post": post_val.to_string(),
            }),
        });
        Some(post_val)
    }

    pub(crate) fn patch_post(&self, post_id: Uuid, message: String) -> Option<Value> {
        let (post, team_channel) = self.write(|state| {
            let previous = state
                .posts
                .get(&post_id)
                .filter(|p| p.delete_at == 0)?
                .clone();
            super::edit_history::snapshot_post_revision(state, &previous);
            let ts = state.next_timestamp_ms();
            let post = state.posts.get_mut(&post_id)?;
            post.message = message;
            post.edit_at = ts;
            post.update_at = ts;
            let cloned = post.clone();
            Some((cloned, state.team_channel_name()))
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

    pub(crate) fn delete_post(&self, post_id: Uuid) -> bool {
        let deleted = self.write(|state| {
            let ts = state.next_timestamp_ms();
            let post = state.posts.get_mut(&post_id)?;
            if post.delete_at > 0 {
                return None;
            }
            post.delete_at = ts;
            let channel_id = post.channel_id;
            let root_id = parse_optional_root_id(&post.root_id);
            if let Some(root) = root_id.and_then(|id| state.posts.get_mut(&id)) {
                root.reply_count = root.reply_count.saturating_sub(1);
            }
            state.flagged_posts.remove(&post_id);
            Some((channel_id, state.team_channel_name()))
        });

        let Some((channel_id, team_channel)) = deleted else {
            return false;
        };
        self.broadcast(PusherBroadcast {
            channel: team_channel,
            event: "post_deleted".to_owned(),
            data: json!({
                "channel_id": channel_id,
                "post_id": post_id,
            }),
        });
        true
    }

    pub(crate) fn add_reaction(
        &self,
        user_id: Uuid,
        post_id: Uuid,
        emoji_name: String,
    ) -> Option<Value> {
        let (reaction, channel_id, team_channel) = self.write(|state| {
            let ts = state.next_timestamp_ms();
            let post = state.posts.get_mut(&post_id).filter(|p| p.delete_at == 0)?;
            let reaction = ReactionRecord {
                user_id,
                post_id,
                emoji_name,
                create_at: ts,
            };
            if !post
                .metadata
                .reactions
                .iter()
                .any(|r| r.user_id == reaction.user_id && r.emoji_name == reaction.emoji_name)
            {
                post.metadata.reactions.push(reaction.clone());
            }
            Some((reaction, post.channel_id, state.team_channel_name()))
        })?;
        let val = to_json_value(&reaction, "reaction")?;
        self.broadcast(PusherBroadcast {
            channel: team_channel,
            event: "reaction_added".to_owned(),
            data: json!({ "channel_id": channel_id, "reaction": val.to_string() }),
        });
        Some(val)
    }

    pub(crate) fn remove_reaction(
        &self,
        user_id: Option<Uuid>,
        post_id: Uuid,
        emoji_name: &str,
    ) -> bool {
        let removed = self.write(|state| {
            let target_user = user_id.unwrap_or(state.me_id);
            let post = state.posts.get_mut(&post_id)?;
            let channel_id = post.channel_id;
            let before = post.metadata.reactions.len();
            post.metadata
                .reactions
                .retain(|r| !(r.user_id == target_user && r.emoji_name == emoji_name));
            (post.metadata.reactions.len() != before)
                .then(|| (target_user, channel_id, state.team_channel_name()))
        });
        let Some((target_user, channel_id, team_channel)) = removed else {
            return false;
        };
        let payload =
            json!({ "user_id": target_user, "post_id": post_id, "emoji_name": emoji_name });
        self.broadcast(PusherBroadcast {
            channel: team_channel,
            event: "reaction_removed".to_owned(),
            data: json!({ "channel_id": channel_id, "reaction": payload.to_string() }),
        });
        true
    }
}

pub(super) fn parse_optional_root_id(raw: &str) -> Option<Uuid> {
    if raw.is_empty() {
        return None;
    }
    Uuid::parse_str(raw)
        .inspect_err(|err| tracing::warn!(root_id = raw, error = %err, "invalid stored root_id"))
        .ok()
}

fn collect_channel_posts(state: &MockState, channel_id: Uuid) -> Vec<&PostRecord> {
    state
        .posts
        .values()
        .filter(|p| p.channel_id == channel_id && p.delete_at == 0)
        .collect()
}

fn slice_posts_page<'a>(
    all: &'a [&'a PostRecord],
    params: &PostsPageParams,
    limit: usize,
) -> &'a [&'a PostRecord] {
    if let Some(before) = params.before {
        let start = all
            .iter()
            .position(|p| p.id == before)
            .map_or(all.len(), |idx| idx + 1);
        let end = (start + limit).min(all.len());
        return &all[start..end];
    }
    if let Some(after) = params.after {
        let end = all.iter().position(|p| p.id == after).unwrap_or(0);
        let start = end.saturating_sub(limit);
        return &all[start..end];
    }
    if let Some(around) = params.around
        && let Some(pos) = all.iter().position(|p| p.id == around)
    {
        let half = limit / 2;
        let start = pos.saturating_sub(half);
        let end = (start + limit).min(all.len());
        return &all[start..end];
    }
    let end = limit.min(all.len());
    &all[..end]
}

fn insert_new_post(state: &mut MockState, input: NewPostInput) -> PostRecord {
    let id = state.next_id();
    let ts = state.next_timestamp_ms();
    let me_id = state.me_id;
    let is_root = input.root_id.is_none();
    let post = PostRecord {
        id,
        channel_id: input.channel_id,
        user_id: me_id,
        root_id: input.root_id.map_or_default(|r| r.to_string()),
        original_id: String::new(),
        message: input.message,
        kind: String::new(),
        create_at: ts,
        update_at: ts,
        edit_at: 0,
        delete_at: 0,
        is_pinned: false,
        reply_count: 0,
        last_reply_at: None,
        file_ids: input.file_ids,
        props: BTreeMap::new(),
        metadata: PostMetadataRecord::default(),
    };
    state.posts.insert(id, post.clone());
    update_channel_and_thread_counters(state, input.channel_id, input.root_id, ts, is_root);
    post
}

pub(super) fn update_channel_and_thread_counters(
    state: &mut MockState,
    channel_id: Uuid,
    root_id: Option<Uuid>,
    ts: u64,
    is_root: bool,
) {
    if let Some(ch) = state.channels.get_mut(&channel_id) {
        ch.last_post_at = ts;
        ch.total_msg_count = ch.total_msg_count.saturating_add(1);
        if is_root {
            ch.last_root_post_at = ts;
            ch.total_msg_count_root = ch.total_msg_count_root.saturating_add(1);
        }
    }
    if let Some(member) = state.members.get_mut(&channel_id) {
        member.msg_count = member.msg_count.saturating_add(1);
        if is_root {
            member.msg_count_root = member.msg_count_root.saturating_add(1);
        }
        member.last_viewed_at = ts;
    }
    if let Some(root_uuid) = root_id {
        if let Some(root) = state.posts.get_mut(&root_uuid) {
            root.reply_count = root.reply_count.saturating_add(1);
            root.last_reply_at = Some(ts);
        }
        state.threads.entry(root_uuid).or_insert(ThreadState {
            following: true,
            last_viewed_at: ts,
            unread_replies: 0,
            unread_mentions: 0,
        });
    }
}
