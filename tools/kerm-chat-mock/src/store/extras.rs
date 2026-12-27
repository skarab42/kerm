//! Browse channels, file search, pinned posts, reminders, and cloud limits on [`MockStore`].

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    ChannelRecord, MockState, MockStore, PostRecord, retain_removed, threads::build_post_list_json,
};

/// Shared file metadata returned by `POST /api/v4/teams/:teamId/files/search`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct FileInfoRecord {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) extension: String,
    pub(crate) size: u64,
    pub(crate) mime_type: String,
    pub(crate) post_id: Uuid,
    pub(crate) channel_id: Uuid,
    pub(crate) user_id: Uuid,
    pub(crate) create_at: u64,
}

/// Active post reminder returned by `GET /api/v4/users/me/reminders`.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct ReminderRecord {
    pub(crate) id: Uuid,
    pub(crate) post_id: Uuid,
    pub(crate) team_user_id: Uuid,
    pub(crate) planned_at: String,
}

/// Filter parameters for `POST /api/v4/channels/search`.
#[derive(Debug, Default)]
pub(crate) struct ChannelSearchParams {
    pub(crate) term: String,
    pub(crate) public: Option<bool>,
    pub(crate) private: Option<bool>,
    pub(crate) deleted: Option<bool>,
    pub(crate) page: usize,
    pub(crate) per_page: usize,
}

impl MockStore {
    fn list_team_channels_filtered(
        &self,
        page: usize,
        per_page: usize,
        pred: impl Fn(&ChannelRecord) -> bool,
    ) -> Value {
        self.read(|state| {
            let mut list: Vec<&ChannelRecord> =
                state.channels.values().filter(|ch| pred(ch)).collect();
            list.sort_by(|a, b| a.name.cmp(&b.name));
            let limit = per_page.clamp(1, 200);
            let start = page.saturating_mul(limit).min(list.len());
            let end = start.saturating_add(limit).min(list.len());
            json!(&list[start..end])
        })
    }

    pub(crate) fn list_public_team_channels(&self, page: usize, per_page: usize) -> Value {
        self.list_team_channels_filtered(page, per_page, |ch| ch.kind == "O" && ch.delete_at == 0)
    }

    pub(crate) fn list_deleted_team_channels(&self, page: usize, per_page: usize) -> Value {
        self.list_team_channels_filtered(page, per_page, |ch| ch.delete_at > 0)
    }

    pub(crate) fn search_channels(&self, params: &ChannelSearchParams) -> Value {
        let needle = params.term.trim().to_ascii_lowercase();
        self.read(|state| {
            let mut list: Vec<&ChannelRecord> = state
                .channels
                .values()
                .filter(|ch| matches_channel_search(ch, &needle, params))
                .collect();
            list.sort_by(|a, b| a.name.cmp(&b.name));
            let limit = params.per_page.clamp(1, 200);
            let start = params.page.saturating_mul(limit).min(list.len());
            let end = start.saturating_add(limit).min(list.len());
            json!(&list[start..end])
        })
    }

    pub(crate) fn list_pinned_posts(&self, channel_id: Uuid) -> Option<Value> {
        self.read(|state| {
            state.channels.get(&channel_id)?;
            let mut pinned: Vec<&PostRecord> = state
                .posts
                .values()
                .filter(|p| p.channel_id == channel_id && p.delete_at == 0 && p.is_pinned)
                .collect();
            pinned.sort_by(|a, b| b.create_at.cmp(&a.create_at).then_with(|| b.id.cmp(&a.id)));
            Some(build_post_list_json(&pinned, &pinned))
        })
    }

    pub(crate) fn set_post_pinned(&self, post_id: Uuid, pinned: bool) -> bool {
        self.write(|state| {
            let Some(post) = state.posts.get_mut(&post_id) else {
                return false;
            };
            if post.delete_at > 0 {
                return false;
            }
            post.is_pinned = pinned;
            true
        })
    }

    pub(crate) fn search_files(&self, terms: &str, page: usize, per_page: usize) -> Value {
        let query = parse_file_search_terms(terms);
        self.read(|state| {
            let mut matched: Vec<&FileInfoRecord> = state
                .files
                .iter()
                .filter(|file| file_matches_query(file, &query, state))
                .collect();
            matched.sort_by(|a, b| b.create_at.cmp(&a.create_at).then_with(|| a.id.cmp(&b.id)));
            let limit = per_page.clamp(1, 200);
            let start = page.saturating_mul(limit).min(matched.len());
            let end = start.saturating_add(limit).min(matched.len());
            let slice = &matched[start..end];
            let order: Vec<&str> = slice.iter().map(|f| f.id.as_str()).collect();
            let file_infos: BTreeMap<&str, &FileInfoRecord> =
                slice.iter().map(|f| (f.id.as_str(), *f)).collect();
            let next_id = matched.get(end).map_or("", |f| f.id.as_str());
            json!({
                "order": order,
                "file_infos": file_infos,
                "next_file_info_id": next_id,
                "prev_file_info_id": "",
                "has_limitation": false,
            })
        })
    }

    pub(crate) fn list_reminders(&self) -> Value {
        self.read(|state| json!(state.reminders))
    }

    pub(crate) fn set_post_reminder(&self, post_id: Uuid, target_label: &str) -> Option<Value> {
        self.write(|state| {
            state.posts.get(&post_id).filter(|p| p.delete_at == 0)?;
            let id = state.next_id();
            let planned_at = resolve_reminder_planned_at(target_label);
            let rec = ReminderRecord {
                id,
                post_id,
                team_user_id: state.me_id,
                planned_at,
            };
            state.reminders.retain(|r| r.post_id != post_id);
            state.reminders.push(rec);
            Some(json!({ "status": "pending" }))
        })
    }

    pub(crate) fn delete_reminder(&self, reminder_id: Uuid) -> bool {
        self.write(|state| retain_removed(&mut state.reminders, |r| r.id != reminder_id))
    }

    pub(crate) fn get_cloud_limits() -> Value {
        json!({
            "reminder_custom_date": true,
            "sidebar_categories": 50,
        })
    }
}

fn matches_channel_search(ch: &ChannelRecord, needle: &str, params: &ChannelSearchParams) -> bool {
    if !matches!(ch.kind.as_str(), "O" | "P") {
        return false;
    }
    let is_archived = ch.delete_at > 0;
    if let Some(deleted) = params.deleted
        && is_archived != deleted
    {
        return false;
    }
    if params.deleted.is_none() && is_archived {
        return false;
    }
    match (params.public, params.private) {
        (Some(true), None | Some(false)) if ch.kind != "O" => return false,
        (None | Some(false), Some(true)) if ch.kind != "P" => return false,
        (Some(false), Some(false)) => return false,
        _ => {}
    }
    needle.is_empty()
        || ch.name.to_ascii_lowercase().contains(needle)
        || ch.display_name.to_ascii_lowercase().contains(needle)
        || ch.purpose.to_ascii_lowercase().contains(needle)
}

struct FileSearchQuery {
    channel: Option<String>,
    exts: Vec<String>,
    free_terms: Vec<String>,
}

fn parse_file_search_terms(raw: &str) -> FileSearchQuery {
    let mut query = FileSearchQuery {
        channel: None,
        exts: Vec::new(),
        free_terms: Vec::new(),
    };
    for token in raw.split_whitespace() {
        let lower = token.to_ascii_lowercase();
        if let Some(ch) = lower.strip_prefix("in:") {
            if !ch.is_empty() {
                query.channel = Some(ch.to_owned());
            }
        } else if let Some(ext) = lower.strip_prefix("ext:") {
            if !ext.is_empty() {
                query.exts.push(ext.to_owned());
            }
        } else if !lower.starts_with("from:")
            && !lower.starts_with("on:")
            && !lower.starts_with("before:")
            && !lower.starts_with("after:")
        {
            query.free_terms.push(lower);
        }
    }
    query
}

fn file_matches_query(file: &FileInfoRecord, query: &FileSearchQuery, state: &MockState) -> bool {
    if let Some(ch_name) = &query.channel {
        let matches_ch = state
            .channels
            .get(&file.channel_id)
            .is_some_and(|ch| ch.name.eq_ignore_ascii_case(ch_name));
        if !matches_ch {
            return false;
        }
    }
    if !query.exts.is_empty()
        && !query
            .exts
            .iter()
            .any(|ext| file.extension.eq_ignore_ascii_case(ext))
    {
        return false;
    }
    let name_lower = file.name.to_ascii_lowercase();
    let ext_lower = file.extension.to_ascii_lowercase();
    query
        .free_terms
        .iter()
        .all(|term| name_lower.contains(term) || ext_lower.contains(term))
}

fn resolve_reminder_planned_at(target_label: &str) -> String {
    match target_label {
        "30 minutes" => "2027-01-15T09:30:00Z".to_owned(),
        "1 hour" => "2027-01-15T10:00:00Z".to_owned(),
        "2 hours" => "2027-01-15T11:00:00Z".to_owned(),
        "tomorrow" => "2027-01-16T09:00:00Z".to_owned(),
        "monday" => "2027-01-18T09:00:00Z".to_owned(),
        _ => "2027-01-17T12:00:00Z".to_owned(),
    }
}
