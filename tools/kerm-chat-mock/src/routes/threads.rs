//! CRT Threads inbox REST route handlers.

use super::{parse_uuid, query_usize, query_uuid};
use crate::{
    http::{HttpRequest, HttpResponse},
    store::{MockStore, ThreadsFilter},
};

pub(crate) fn dispatch(
    method: &str,
    segs: &[&str],
    req: &HttpRequest,
    store: &MockStore,
) -> Option<HttpResponse> {
    let [
        "api",
        "v4",
        "users",
        "me",
        "teams",
        _team_id,
        "threads",
        tail @ ..,
    ] = segs
    else {
        return None;
    };
    match (method, tail) {
        ("GET", []) => Some(handle_list_threads(req, store)),
        ("PUT", ["read"]) => {
            store.mark_all_threads_read();
            Some(HttpResponse::status_ok())
        }
        ("PUT", [thread_id, "read", ts]) => Some(handle_mark_thread_read(thread_id, ts, store)),
        ("POST", [thread_id, "set_unread", _post_id]) => {
            Some(handle_mark_thread_unread(thread_id, store))
        }
        ("PUT", [thread_id, "following"]) => Some(handle_set_following(thread_id, true, store)),
        ("DELETE", [thread_id, "following"]) => Some(handle_set_following(thread_id, false, store)),
        _ => None,
    }
}

fn handle_list_threads(req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let unread_only = req
        .query
        .get("unread")
        .is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1");
    let filter = ThreadsFilter {
        unread_only,
        before: query_uuid(req, "before"),
        per_page: query_usize(req, "per_page", 25),
    };
    HttpResponse::ok(&store.list_threads(&filter))
}

fn handle_mark_thread_read(thread_id: &str, ts: &str, store: &MockStore) -> HttpResponse {
    let id = match parse_uuid(thread_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Ok(timestamp_ms) = ts.parse::<u64>() else {
        return HttpResponse::bad_request("invalid timestamp");
    };
    store.mark_thread_read(id, timestamp_ms);
    HttpResponse::status_ok()
}

fn handle_mark_thread_unread(thread_id: &str, store: &MockStore) -> HttpResponse {
    let id = match parse_uuid(thread_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    store.mark_thread_unread(id);
    HttpResponse::status_ok()
}

fn handle_set_following(thread_id: &str, following: bool, store: &MockStore) -> HttpResponse {
    let id = match parse_uuid(thread_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    store.set_thread_following(id, following);
    HttpResponse::status_ok()
}
