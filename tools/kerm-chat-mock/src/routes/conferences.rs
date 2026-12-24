//! Conference (`/api/v4/conferences`) route handlers for `kerm-chat-mock`.

use serde::Deserialize;

use super::parse_json;
use crate::{
    http::{HttpRequest, HttpResponse},
    store::MockStore,
};

#[derive(Deserialize)]
struct StartConferenceBody {
    channel_id: String,
}

pub(crate) fn dispatch(
    method: &str,
    segs: &[&str],
    req: &HttpRequest,
    store: &MockStore,
) -> Option<HttpResponse> {
    let ["api", "v4", "conferences", tail @ ..] = segs else {
        return None;
    };
    match (method, tail) {
        ("GET", []) => Some(HttpResponse::ok(&store.list_conferences())),
        ("POST", []) => Some(handle_start_conference(req, store)),
        ("POST", [call_id, "answer"]) => Some(store.answer_conference(call_id).map_or_else(
            || HttpResponse::not_found(call_id),
            |v| HttpResponse::ok(&v),
        )),
        ("POST", [call_id, "cancel"]) => Some(if store.cancel_conference(call_id) {
            HttpResponse::status_ok()
        } else {
            HttpResponse::not_found(call_id)
        }),
        ("POST", [call_id, "decline"]) => Some(if store.decline_conference(call_id) {
            HttpResponse::status_ok()
        } else {
            HttpResponse::not_found(call_id)
        }),
        _ => None,
    }
}

fn handle_start_conference(req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let body: StartConferenceBody = match parse_json(&req.body) {
        Ok(b) => b,
        Err(resp) => return resp,
    };
    store.start_conference(&body.channel_id).map_or_else(
        || HttpResponse::not_found(&body.channel_id),
        |v| HttpResponse::ok(&v),
    )
}
