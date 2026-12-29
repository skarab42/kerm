//! Post, reaction, search, and flagged-post REST route handlers.

use serde::Deserialize;
use uuid::Uuid;

use super::{
    parse_json, parse_uuid, query_usize, query_uuid, with_json_ok, with_uuid_lookup,
    with_uuid_status_ok,
};
use crate::{
    http::{HttpRequest, HttpResponse},
    store::{MockStore, MoveThreadError, NewPostInput, PostsPageParams},
};

#[derive(Deserialize)]
struct CreatePostBody {
    channel_id: Uuid,
    #[serde(default)]
    message: String,
    #[serde(default)]
    root_id: Option<String>,
    #[serde(default)]
    file_ids: Vec<String>,
}

#[derive(Deserialize)]
struct PatchPostBody {
    message: String,
}

#[derive(Deserialize)]
struct MoveThreadBody {
    channel_id: Uuid,
}

#[derive(Deserialize)]
struct AddReactionBody {
    user_id: Uuid,
    post_id: Uuid,
    emoji_name: String,
}

#[derive(Deserialize)]
struct SearchPostsBody {
    terms: String,
    #[serde(default)]
    page: usize,
    #[serde(default = "default_per_page")]
    per_page: usize,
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
    if let Some(resp) = dispatch_post_routes(method, segs, req, store) {
        return Some(resp);
    }
    match (method, segs) {
        ("POST", ["api", "v4", "reactions"]) => Some(handle_add_reaction(req, store)),
        (
            "DELETE",
            [
                "api",
                "v4",
                "users",
                user_id,
                "posts",
                post_id,
                "reactions",
                emoji,
            ],
        ) => Some(handle_remove_reaction(user_id, post_id, emoji, store)),
        ("POST", ["api", "v4", "teams", _team_id, "posts", "search"]) => {
            Some(with_json_ok(req, |b: SearchPostsBody| {
                store.search_posts(&b.terms, b.page, b.per_page)
            }))
        }
        ("GET", ["api", "v4", "users", "me", "posts", "flagged"]) => {
            Some(handle_list_flagged(req, store))
        }
        _ => None,
    }
}

fn dispatch_post_routes(
    method: &str,
    segs: &[&str],
    req: &HttpRequest,
    store: &MockStore,
) -> Option<HttpResponse> {
    match (method, segs) {
        ("GET", ["api", "v4", "channels", ch_id, "posts"]) => {
            Some(handle_list_channel_posts(ch_id, req, store))
        }
        ("GET", ["api", "v4", "posts", post_id]) => {
            Some(with_uuid_lookup(post_id, |id| store.get_post(id)))
        }
        ("GET", ["api", "v4", "posts", post_id, "info"]) => {
            Some(with_uuid_lookup(post_id, |id| store.get_post_info(id)))
        }
        ("GET", ["api", "v4", "posts", post_id, "edit_history"]) => {
            Some(with_uuid_lookup(post_id, |id| {
                store.get_post_edit_history(id)
            }))
        }
        ("GET", ["api", "v4", "posts", post_id, "thread"]) => {
            Some(with_uuid_lookup(post_id, |id| store.get_post_thread(id)))
        }
        ("POST", ["api", "v4", "posts"]) => Some(handle_create_post(req, store)),
        ("POST", ["api", "v4", "posts", post_id, "restore", version_id]) => {
            Some(handle_restore_post_version(post_id, version_id, store))
        }
        ("POST", ["api", "v4", "posts", post_id, "move"]) => {
            Some(handle_move_thread(post_id, req, store))
        }
        ("PUT", ["api", "v4", "posts", post_id, "patch"]) => {
            Some(handle_patch_post(post_id, req, store))
        }
        ("DELETE", ["api", "v4", "posts", post_id]) => {
            Some(with_uuid_status_ok(post_id, |id| store.delete_post(id)))
        }
        _ => None,
    }
}

fn handle_list_channel_posts(ch_id: &str, req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let channel_id = match parse_uuid(ch_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let params = PostsPageParams {
        before: query_uuid(req, "before"),
        after: query_uuid(req, "after"),
        around: query_uuid(req, "around"),
        per_page: query_usize(req, "per_page", 60),
    };
    HttpResponse::ok(&store.list_channel_posts(channel_id, &params))
}

fn handle_create_post(req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let body: CreatePostBody = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    let root_id = match body.root_id.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => match parse_uuid(raw) {
            Ok(id) => Some(id),
            Err(resp) => return resp,
        },
        _ => None,
    };
    let input = NewPostInput {
        channel_id: body.channel_id,
        message: body.message,
        root_id,
        file_ids: body.file_ids,
    };
    store.create_post(input).map_or_else(
        || HttpResponse::not_found("channel"),
        |v| HttpResponse::ok(&v),
    )
}

fn handle_patch_post(post_id: &str, req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let id = match parse_uuid(post_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let body: PatchPostBody = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    store.patch_post(id, body.message).map_or_else(
        || HttpResponse::not_found(post_id),
        |v| HttpResponse::ok(&v),
    )
}

fn handle_restore_post_version(post_id: &str, version_id: &str, store: &MockStore) -> HttpResponse {
    let pid = match parse_uuid(post_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let vid = match parse_uuid(version_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    store.restore_post_version(pid, vid).map_or_else(
        || HttpResponse::not_found(version_id),
        |v| HttpResponse::ok(&v),
    )
}

fn handle_move_thread(post_id: &str, req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let id = match parse_uuid(post_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let body: MoveThreadBody = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    match store.move_thread(id, body.channel_id) {
        Ok(()) => HttpResponse::status_ok(),
        Err(MoveThreadError::PostNotFound) => HttpResponse::not_found(post_id),
        Err(MoveThreadError::ChannelNotFound) => HttpResponse::not_found("channel"),
        Err(MoveThreadError::InvalidTargetChannel) => HttpResponse::bad_request(
            "target channel must be a different public or private channel",
        ),
    }
}

fn handle_add_reaction(req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let body: AddReactionBody = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    store
        .add_reaction(body.user_id, body.post_id, body.emoji_name)
        .map_or_else(|| HttpResponse::not_found("post"), |v| HttpResponse::ok(&v))
}

fn handle_remove_reaction(
    user_id: &str,
    post_id: &str,
    emoji: &str,
    store: &MockStore,
) -> HttpResponse {
    let user = if user_id == "me" {
        None
    } else {
        match parse_uuid(user_id) {
            Ok(id) => Some(id),
            Err(resp) => return resp,
        }
    };
    let post = match parse_uuid(post_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    if store.remove_reaction(user, post, emoji) {
        HttpResponse::status_ok()
    } else {
        HttpResponse::not_found("reaction")
    }
}

fn handle_list_flagged(req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let page = query_usize(req, "page", 0);
    let per_page = query_usize(req, "per_page", 60);
    HttpResponse::ok(&store.list_flagged_posts(page, per_page))
}
