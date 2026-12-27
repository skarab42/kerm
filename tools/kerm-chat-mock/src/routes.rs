//! Route dispatcher for kChat v4 REST and `/broadcasting/auth` endpoints.

mod conferences;
mod extras;
mod posts;
mod threads;
mod users;
mod workspace;

use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    http::{HttpRequest, HttpResponse},
    store::MockStore,
};

pub(crate) fn dispatch(req: &HttpRequest, store: &MockStore) -> HttpResponse {
    let segs: Vec<&str> = req.segments.iter().map(String::as_str).collect();
    let method = req.method.as_str();

    if let Some(resp) = workspace::dispatch(method, &segs, req, store) {
        return resp;
    }
    if let Some(resp) = conferences::dispatch(method, &segs, req, store) {
        return resp;
    }
    if let Some(resp) = users::dispatch(method, &segs, req, store) {
        return resp;
    }
    if let Some(resp) = posts::dispatch(method, &segs, req, store) {
        return resp;
    }
    if let Some(resp) = threads::dispatch(method, &segs, req, store) {
        return resp;
    }
    if let Some(resp) = extras::dispatch(method, &segs, req, store) {
        return resp;
    }
    HttpResponse::not_found(&format!("/{}", segs.join("/")))
}

pub(crate) fn parse_uuid(raw: &str) -> Result<Uuid, HttpResponse> {
    Uuid::parse_str(raw).map_err(|_| HttpResponse::bad_request("invalid UUID"))
}

pub(crate) fn parse_json<T: DeserializeOwned>(body: &[u8]) -> Result<T, HttpResponse> {
    serde_json::from_slice(body).map_err(|err| HttpResponse::bad_request(&err.to_string()))
}

pub(crate) fn with_json_ok<T: DeserializeOwned>(
    req: &HttpRequest,
    f: impl FnOnce(T) -> Value,
) -> HttpResponse {
    match parse_json(&req.body) {
        Ok(body) => HttpResponse::ok(&f(body)),
        Err(resp) => resp,
    }
}

pub(crate) fn with_uuid_lookup(
    raw_id: &str,
    lookup: impl FnOnce(Uuid) -> Option<Value>,
) -> HttpResponse {
    let id = match parse_uuid(raw_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    lookup(id).map_or_else(|| HttpResponse::not_found(raw_id), |v| HttpResponse::ok(&v))
}

pub(crate) fn with_uuid_status_ok(raw_id: &str, action: impl FnOnce(Uuid) -> bool) -> HttpResponse {
    let id = match parse_uuid(raw_id) {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    if action(id) {
        HttpResponse::status_ok()
    } else {
        HttpResponse::not_found(raw_id)
    }
}

pub(crate) fn query_usize(req: &HttpRequest, key: &str, default: usize) -> usize {
    req.query
        .get(key)
        .and_then(|v| {
            v.parse::<usize>()
                .inspect_err(|err| tracing::debug!(key, value = v, error = %err, "invalid numeric query param"))
                .ok()
        })
        .unwrap_or(default)
}

pub(crate) fn query_uuid(req: &HttpRequest, key: &str) -> Option<Uuid> {
    req.query.get(key).and_then(|v| {
        Uuid::parse_str(v)
            .inspect_err(
                |err| tracing::debug!(key, value = v, error = %err, "invalid UUID query param"),
            )
            .ok()
    })
}
