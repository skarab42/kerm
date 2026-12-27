//! Channel info, roster, group, and pending guest operations on [`MockStore`].

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{MemberRecord, MockStore, retain_removed, to_json_value};

/// Channel membership record with role flags returned by `GET /api/v4/channels/:id/members`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ChannelRosterEntry {
    pub(crate) channel_id: Uuid,
    pub(crate) user_id: Uuid,
    pub(crate) roles: String,
    pub(crate) scheme_user: bool,
    pub(crate) scheme_admin: bool,
    pub(crate) scheme_guest: bool,
    pub(crate) notify_props: BTreeMap<String, Value>,
}

/// Linked team/group returned by `GET /api/v4/channels/:id/groups`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ChannelGroupRecord {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) display_name: String,
    pub(crate) description: String,
    pub(crate) member_count: u64,
    pub(crate) allow_reference: bool,
}

/// Pending guest email invitation returned by `GET /api/v4/channels/:id/members/pending_guest`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct PendingGuestRecord {
    pub(crate) id: String,
    pub(crate) email: String,
    pub(crate) first_name: String,
    pub(crate) last_name: String,
    pub(crate) created_at: String,
    pub(crate) create_at: u64,
    pub(crate) channels: Vec<Uuid>,
}

impl MockStore {
    pub(crate) fn get_channel_stats(&self, channel_id: Uuid) -> Option<Value> {
        self.read(|state| {
            state.channels.get(&channel_id)?;
            let roster = state
                .channel_roster
                .get(&channel_id)
                .map_or(&[][..], Vec::as_slice);
            let member_count = u64::try_from(roster.len()).unwrap_or(0);
            let guest_count =
                u64::try_from(roster.iter().filter(|m| m.scheme_guest).count()).unwrap_or(0);
            let pinnedpost_count = u64::try_from(
                state
                    .posts
                    .values()
                    .filter(|p| p.channel_id == channel_id && p.delete_at == 0 && p.is_pinned)
                    .count(),
            )
            .unwrap_or(0);
            let files_count = u64::try_from(
                state
                    .files
                    .iter()
                    .filter(|f| f.channel_id == channel_id)
                    .count(),
            )
            .unwrap_or(0);
            Some(json!({
                "channel_id": channel_id,
                "member_count": member_count,
                "guest_count": guest_count,
                "pinnedpost_count": pinnedpost_count,
                "files_count": files_count,
            }))
        })
    }

    pub(crate) fn list_channel_members_page(
        &self,
        channel_id: Uuid,
        page: usize,
        per_page: usize,
    ) -> Option<Value> {
        self.read(|state| {
            state.channels.get(&channel_id)?;
            let roster = state
                .channel_roster
                .get(&channel_id)
                .map_or(&[][..], Vec::as_slice);
            let limit = per_page.clamp(1, 200);
            let start = page.saturating_mul(limit).min(roster.len());
            let end = start.saturating_add(limit).min(roster.len());
            Some(json!(&roster[start..end]))
        })
    }

    pub(crate) fn add_channel_member(&self, channel_id: Uuid, user_id: Uuid) -> Option<Value> {
        self.write(|state| {
            let ch = state.channels.get(&channel_id)?.clone();
            let entry = ChannelRosterEntry {
                channel_id,
                user_id,
                roles: "channel_user".to_owned(),
                scheme_user: true,
                scheme_admin: false,
                scheme_guest: false,
                notify_props: BTreeMap::new(),
            };
            let roster = state.channel_roster.entry(channel_id).or_default();
            if !roster.iter().any(|m| m.user_id == user_id) {
                roster.push(entry.clone());
            }
            if user_id == state.me_id && !state.members.contains_key(&channel_id) {
                let ts = state.next_timestamp_ms();
                state.members.insert(
                    channel_id,
                    MemberRecord {
                        channel_id,
                        user_id,
                        last_viewed_at: ts,
                        msg_count: ch.total_msg_count,
                        mention_count: 0,
                        msg_count_root: ch.total_msg_count_root,
                        mention_count_root: 0,
                        urgent_mention_count: 0,
                        notify_props: BTreeMap::new(),
                    },
                );
                if let Some(cat) = state.categories.iter_mut().find(|c| c.kind == "channels")
                    && !cat.channel_ids.contains(&channel_id)
                {
                    cat.channel_ids.push(channel_id);
                }
            }
            to_json_value(&entry, "channel_member")
        })
    }

    pub(crate) fn remove_channel_member(&self, channel_id: Uuid, user_id: Uuid) -> bool {
        self.write(|state| {
            let removed = state
                .channel_roster
                .get_mut(&channel_id)
                .is_some_and(|roster| retain_removed(roster, |m| m.user_id != user_id));
            if removed && user_id == state.me_id {
                state.members.remove(&channel_id);
                for cat in &mut state.categories {
                    cat.channel_ids.retain(|id| *id != channel_id);
                }
            }
            removed
        })
    }

    pub(crate) fn update_member_scheme_roles(
        &self,
        channel_id: Uuid,
        user_id: Uuid,
        scheme_user: bool,
        scheme_admin: bool,
    ) -> bool {
        self.write(|state| {
            let Some(roster) = state.channel_roster.get_mut(&channel_id) else {
                return false;
            };
            let Some(entry) = roster.iter_mut().find(|m| m.user_id == user_id) else {
                return false;
            };
            entry.scheme_user = scheme_user;
            entry.scheme_admin = scheme_admin;
            entry.roles = if scheme_admin {
                "channel_user channel_admin".to_owned()
            } else {
                "channel_user".to_owned()
            };
            true
        })
    }

    pub(crate) fn list_channel_groups(&self, channel_id: Uuid) -> Option<Value> {
        self.read(|state| {
            state.channels.get(&channel_id)?;
            let groups = state
                .channel_groups
                .get(&channel_id)
                .map_or(&[][..], Vec::as_slice);
            Some(json!(groups))
        })
    }

    pub(crate) fn list_channel_guests(&self, channel_id: Uuid) -> Option<Value> {
        self.read(|state| {
            state.channels.get(&channel_id)?;
            let roster = state
                .channel_roster
                .get(&channel_id)
                .map_or(&[][..], Vec::as_slice);
            let guests: Vec<_> = roster
                .iter()
                .filter(|m| m.scheme_guest)
                .filter_map(|m| state.users.get(&m.user_id))
                .collect();
            Some(json!(guests))
        })
    }

    pub(crate) fn list_channel_pending_guests(&self, channel_id: Uuid) -> Option<Value> {
        self.read(|state| {
            state.channels.get(&channel_id)?;
            let pending: Vec<_> = state
                .pending_guests
                .iter()
                .filter(|inv| inv.channels.contains(&channel_id))
                .collect();
            Some(json!(pending))
        })
    }

    pub(crate) fn cancel_pending_guest(&self, invite_id: &str) -> bool {
        self.write(|state| retain_removed(&mut state.pending_guests, |inv| inv.id != invite_id))
    }
}
