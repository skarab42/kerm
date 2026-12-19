//! In-memory kMeet conference lifecycle operations on [`DemoStore`].

use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{ChannelRecord, DemoState, DemoStore};

const DEMO_MEET_JWT: &str = "kerm-demo-meet-jwt";

/// Active kMeet conference attached to a demo kChat channel.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ConferenceRecord {
    pub(crate) id: String,
    pub(crate) channel_id: String,
    pub(crate) url: String,
    pub(crate) user_id: String,
    pub(crate) create_at: i64,
    pub(crate) participants: Vec<String>,
    #[serde(skip_serializing)]
    pub(crate) name: String,
}

impl ConferenceRecord {
    fn to_join_json(&self) -> Value {
        json!({
            "id": self.id,
            "channel_id": self.channel_id,
            "url": self.url,
            "jwt": DEMO_MEET_JWT,
            "name": self.name,
        })
    }
}

impl DemoStore {
    pub(crate) fn list_conferences(&self) -> Value {
        self.read(|state| json!(state.conferences.values().collect::<Vec<_>>()))
    }

    pub(crate) fn start_conference(&self, channel_id: &str) -> Option<Value> {
        let ch_uuid = Uuid::parse_str(channel_id)
            .inspect_err(|err| {
                tracing::debug!(channel_id, error = %err, "invalid channel_id UUID for conference");
            })
            .ok()?;
        self.write(|state| {
            let channel = state.channels.get(&ch_uuid)?;
            let (slug, name) = conference_slug_and_name(state, channel);
            let call_id = state.next_id().to_string();
            let create_at = i64::try_from(state.next_timestamp_ms()).unwrap_or(i64::MAX);
            let me = state.me_id.to_string();
            let record = ConferenceRecord {
                id: call_id.clone(),
                channel_id: channel_id.to_owned(),
                url: format!("https://kmeet.infomaniak.com/acme-{slug}"),
                user_id: me.clone(),
                create_at,
                participants: vec![me],
                name,
            };
            let join = record.to_join_json();
            state.conferences.insert(call_id, record);
            Some(join)
        })
    }

    pub(crate) fn answer_conference(&self, call_id: &str) -> Option<Value> {
        self.write(|state| {
            let me = state.me_id.to_string();
            let conf = state.conferences.get_mut(call_id)?;
            if !conf.participants.contains(&me) {
                conf.participants.push(me);
            }
            Some(conf.to_join_json())
        })
    }

    pub(crate) fn cancel_conference(&self, call_id: &str) -> bool {
        self.write(|state| state.conferences.remove(call_id).is_some())
    }

    pub(crate) fn decline_conference(&self, call_id: &str) -> bool {
        self.write(|state| {
            let me = state.me_id.to_string();
            let Some(conf) = state.conferences.get_mut(call_id) else {
                return false;
            };
            conf.participants.retain(|p| p != &me);
            if conf.participants.is_empty() {
                state.conferences.remove(call_id);
            }
            true
        })
    }
}

fn conference_slug_and_name(state: &DemoState, channel: &ChannelRecord) -> (String, String) {
    if channel.kind == "D"
        && let Some(peer_username) = dm_peer_username(state, &channel.name)
    {
        return (
            sanitize_room_slug(peer_username),
            format!("@{peer_username}"),
        );
    }
    let name = if channel.display_name.is_empty() {
        channel.name.clone()
    } else {
        channel.display_name.clone()
    };
    (sanitize_room_slug(&channel.name), name)
}

fn dm_peer_username<'a>(state: &'a DemoState, channel_name: &str) -> Option<&'a str> {
    for raw in channel_name.split("__") {
        match Uuid::parse_str(raw) {
            Ok(id) if id != state.me_id => {
                return state.users.get(&id).map(|user| user.username.as_str());
            }
            Ok(_) => {}
            Err(err) => {
                tracing::debug!(
                    channel_name,
                    segment = raw,
                    error = %err,
                    "ignoring non-UUID DM channel segment"
                );
            }
        }
    }
    None
}

fn sanitize_room_slug(raw: &str) -> String {
    let mut slug = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if (ch == '-' || ch == '_') && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "call".to_owned()
    } else {
        trimmed.chars().take(48).collect()
    }
}
