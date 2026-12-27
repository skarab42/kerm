//! Minimal HTTP/1.1 loopback server for the local kChat v4 demo API.

use std::collections::HashMap;

use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use url::Url;

use crate::{routes, store::MockStore};

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

/// Parsed HTTP/1.1 request passed to the route dispatcher.
#[derive(Debug)]
pub(crate) struct HttpRequest {
    pub(crate) method: String,
    pub(crate) segments: Vec<String>,
    pub(crate) query: HashMap<String, String>,
    pub(crate) body: Vec<u8>,
}

/// JSON HTTP/1.1 response returned by route handlers.
#[derive(Debug)]
pub(crate) struct HttpResponse {
    pub(crate) status: u16,
    pub(crate) body: String,
}

impl HttpResponse {
    pub(crate) fn ok(value: &Value) -> Self {
        Self::json(200, value)
    }

    pub(crate) fn status_ok() -> Self {
        Self::ok(&json!({ "status": "OK" }))
    }

    pub(crate) fn bad_request(message: &str) -> Self {
        Self::error(400, "api.context.400.app_error", message)
    }

    pub(crate) fn unprocessable_entity(message: &str) -> Self {
        Self::error(422, "api.context.422.app_error", message)
    }

    pub(crate) fn not_found(path: &str) -> Self {
        Self::error(
            404,
            "api.context.404.app_error",
            &format!("Not found: {path}"),
        )
    }

    fn error(status: u16, id: &str, message: &str) -> Self {
        Self::json(status, &json!({ "id": id, "message": message }))
    }

    fn json(status: u16, value: &Value) -> Self {
        let body = serde_json::to_string(value).unwrap_or_else(|err| {
            tracing::warn!(error = %err, "failed to serialize demo JSON response");
            "{}".to_owned()
        });
        Self { status, body }
    }
}

pub(crate) async fn handle_connection(mut stream: TcpStream, store: &MockStore) {
    let response = match read_request(&mut stream).await {
        Ok(Some(req)) => routes::dispatch(&req, store),
        Ok(None) => return,
        Err(msg) => HttpResponse::bad_request(&msg),
    };
    if let Err(err) = write_response(&mut stream, &response).await {
        tracing::debug!(error = %err, "failed to write demo HTTP response");
    }
}

async fn read_request(stream: &mut TcpStream) -> Result<Option<HttpRequest>, String> {
    let mut buf = Vec::with_capacity(2048);
    let header_end = read_headers(stream, &mut buf).await?;
    let Some(header_end) = header_end else {
        return Ok(None);
    };
    let head = std::str::from_utf8(&buf[..header_end]).map_err(|e| e.to_string())?;
    let (method, target, content_length) = parse_head(head)?;
    if content_length > MAX_BODY_BYTES {
        return Err("request body exceeds demo server limit".to_owned());
    }
    let body_start = header_end + 4;
    let total_len = body_start + content_length;
    while buf.len() < total_len {
        let mut chunk = [0_u8; 4096];
        let n = stream.read(&mut chunk).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = buf
        .get(body_start..total_len.min(buf.len()))
        .unwrap_or_default()
        .to_vec();
    let (segments, query) = parse_target(&target)?;
    Ok(Some(HttpRequest {
        method,
        segments,
        query,
        body,
    }))
}

async fn read_headers(stream: &mut TcpStream, buf: &mut Vec<u8>) -> Result<Option<usize>, String> {
    let mut chunk = [0_u8; 2048];
    loop {
        if let Some(pos) = find_header_end(buf) {
            return Ok(Some(pos));
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err("request headers too large".to_owned());
        }
        let n = stream.read(&mut chunk).await.map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn parse_head(head: &str) -> Result<(String, String, usize), String> {
    let mut lines = head.split("\r\n");
    let request_line = lines.next().ok_or_else(|| "empty request".to_owned())?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| "missing HTTP method".to_owned())?
        .to_owned();
    let target = parts
        .next()
        .ok_or_else(|| "missing HTTP target".to_owned())?
        .to_owned();

    let mut content_length = 0_usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            content_length = value
                .trim()
                .parse::<usize>()
                .map_err(|_| "invalid Content-Length".to_owned())?;
        }
    }
    Ok((method, target, content_length))
}

type ParsedTarget = (Vec<String>, HashMap<String, String>);

fn parse_target(target: &str) -> Result<ParsedTarget, String> {
    let normalized = if target.starts_with('/') {
        format!("http://localhost{target}")
    } else {
        target.to_owned()
    };
    let parsed = Url::parse(&normalized).map_err(|e| e.to_string())?;
    let segments = parsed.path_segments().map_or_default(|iter| {
        iter.filter(|s| !s.is_empty())
            .map(percent_decode_segment)
            .collect()
    });
    let query = parsed
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    Ok((segments, query))
}

fn percent_decode_segment(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;
    while idx < bytes.len() {
        if bytes[idx] == b'%'
            && idx + 2 < bytes.len()
            && let Some(hex) = std::str::from_utf8(&bytes[idx + 1..idx + 3])
                .ok()
                .and_then(|s| u8::from_str_radix(s, 16).ok())
        {
            out.push(hex);
            idx += 3;
            continue;
        }
        out.push(bytes[idx]);
        idx += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn write_response(stream: &mut TcpStream, response: &HttpResponse) -> std::io::Result<()> {
    let reason = match response.status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        422 => "Unprocessable Entity",
        _ => "Internal Server Error",
    };
    let head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        response.status,
        response.body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(response.body.as_bytes()).await?;
    stream.flush().await
}
