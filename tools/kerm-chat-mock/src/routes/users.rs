//! User, presence status, draft, typing, and Pusher broadcasting auth route handlers.

use std::collections::BTreeMap;

use kerm_chat_api::models::{
    post::PostPriority,
    user::{CustomStatus, PresenceState},
};
use serde::Deserialize;
use serde_json::Value;
use url::form_urlencoded;
use uuid::Uuid;

use super::{parse_json, parse_uuid, query_usize, query_uuid, with_json_ok};
use crate::{
    http::{HttpRequest, HttpResponse},
    store::{MockStore, UpsertDraftInput},
};

#[derive(Deserialize)]
struct UpsertDraftBody {
    channel_id: Uuid,
    #[serde(default)]
    root_id: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    file_ids: Vec<String>,
    #[serde(default)]
    props: BTreeMap<String, Value>,
    #[serde(default)]
    priority: Option<PostPriority>,
}

#[derive(Deserialize)]
struct UpdateStatusBody {
    status: PresenceState,
}

#[derive(Deserialize)]
struct SearchUsersBody {
    term: String,
}

#[derive(Deserialize)]
struct TypingBody {
    channel_id: Uuid,
}

pub(crate) fn dispatch(
    method: &str,
    segs: &[&str],
    req: &HttpRequest,
    store: &MockStore,
) -> Option<HttpResponse> {
    match (method, segs) {
        ("GET", ["api", "v4", "users", "me", "teams", _, "drafts"]) => {
            Some(HttpResponse::ok(&store.list_drafts()))
        }
        ("POST", ["api", "v4", "drafts"]) => Some(handle_upsert_draft(req, store)),
        ("DELETE", ["api", "v4", "users", "me", "channels", ch_id, "drafts"]) => {
            Some(handle_delete_draft(ch_id, req, store))
        }
        ("GET", ["api", "v4", "users"]) => Some(handle_list_users(req, store)),
        ("POST", ["api", "v4", "users", "search"]) => {
            Some(with_json_ok(req, |b: SearchUsersBody| {
                store.search_users(&b.term)
            }))
        }
        ("POST", ["api", "v4", "users", "ids"]) => Some(with_json_ok(req, |ids: Vec<Uuid>| {
            store.get_users_by_ids(&ids)
        })),
        ("POST", ["api", "v4", "users", "status", "ids"]) => {
            Some(with_json_ok(req, |ids: Vec<Uuid>| {
                store.get_statuses_by_ids(&ids)
            }))
        }
        ("GET", ["api", "v4", "users", "me", "status"]) => {
            Some(HttpResponse::ok(&store.get_my_status()))
        }
        ("PUT", ["api", "v4", "users", "me", "status"]) => {
            Some(with_json_ok(req, |b: UpdateStatusBody| {
                store.update_my_status(b.status)
            }))
        }
        ("PUT", ["api", "v4", "users", "me", "status", "custom"]) => {
            Some(handle_set_custom_status(req, store))
        }
        ("DELETE", ["api", "v4", "users", "me", "status", "custom"]) => {
            store.set_custom_status(None);
            Some(HttpResponse::status_ok())
        }
        ("POST", ["api", "v4", "users", "me", "typing"]) => Some(handle_typing(req, store)),
        ("POST", ["broadcasting", "auth"]) => Some(handle_broadcasting_auth(req, store)),
        _ => None,
    }
}

fn handle_upsert_draft(req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let body: UpsertDraftBody = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let input = UpsertDraftInput {
        channel_id: body.channel_id,
        root_id: body.root_id,
        message: body.message,
        file_ids: body.file_ids,
        props: body.props,
        priority: body.priority,
    };
    HttpResponse::ok(&store.upsert_draft(input))
}

fn handle_delete_draft(ch_id: &str, req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let channel_id = match parse_uuid(ch_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    store.delete_draft(channel_id, query_uuid(req, "root_id"));
    HttpResponse::status_ok()
}

fn handle_list_users(req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let page = query_usize(req, "page", 0);
    let per_page = query_usize(req, "per_page", 60);
    HttpResponse::ok(&store.list_team_users(page, per_page))
}

fn handle_set_custom_status(req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let status: CustomStatus = match parse_json(&req.body) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    store.set_custom_status(Some(&status));
    HttpResponse::status_ok()
}

fn handle_typing(req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let body: TypingBody = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let me_id = store.read(|s| s.me_id);
    store.broadcast_typing(body.channel_id, me_id);
    HttpResponse::status_ok()
}

fn handle_broadcasting_auth(req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let mut channel_name = None;
    for (k, v) in form_urlencoded::parse(&req.body) {
        if k == "channel_name" {
            channel_name = Some(v.into_owned());
        }
    }
    let Some(channel) = channel_name.filter(|c| !c.trim().is_empty()) else {
        return HttpResponse::bad_request("missing channel_name");
    };
    HttpResponse::ok(&store.authorize_broadcasting(&channel))
}
