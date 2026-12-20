//! Multi-response loopback HTTP tests for bounded retry and backoff in `ChatClient`.
#![expect(
    clippy::let_underscore_must_use,
    reason = "loopback test servers ignore expected peer disconnects during teardown"
)]

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use kerm_chat_api::{
    ApiError, BearerToken, ChatClient, HostResolver, RetryPolicy, Subdomain,
    models::post::CreatePostRequest,
};
use url::Url;
use uuid::Uuid;

struct ServerHandle {
    url: Url,
    requests_seen: Arc<AtomicUsize>,
    captured_bodies: Arc<Mutex<Vec<String>>>,
}

impl ServerHandle {
    fn request_count(&self) -> usize {
        self.requests_seen.load(Ordering::SeqCst)
    }

    fn bodies(&self) -> Vec<String> {
        self.captured_bodies
            .lock()
            .map_or_default(|guard| guard.clone())
    }
}

fn spawn_sequence_server(responses: Vec<String>) -> Result<ServerHandle, std::io::Error> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let requests_seen = Arc::new(AtomicUsize::new(0));
    let captured_bodies = Arc::new(Mutex::new(Vec::new()));

    let seen_clone = Arc::clone(&requests_seen);
    let bodies_clone = Arc::clone(&captured_bodies);
    thread::spawn(move || {
        for response in responses {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let body = read_http_body(&mut stream);
            seen_clone.fetch_add(1, Ordering::SeqCst);
            if let Ok(mut guard) = bodies_clone.lock() {
                guard.push(body);
            }
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });

    let url = Url::parse(&format!("http://{addr}")).map_err(std::io::Error::other)?;
    Ok(ServerHandle {
        url,
        requests_seen,
        captured_bodies,
    })
}

fn read_http_body(stream: &mut TcpStream) -> String {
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
            content_len = header_text
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    if name.eq_ignore_ascii_case("content-length") {
                        value.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
        }
        if let Some(end) = header_end
            && raw.len() >= end + content_len
        {
            break;
        }
    }

    let split = header_end.unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[split..]).into_owned()
}

fn http_response(status_line: &str, extra_headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status_line}\r\nConnection: close\r\nContent-Type: application/json\r\n{extra_headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn fast_policy() -> RetryPolicy {
    RetryPolicy::default()
        .with_max_retries(3)
        .with_min_delay(Duration::from_millis(5))
        .with_max_delay(Duration::from_millis(20))
        .with_max_retry_after(Duration::from_secs(5))
        .with_jitter(false)
}

fn make_retry_client(base_url: Url, policy: RetryPolicy) -> Result<ChatClient, ApiError> {
    let token = BearerToken::parse("ik_test_token_retry")?;
    let resolver = HostResolver::with_overrides(base_url.clone(), base_url);
    Ok(ChatClient::with_resolver(&token, resolver)?.with_retry_policy(policy))
}

#[tokio::test]
async fn retries_429_with_retry_after_within_cap_and_succeeds()
-> Result<(), Box<dyn std::error::Error>> {
    let server = spawn_sequence_server(vec![
        http_response("429 Too Many Requests", "Retry-After: 0\r\n", ""),
        http_response("200 OK", "", "[]"),
    ])?;
    let client = make_retry_client(server.url.clone(), fast_policy())?;

    let servers = client.list_servers().await?;
    assert!(servers.is_empty());
    assert_eq!(server.request_count(), 2);
    Ok(())
}

#[tokio::test]
async fn fails_fast_when_429_retry_after_exceeds_cap() -> Result<(), Box<dyn std::error::Error>> {
    let server = spawn_sequence_server(vec![
        http_response("429 Too Many Requests", "Retry-After: 60\r\n", ""),
        http_response("200 OK", "", "[]"),
    ])?;
    let client = make_retry_client(server.url.clone(), fast_policy())?;

    let err = client.list_servers().await.err();
    assert!(matches!(
        err,
        Some(ApiError::RateLimited {
            retry_after_secs: Some(60)
        })
    ));
    assert_eq!(server.request_count(), 1);
    Ok(())
}

#[tokio::test]
async fn retries_503_then_500_then_200_on_get_and_readonly_post()
-> Result<(), Box<dyn std::error::Error>> {
    let get_server = spawn_sequence_server(vec![
        http_response("503 Service Unavailable", "", "busy"),
        http_response("500 Internal Server Error", "", "oops"),
        http_response("200 OK", "", "[]"),
    ])?;
    let get_client = make_retry_client(get_server.url.clone(), fast_policy())?;
    let servers = get_client.list_servers().await?;
    assert!(servers.is_empty());
    assert_eq!(get_server.request_count(), 3);

    let post_server = spawn_sequence_server(vec![
        http_response("503 Service Unavailable", "", "busy"),
        http_response("500 Internal Server Error", "", "oops"),
        http_response("200 OK", "", "[]"),
    ])?;
    let post_client = make_retry_client(post_server.url.clone(), fast_policy())?;
    let sub = Subdomain::parse("acme")?;
    let user_id = Uuid::from_u128(99);
    let users = post_client.get_users_by_ids(&sub, &[user_id]).await?;
    assert!(users.is_empty());
    assert_eq!(post_server.request_count(), 3);
    let bodies = post_server.bodies();
    assert_eq!(bodies.len(), 3);
    assert_eq!(bodies[0], bodies[1]);
    assert_eq!(bodies[1], bodies[2]);
    assert!(bodies[0].contains(&user_id.to_string()));
    Ok(())
}

#[tokio::test]
async fn exhausts_retry_budget_and_returns_final_error() -> Result<(), Box<dyn std::error::Error>> {
    let server = spawn_sequence_server(vec![
        http_response("503 Service Unavailable", "", "attempt-1"),
        http_response("503 Service Unavailable", "", "attempt-2"),
        http_response("503 Service Unavailable", "", "attempt-3"),
        http_response("503 Service Unavailable", "", "attempt-4"),
        http_response("200 OK", "", "[]"),
    ])?;
    let client = make_retry_client(server.url.clone(), fast_policy())?;

    let err = client.list_servers().await.err();
    assert!(matches!(
        err,
        Some(ApiError::HttpStatus { status: 503, ref message }) if message == "attempt-4"
    ));
    assert_eq!(server.request_count(), 4);
    Ok(())
}

#[tokio::test]
async fn never_retries_non_retryable_4xx_statuses() -> Result<(), Box<dyn std::error::Error>> {
    for (status_line, expect_unauthorized) in [
        ("400 Bad Request", false),
        ("401 Unauthorized", true),
        ("404 Not Found", false),
    ] {
        let server = spawn_sequence_server(vec![
            http_response(status_line, "", r#"{"message":"nope"}"#),
            http_response("200 OK", "", "[]"),
        ])?;
        let client = make_retry_client(server.url.clone(), fast_policy())?;
        let err = client.list_servers().await.err();
        if expect_unauthorized {
            assert!(matches!(err, Some(ApiError::Unauthorized { .. })));
        } else {
            assert!(matches!(err, Some(ApiError::HttpStatus { .. })));
        }
        assert_eq!(
            server.request_count(),
            1,
            "expected no retry for {status_line}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn never_retries_mutations_or_broadcasting_auth() -> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let req = CreatePostRequest {
        channel_id: Uuid::from_u128(1),
        message: "hello".to_owned(),
        root_id: None,
        file_ids: Vec::new(),
    };

    for status_line in ["503 Service Unavailable", "429 Too Many Requests"] {
        let extra = if status_line.starts_with("429") {
            "Retry-After: 0\r\n"
        } else {
            ""
        };
        let server = spawn_sequence_server(vec![
            http_response(status_line, extra, ""),
            http_response("200 OK", "", "{}"),
        ])?;
        let client = make_retry_client(server.url.clone(), fast_policy())?;
        let res = client.create_post(&sub, &req).await;
        assert!(res.is_err());
        assert_eq!(
            server.request_count(),
            1,
            "create_post must not retry on {status_line}"
        );
    }

    let auth_server = spawn_sequence_server(vec![
        http_response("503 Service Unavailable", "", "down"),
        http_response("200 OK", "", r#"{"auth":"tok"}"#),
    ])?;
    let auth_client = make_retry_client(auth_server.url.clone(), fast_policy())?;
    let auth_err = auth_client
        .authorize_broadcasting_channel(&sub, "123.456", "private-user")
        .await
        .err();
    assert!(matches!(
        auth_err,
        Some(ApiError::HttpStatus { status: 503, .. })
    ));
    assert_eq!(auth_server.request_count(), 1);
    Ok(())
}
