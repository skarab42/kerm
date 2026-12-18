//! Workspace bootstrap, channel, category, preference, and emoji route handlers.

use serde::Deserialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use super::{parse_json, parse_uuid, with_json_ok};
use crate::{
    http::{HttpRequest, HttpResponse},
    store::{DemoStore, UpdateCategoryInput},
};

#[derive(Deserialize)]
struct ViewChannelBody {
    channel_id: Uuid,
}

#[derive(Deserialize)]
struct UpdateCategoryBody {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    muted: Option<bool>,
    #[serde(default)]
    collapsed: Option<bool>,
    #[serde(default)]
    channel_ids: Option<Vec<Uuid>>,
}

#[derive(Deserialize)]
struct PreferenceItem {
    category: String,
    name: String,
}

pub(crate) fn dispatch(
    method: &str,
    segs: &[&str],
    req: &HttpRequest,
    store: &DemoStore,
) -> Option<HttpResponse> {
    dispatch_bootstrap(method, segs, req, store)
        .or_else(|| dispatch_channels(method, segs, req, store))
}

fn dispatch_bootstrap(
    method: &str,
    segs: &[&str],
    req: &HttpRequest,
    store: &DemoStore,
) -> Option<HttpResponse> {
    match (method, segs) {
        ("GET", ["api", "v4", "users", "me", "servers"]) => {
            Some(HttpResponse::ok(&store.list_servers()))
        }
        ("GET", ["api", "v4", "users", "me"]) => Some(HttpResponse::ok(&store.get_me())),
        ("GET", ["api", "v4", "users", "me", "teams", "unread"]) => {
            Some(HttpResponse::ok(&store.list_team_unreads()))
        }
        ("GET", ["api", "v4", "users", "me", "preferences"]) => {
            Some(HttpResponse::ok(&store.list_preferences()))
        }
        ("PUT", ["api", "v4", "users", "me", "preferences"]) => {
            Some(handle_preferences_mutation(req, store, true))
        }
        ("POST", ["api", "v4", "users", "me", "preferences", "delete"]) => {
            Some(handle_preferences_mutation(req, store, false))
        }
        ("GET", ["api", "v4", "emoji"]) => Some(HttpResponse::ok(&store.list_custom_emojis())),
        _ => None,
    }
}

fn dispatch_channels(
    method: &str,
    segs: &[&str],
    req: &HttpRequest,
    store: &DemoStore,
) -> Option<HttpResponse> {
    if let [
        "api",
        "v4",
        "users",
        "me",
        "teams",
        _,
        "channels",
        tail @ ..,
    ] = segs
    {
        return match (method, tail) {
            ("GET", []) => Some(HttpResponse::ok(&store.list_channels())),
            ("GET", ["members"]) => Some(HttpResponse::ok(&store.list_members())),
            ("GET", ["categories"]) => Some(HttpResponse::ok(&store.list_categories())),
            ("PUT", ["categories", cat_id]) => Some(handle_update_category(cat_id, req, store)),
            _ => None,
        };
    }
    let ["api", "v4", "channels", tail @ ..] = segs else {
        return None;
    };
    match (method, tail) {
        ("POST", ["members", "me", "view"]) => Some(with_json_ok(req, |b: ViewChannelBody| {
            store.view_channel(b.channel_id)
        })),
        ("PUT", [ch_id, "members", _, "notify_props"]) => {
            Some(handle_notify_props(ch_id, req, store))
        }
        ("POST", ["direct"]) => Some(handle_create_direct_channel(req, store)),
        _ => None,
    }
}

fn handle_notify_props(ch_id: &str, req: &HttpRequest, store: &DemoStore) -> HttpResponse {
    let channel_id = match parse_uuid(ch_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let body: Map<String, Value> = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    if store.update_channel_notify_props(channel_id, &body) {
        HttpResponse::status_ok()
    } else {
        HttpResponse::not_found(ch_id)
    }
}

fn handle_update_category(cat_id: &str, req: &HttpRequest, store: &DemoStore) -> HttpResponse {
    let body: UpdateCategoryBody = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let input = UpdateCategoryInput {
        display_name: body.display_name,
        muted: body.muted,
        collapsed: body.collapsed,
        channel_ids: body.channel_ids,
    };
    store
        .update_category(cat_id, input)
        .map_or_else(|| HttpResponse::not_found(cat_id), |v| HttpResponse::ok(&v))
}

fn handle_create_direct_channel(req: &HttpRequest, store: &DemoStore) -> HttpResponse {
    let ids: Vec<Uuid> = match parse_json(&req.body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let [a, b] = ids.as_slice() else {
        return HttpResponse::bad_request("expected array of two user UUIDs");
    };
    store.create_direct_channel(*a, *b).map_or_else(
        || HttpResponse::bad_request("could not create DM"),
        |v| HttpResponse::ok(&v),
    )
}

fn handle_preferences_mutation(
    req: &HttpRequest,
    store: &DemoStore,
    flagged: bool,
) -> HttpResponse {
    let items: Vec<PreferenceItem> = match parse_json(&req.body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let post_ids: Vec<Uuid> = items
        .into_iter()
        .filter(|item| item.category == "flagged_post")
        .filter_map(|item| {
            Uuid::parse_str(&item.name)
                .inspect_err(|err| {
                    tracing::debug!(name = item.name, error = %err, "ignoring non-UUID flagged_post preference");
                })
                .ok()
        })
        .collect();
    store.set_flagged_posts(&post_ids, flagged);
    HttpResponse::status_ok()
}
