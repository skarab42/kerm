//! User lookup, presence status, and Pusher broadcasting auth operations on [`MockStore`].

use std::collections::BTreeMap;

use kerm_chat_api::models::user::PresenceState;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{MockStore, PusherBroadcast, StatusRecord, serialize_or_empty};

impl MockStore {
    pub(crate) fn get_users_by_ids(&self, ids: &[Uuid]) -> Value {
        self.read(|state| collect_by_ids(&state.users, ids))
    }

    pub(crate) fn list_team_users(&self, page: usize, per_page: usize) -> Value {
        self.read(|state| {
            let limit = per_page.clamp(1, 200);
            let users: Vec<_> = state
                .users
                .values()
                .skip(page.saturating_mul(limit))
                .take(limit)
                .collect();
            json!(users)
        })
    }

    pub(crate) fn search_users(&self, term: &str) -> Value {
        let needle = term.trim().to_ascii_lowercase();
        self.read(|state| {
            let users: Vec<_> = state
                .users
                .values()
                .filter(|u| {
                    u.username.to_ascii_lowercase().contains(&needle)
                        || u.nickname.to_ascii_lowercase().contains(&needle)
                        || u.first_name.to_ascii_lowercase().contains(&needle)
                        || u.last_name.to_ascii_lowercase().contains(&needle)
                })
                .collect();
            json!(users)
        })
    }

    pub(crate) fn get_statuses_by_ids(&self, ids: &[Uuid]) -> Value {
        self.read(|state| collect_by_ids(&state.statuses, ids))
    }

    pub(crate) fn get_my_status(&self) -> Value {
        self.read(|state| serialize_or_empty(state.statuses.get(&state.me_id)))
    }

    pub(crate) fn update_my_status(&self, status: PresenceState) -> Value {
        let (record, team_channel) = self.write(|state| {
            let ts = state.next_timestamp_ms();
            let me_id = state.me_id;
            let entry = state.statuses.entry(me_id).or_insert_with(|| StatusRecord {
                user_id: me_id,
                status: status.clone(),
                manual: true,
                last_activity_at: ts,
            });
            entry.status = status;
            entry.manual = true;
            entry.last_activity_at = ts;
            (entry.clone(), state.team_channel_name())
        });
        self.broadcast(PusherBroadcast {
            channel: team_channel,
            event: "status_change".to_owned(),
            data: json!({
                "user_id": record.user_id,
                "status": record.status.as_str(),
            }),
        });
        json!(record)
    }

    pub(crate) fn authorize_broadcasting(&self, channel_name: &str) -> Value {
        let me = self.read(|state| {
            state
                .users
                .get(&state.me_id)
                .map(|u| (u.id, u.username.clone()))
        });
        if channel_name.starts_with("presence-")
            && let Some((id, username)) = me
        {
            let channel_data = json!({
                "user_id": id.to_string(),
                "user_info": { "username": username },
            })
            .to_string();
            return json!({
                "auth": "kchat-key:demo-local-auth-signature",
                "channel_data": channel_data,
            });
        }
        json!({
            "auth": "kchat-key:demo-local-auth-signature",
        })
    }
}

fn collect_by_ids<T: Serialize>(map: &BTreeMap<Uuid, T>, ids: &[Uuid]) -> Value {
    let items: Vec<_> = ids.iter().filter_map(|id| map.get(id)).collect();
    json!(items)
}
