//! Route handlers for channel info, browse, files search, pinned posts, reminders, and cloud limits.

use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::{
    parse_json, parse_uuid, query_usize, with_json_ok, with_uuid_lookup, with_uuid_status_ok,
};
use crate::{
    http::{HttpRequest, HttpResponse},
    store::{ChannelSearchParams, MockStore},
};

#[derive(Deserialize)]
struct AddChannelMemberBody {
    user_id: Uuid,
}

#[derive(Deserialize)]
struct UpdateSchemeRolesBody {
    scheme_user: bool,
    scheme_admin: bool,
}

#[derive(Deserialize)]
struct CancelInviteBody {
    id: String,
}

#[derive(Deserialize)]
struct SearchChannelsBody {
    #[serde(default)]
    term: String,
    #[serde(default)]
    public: Option<bool>,
    #[serde(default)]
    private: Option<bool>,
    #[serde(default)]
    deleted: Option<bool>,
    #[serde(default)]
    page: Option<usize>,
    #[serde(default)]
    per_page: Option<usize>,
}

#[derive(Deserialize)]
struct SearchFilesBody {
    terms: String,
    #[serde(default)]
    page: usize,
    #[serde(default = "default_per_page")]
    per_page: usize,
}

#[derive(Deserialize)]
struct SetReminderBody {
    target_time: Value,
}

const fn default_per_page() -> usize {
    60
}

pub(crate) fn dispatch(
    method: &str,
    segs: &[&str],
    req: &HttpRequest,
    store: &MockStore,
) -> Option<HttpResponse> {
    dispatch_channel_info(method, segs, req, store)
        .or_else(|| dispatch_browse_channels(method, segs, req, store))
        .or_else(|| dispatch_files_pins_and_reminders(method, segs, req, store))
}

fn dispatch_channel_info(
    method: &str,
    segs: &[&str],
    req: &HttpRequest,
    store: &MockStore,
) -> Option<HttpResponse> {
    match (method, segs) {
        ("GET", ["api", "v4", "channels", ch_id, "stats"]) => {
            Some(with_uuid_lookup(ch_id, |id| store.get_channel_stats(id)))
        }
        ("GET", ["api", "v4", "channels", ch_id, "members"]) => {
            let page = query_usize(req, "page", 0);
            let per_page = query_usize(req, "per_page", 60);
            Some(with_uuid_lookup(ch_id, |id| {
                store.list_channel_members_page(id, page, per_page)
            }))
        }
        ("POST", ["api", "v4", "channels", ch_id, "members"]) => {
            Some(handle_add_member(ch_id, req, store))
        }
        ("DELETE", ["api", "v4", "channels", ch_id, "members", user_id]) => {
            Some(handle_remove_member(ch_id, user_id, store))
        }
        (
            "PUT",
            [
                "api",
                "v4",
                "channels",
                ch_id,
                "members",
                user_id,
                "schemeRoles",
            ],
        ) => Some(handle_scheme_roles(ch_id, user_id, req, store)),
        ("GET", ["api", "v4", "channels", ch_id, "groups"]) => {
            Some(with_uuid_lookup(ch_id, |id| store.list_channel_groups(id)))
        }
        ("GET", ["api", "v4", "channels", ch_id, "members", "list_guest"]) => {
            Some(with_uuid_lookup(ch_id, |id| store.list_channel_guests(id)))
        }
        ("GET", ["api", "v4", "channels", ch_id, "members", "pending_guest"]) => {
            Some(with_uuid_lookup(ch_id, |id| {
                store.list_channel_pending_guests(id)
            }))
        }
        ("DELETE", ["api", "v4", "teams", "invites", "email"]) => {
            Some(handle_cancel_invite(req, store))
        }
        _ => None,
    }
}

fn dispatch_browse_channels(
    method: &str,
    segs: &[&str],
    req: &HttpRequest,
    store: &MockStore,
) -> Option<HttpResponse> {
    match (method, segs) {
        ("GET", ["api", "v4", "teams", _team_id, "channels"]) => {
            let page = query_usize(req, "page", 0);
            let per_page = query_usize(req, "per_page", 60);
            Some(HttpResponse::ok(
                &store.list_public_team_channels(page, per_page),
            ))
        }
        ("GET", ["api", "v4", "teams", _team_id, "channels", "deleted"]) => {
            let page = query_usize(req, "page", 0);
            let per_page = query_usize(req, "per_page", 60);
            Some(HttpResponse::ok(
                &store.list_deleted_team_channels(page, per_page),
            ))
        }
        ("POST", ["api", "v4", "channels", "search"]) => Some(
            match serde_json::from_slice::<SearchChannelsBody>(&req.body) {
                Ok(b) if b.term.trim().is_empty() => {
                    HttpResponse::unprocessable_entity("Le champ term est obligatoire.")
                }
                Ok(b) => {
                    let params = ChannelSearchParams {
                        term: b.term,
                        public: b.public,
                        private: b.private,
                        deleted: b.deleted,
                        page: b.page.unwrap_or(0),
                        per_page: b.per_page.unwrap_or(60),
                    };
                    HttpResponse::ok(&store.search_channels(&params))
                }
                Err(_) => HttpResponse::bad_request("invalid JSON body"),
            },
        ),
        _ => None,
    }
}

fn dispatch_files_pins_and_reminders(
    method: &str,
    segs: &[&str],
    req: &HttpRequest,
    store: &MockStore,
) -> Option<HttpResponse> {
    match (method, segs) {
        ("GET", ["api", "v4", "channels", ch_id, "pinned"]) => {
            Some(with_uuid_lookup(ch_id, |id| store.list_pinned_posts(id)))
        }
        ("POST", ["api", "v4", "posts", post_id, "pin"]) => {
            Some(with_uuid_status_ok(post_id, |id| {
                store.set_post_pinned(id, true)
            }))
        }
        ("POST", ["api", "v4", "posts", post_id, "unpin"]) => {
            Some(with_uuid_status_ok(post_id, |id| {
                store.set_post_pinned(id, false)
            }))
        }
        ("POST", ["api", "v4", "teams", _team_id, "files", "search"]) => {
            Some(with_json_ok(req, |b: SearchFilesBody| {
                store.search_files(&b.terms, b.page, b.per_page)
            }))
        }
        ("GET", ["api", "v4", "users", "me", "reminders"]) => {
            Some(HttpResponse::ok(&store.list_reminders()))
        }
        ("POST", ["api", "v4", "users", "me", "posts", post_id, "reminder"]) => {
            Some(handle_set_reminder(post_id, req, store))
        }
        ("DELETE", ["api", "v4", "users", "me", "reminders", rem_id]) => {
            Some(with_uuid_status_ok(rem_id, |id| store.delete_reminder(id)))
        }
        ("GET", ["api", "v4", "cloud", "limits"]) => {
            Some(HttpResponse::ok(&MockStore::get_cloud_limits()))
        }
        _ => None,
    }
}

fn handle_add_member(ch_id: &str, req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let channel_id = match parse_uuid(ch_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let body: AddChannelMemberBody = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    store
        .add_channel_member(channel_id, body.user_id)
        .map_or_else(|| HttpResponse::not_found(ch_id), |v| HttpResponse::ok(&v))
}

fn handle_remove_member(ch_id: &str, user_id: &str, store: &MockStore) -> HttpResponse {
    match parse_uuid(ch_id).and_then(|cid| parse_uuid(user_id).map(|uid| (cid, uid))) {
        Ok((cid, uid)) if store.remove_channel_member(cid, uid) => HttpResponse::status_ok(),
        Ok(_) => HttpResponse::not_found(user_id),
        Err(resp) => resp,
    }
}

fn handle_scheme_roles(
    ch_id: &str,
    user_id: &str,
    req: &HttpRequest,
    store: &MockStore,
) -> HttpResponse {
    let channel_id = match parse_uuid(ch_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let uid = match parse_uuid(user_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let body: UpdateSchemeRolesBody = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    if store.update_member_scheme_roles(channel_id, uid, body.scheme_user, body.scheme_admin) {
        HttpResponse::status_ok()
    } else {
        HttpResponse::not_found(user_id)
    }
}

fn handle_cancel_invite(req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let body: CancelInviteBody = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    if store.cancel_pending_guest(&body.id) {
        HttpResponse::status_ok()
    } else {
        HttpResponse::not_found(&body.id)
    }
}

fn handle_set_reminder(post_id: &str, req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let id = match parse_uuid(post_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let body: SetReminderBody = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let label = body.target_time.as_str().unwrap_or("");
    store.set_post_reminder(id, label).map_or_else(
        || HttpResponse::not_found(post_id),
        |v| HttpResponse::ok(&v),
    )
}
