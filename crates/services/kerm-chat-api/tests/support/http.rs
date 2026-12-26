//! Shared loopback HTTP test harness for `kerm-chat-api` integration tests.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    thread,
};

use kerm_chat_api::{ApiError, BearerToken, ChatClient, HostResolver, RetryPolicy};
use url::Url;

pub(crate) struct CapturedRequest {
    pub(crate) request_line: String,
    pub(crate) headers: String,
    pub(crate) body: String,
}

#[expect(
    clippy::let_underscore_must_use,
    reason = "loopback test servers ignore expected peer disconnects during teardown"
)]
pub(crate) fn spawn_single_response_server(
    response: impl Into<String>,
) -> Result<(Url, mpsc::Receiver<CapturedRequest>), std::io::Error> {
    let response = response.into();
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let (tx, rx) = mpsc::channel();

    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let captured = read_http_request(&mut stream);
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
            let _ = tx.send(captured);
        }
    });

    let url = Url::parse(&format!("http://{addr}")).map_err(std::io::Error::other)?;
    Ok((url, rx))
}

pub(crate) fn http_json_response(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

pub(crate) fn read_http_request(stream: &mut TcpStream) -> CapturedRequest {
    let mut raw = Vec::new();
    let mut buf = [0_u8; 4096];
    let mut header_end = None;
    let mut content_len = 0_usize;

    while let Ok(n) = stream.read(&mut buf) {
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
        if header_end.is_none()
            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
        {
            header_end = Some(pos + 4);
            let header_text = String::from_utf8_lossy(&raw[..pos]);
            content_len = parse_content_length(&header_text);
        }
        if let Some(end) = header_end
            && raw.len() >= end + content_len
        {
            break;
        }
    }

    let split = header_end.unwrap_or(raw.len());
    let header_str = String::from_utf8_lossy(&raw[..split]).into_owned();
    let body = String::from_utf8_lossy(&raw[split..]).into_owned();
    let request_line = header_str.lines().next().unwrap_or_default().to_owned();
    CapturedRequest {
        request_line,
        headers: header_str.to_ascii_lowercase(),
        body,
    }
}

fn parse_content_length(headers: &str) -> usize {
    headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
}

pub(crate) fn make_client(base_url: Url) -> Result<ChatClient, ApiError> {
    make_client_with_retry_policy(base_url, RetryPolicy::disabled())
}

pub(crate) fn make_client_with_retry_policy(
    base_url: Url,
    policy: RetryPolicy,
) -> Result<ChatClient, ApiError> {
    let token = BearerToken::parse("ik_test_token_42")?;
    let resolver = HostResolver::with_overrides(base_url.clone(), base_url);
    Ok(ChatClient::with_resolver(&token, resolver)?.with_retry_policy(policy))
}
