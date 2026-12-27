//! Workspace, channel, category, preference, and draft operations on [`MockStore`].

use std::collections::BTreeMap;

use kerm_chat_api::models::post::PostPriority;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    ChannelRecord, DraftRecord, MemberRecord, MockStore, canonical_dm_name, serialize_or_empty,
    to_json_value,
};

/// Input payload for upserting a channel or thread draft.
#[derive(Debug)]
pub(crate) struct UpsertDraftInput {
    pub(crate) channel_id: Uuid,
    pub(crate) root_id: String,
    pub(crate) message: String,
    pub(crate) file_ids: Vec<String>,
    pub(crate) props: BTreeMap<String, Value>,
    pub(crate) priority: Option<PostPriority>,
}

/// Input payload for updating a sidebar channel category.
#[derive(Debug)]
pub(crate) struct UpdateCategoryInput {
    pub(crate) display_name: Option<String>,
    pub(crate) muted: Option<bool>,
    pub(crate) collapsed: Option<bool>,
    pub(crate) channel_ids: Option<Vec<Uuid>>,
}

impl MockStore {
    pub(crate) fn list_servers(&self) -> Value {
        self.read(|state| {
            let me = state.users.get(&state.me_id);
            let status = state
                .statuses
                .get(&state.me_id)
                .map_or("online", |s| s.status.as_str());
            let (unreads, mentions) = compute_team_unreads(state);
            let user_json = me.map(|u| {
                json!({
                    "id": u.id,
                    "user_id": u.user_id,
                    "username": u.username,
                    "first_name": u.first_name,
                    "last_name": u.last_name,
                    "nickname": u.nickname,
                })
            });
            json!([{
                "id": state.team_id,
                "team_id": state.team_id,
                "name": state.team_name,
                "display_name": state.team_display_name,
                "description": "Deterministic offline demo workspace for kerm-chat",
                "product_id": 4201,
                "account_id": 9001,
                "pack_name": "kSuite Pro",
                "user_id": state.me_id,
                "role": "team_user",
                "status": status,
                "badges": {
                    "mentions": mentions,
                    "unreads": unreads,
                    "total": unreads.saturating_add(mentions),
                },
                "user": user_json,
            }])
        })
    }

    pub(crate) fn get_me(&self) -> Value {
        self.read(|state| serialize_or_empty(state.users.get(&state.me_id)))
    }

    pub(crate) fn list_team_unreads(&self) -> Value {
        self.read(|state| {
            let (unreads, mentions) = compute_team_unreads(state);
            json!([{
                "team_id": state.team_id,
                "msg_count": unreads,
                "mention_count": mentions,
                "msg_count_root": unreads,
                "mention_count_root": mentions,
                "urgent_mention_count": 0,
            }])
        })
    }

    pub(crate) fn list_channels(&self) -> Value {
        self.read(|state| {
            let joined: Vec<_> = state
                .channels
                .values()
                .filter(|ch| state.members.contains_key(&ch.id))
                .collect();
            json!(joined)
        })
    }

    pub(crate) fn list_members(&self) -> Value {
        self.read(|state| json!(state.members.values().collect::<Vec<_>>()))
    }

    pub(crate) fn list_categories(&self) -> Value {
        self.read(|state| {
            json!({
                "categories": state.categories,
                "order": state.category_order,
            })
        })
    }

    pub(crate) fn list_preferences(&self) -> Value {
        self.read(|state| {
            let prefs: Vec<Value> = state
                .flagged_posts
                .iter()
                .map(|post_id| {
                    json!({
                        "user_id": state.me_id,
                        "category": "flagged_post",
                        "name": post_id.to_string(),
                        "value": "true",
                    })
                })
                .collect();
            Value::Array(prefs)
        })
    }

    pub(crate) fn list_custom_emojis(&self) -> Value {
        self.read(|state| json!(state.custom_emojis))
    }

    pub(crate) fn view_channel(&self, channel_id: Uuid) -> Value {
        self.write(|state| {
            let ts = state.next_timestamp_ms();
            let mut times = BTreeMap::new();
            if let Some(ch) = state.channels.get(&channel_id).cloned()
                && let Some(member) = state.members.get_mut(&channel_id)
            {
                member.last_viewed_at = ts;
                member.msg_count = ch.total_msg_count;
                member.msg_count_root = ch.total_msg_count_root;
                member.mention_count = 0;
                member.mention_count_root = 0;
                member.urgent_mention_count = 0;
                times.insert(channel_id.to_string(), ts);
            }
            json!({
                "status": "OK",
                "last_viewed_at_times": times,
            })
        })
    }

    pub(crate) fn update_channel_notify_props(
        &self,
        channel_id: Uuid,
        props: &serde_json::Map<String, Value>,
    ) -> bool {
        self.write(|state| {
            let Some(member) = state.members.get_mut(&channel_id) else {
                return false;
            };
            for (key, value) in props {
                if matches!(key.as_str(), "channel_id" | "user_id") {
                    continue;
                }
                member.notify_props.insert(key.clone(), value.clone());
            }
            true
        })
    }

    pub(crate) fn update_category(
        &self,
        category_id: &str,
        input: UpdateCategoryInput,
    ) -> Option<Value> {
        self.write(|state| {
            let cat = state.categories.iter_mut().find(|c| c.id == category_id)?;
            if let Some(name) = input.display_name {
                cat.display_name = name;
            }
            if let Some(muted) = input.muted {
                cat.muted = muted;
            }
            if let Some(collapsed) = input.collapsed {
                cat.collapsed = collapsed;
            }
            if let Some(ids) = input.channel_ids {
                cat.channel_ids = ids;
            }
            to_json_value(cat, "category")
        })
    }

    pub(crate) fn create_direct_channel(&self, user_a: Uuid, user_b: Uuid) -> Option<Value> {
        let name = canonical_dm_name(user_a, user_b);
        self.write(|state| {
            if let Some(existing) = state.channels.values().find(|c| c.name == name) {
                return to_json_value(existing, "channel");
            }
            let id = state.next_id();
            let ts = state.next_timestamp_ms();
            let channel = ChannelRecord {
                id,
                team_id: None,
                kind: "D".to_owned(),
                display_name: String::new(),
                name,
                header: String::new(),
                purpose: String::new(),
                last_post_at: ts,
                last_root_post_at: ts,
                total_msg_count: 0,
                total_msg_count_root: 0,
                creator_id: state.me_id,
                delete_at: 0,
            };
            let member = MemberRecord {
                channel_id: id,
                user_id: state.me_id,
                last_viewed_at: ts,
                msg_count: 0,
                mention_count: 0,
                msg_count_root: 0,
                mention_count_root: 0,
                urgent_mention_count: 0,
                notify_props: BTreeMap::new(),
            };
            state.channels.insert(id, channel.clone());
            state.members.insert(id, member);
            if let Some(dm_cat) = state
                .categories
                .iter_mut()
                .find(|c| c.kind == "direct_messages")
            {
                dm_cat.channel_ids.push(id);
            }
            to_json_value(&channel, "channel")
        })
    }

    pub(crate) fn list_drafts(&self) -> Value {
        self.read(|state| json!(state.drafts))
    }

    pub(crate) fn upsert_draft(&self, input: UpsertDraftInput) -> Value {
        let normalized_priority = input.priority.and_then(PostPriority::normalized);
        self.write(|state| {
            let ts = state.next_timestamp_ms();
            if let Some(existing) = state
                .drafts
                .iter_mut()
                .find(|d| d.channel_id == input.channel_id && d.root_id == input.root_id)
            {
                existing.message = input.message;
                existing.file_ids = input.file_ids;
                existing.props = input.props;
                existing.priority = normalized_priority;
                existing.update_at = ts;
                return json!(existing);
            }
            let draft = DraftRecord {
                id: state.next_id(),
                user_id: state.me_id,
                channel_id: input.channel_id,
                root_id: input.root_id,
                message: input.message,
                create_at: ts,
                update_at: ts,
                delete_at: 0,
                file_ids: input.file_ids,
                props: input.props,
                priority: normalized_priority,
            };
            state.drafts.push(draft.clone());
            json!(draft)
        })
    }

    pub(crate) fn delete_draft(&self, channel_id: Uuid, root_id: Option<Uuid>) {
        let root_str = root_id.map_or_default(|id| id.to_string());
        self.write(|state| {
            state
                .drafts
                .retain(|d| !(d.channel_id == channel_id && d.root_id == root_str));
        });
    }
}

fn compute_team_unreads(state: &super::MockState) -> (u64, u64) {
    let mut unreads = 0_u64;
    let mut mentions = 0_u64;
    for (ch_id, ch) in &state.channels {
        if let Some(member) = state.members.get(ch_id) {
            unreads = unreads.saturating_add(
                ch.total_msg_count_root
                    .saturating_sub(member.msg_count_root),
            );
            mentions = mentions.saturating_add(member.mention_count_root);
        }
    }
    (unreads, mentions)
}
