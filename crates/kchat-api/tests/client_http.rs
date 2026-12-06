//! Deterministic loopback HTTP tests for `KchatClient` request encoding and error decoding.

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::mpsc,
    thread,
};

use kchat_api::{
    ApiError, BearerToken, ChannelPostsQuery, HostResolver, KchatClient, Subdomain,
    models::post::CreatePostRequest,
};
use url::Url;
use uuid::Uuid;

struct CapturedRequest {
    request_line: String,
    headers: String,
    body: String,
}

fn spawn_single_response_server(
    response: &'static str,
) -> Result<(Url, mpsc::Receiver<CapturedRequest>), std::io::Error> {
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

fn read_http_request(stream: &mut std::net::TcpStream) -> CapturedRequest {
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

fn make_client(base_url: Url) -> Result<KchatClient, ApiError> {
    let token = BearerToken::parse("ik_test_token_42")?;
    let resolver = HostResolver::with_overrides(base_url.clone(), base_url);
    KchatClient::with_resolver(&token, resolver)
}

#[tokio::test]
async fn sends_bearer_header_and_query_params_on_list_servers()
-> Result<(), Box<dyn std::error::Error>> {
    let response =
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n[]";
    let (url, rx) = spawn_single_response_server(response)?;
    let client = make_client(url)?;

    let servers = client.list_servers().await?;
    assert!(servers.is_empty());

    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        "GET /api/v4/users/me/servers?user=true&status=true HTTP/1.1"
    );
    assert!(
        req.headers
            .contains("authorization: bearer ik_test_token_42")
    );
    Ok(())
}

#[tokio::test]
async fn encodes_broadcasting_auth_as_form_urlencoded() -> Result<(), Box<dyn std::error::Error>> {
    let body = r#"{"auth":"key:sig"}"#;
    let response = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_boxed_str(),
    );
    let (url, rx) = spawn_single_response_server(response)?;
    let client = make_client(url)?;
    let sub = Subdomain::parse("acme")?;

    let auth = client
        .authorize_broadcasting_channel(&sub, "123.456", "private-team.abc")
        .await?;
    assert_eq!(auth.auth, "key:sig");

    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /broadcasting/auth HTTP/1.1");
    assert!(
        req.headers
            .contains("content-type: application/x-www-form-urlencoded")
    );
    assert!(req.body.contains("socket_id=123.456"));
    assert!(req.body.contains("channel_name=private-team.abc"));
    Ok(())
}

#[tokio::test]
async fn parses_infomaniak_and_mattermost_unauthorized_bodies()
-> Result<(), Box<dyn std::error::Error>> {
    let ik_body =
        r#"{"result":"error","error":{"code":"not_authorized","description":"Token expired"}}"#;
    let ik_resp = Box::leak(
        format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{ik_body}",
            ik_body.len()
        )
        .into_boxed_str(),
    );
    let (url, _) = spawn_single_response_server(ik_resp)?;
    let err = make_client(url)?.list_servers().await.err();
    assert!(matches!(
        err,
        Some(ApiError::Unauthorized {
            status: 401,
            code: Some(ref c),
            reason: Some(ref r),
        }) if c == "not_authorized" && r == "Token expired"
    ));

    let mm_body = r#"{"id":"api.context.permissions.app_error","message":"Missing scope"}"#;
    let mm_resp = Box::leak(
        format!(
            "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{mm_body}",
            mm_body.len()
        )
        .into_boxed_str(),
    );
    let (url, _) = spawn_single_response_server(mm_resp)?;
    let err = make_client(url)?.list_servers().await.err();
    assert!(matches!(
        err,
        Some(ApiError::Unauthorized {
            status: 403,
            code: Some(ref c),
            reason: Some(ref r),
        }) if c == "api.context.permissions.app_error" && r == "Missing scope"
    ));
    Ok(())
}

#[tokio::test]
async fn parses_rate_limit_retry_after_and_rejects_redirects()
-> Result<(), Box<dyn std::error::Error>> {
    let rate_resp =
        "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 17\r\nContent-Length: 0\r\n\r\n";
    let (url, _) = spawn_single_response_server(rate_resp)?;
    let err = make_client(url)?.list_servers().await.err();
    assert!(matches!(
        err,
        Some(ApiError::RateLimited {
            retry_after_secs: Some(17)
        })
    ));

    let redirect_resp = "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://example.invalid/steal\r\nContent-Length: 0\r\n\r\n";
    let (url, _) = spawn_single_response_server(redirect_resp)?;
    let err = make_client(url)?.list_servers().await.err();
    assert!(matches!(
        err,
        Some(ApiError::HttpStatus { status: 307, .. })
    ));
    Ok(())
}

#[tokio::test]
async fn validates_inputs_and_short_circuits_empty_batch_queries()
-> Result<(), Box<dyn std::error::Error>> {
    let url = Url::parse("http://127.0.0.1:1")?;
    let client = make_client(url)?;
    let sub = Subdomain::parse("acme")?;

    assert!(client.get_users_by_ids(&sub, &[]).await?.is_empty());
    assert_eq!(
        client.get_user_statuses_by_ids(&sub, &[]).await?,
        Vec::new()
    );

    let empty_post = CreatePostRequest {
        channel_id: Uuid::nil(),
        message: "   ".to_owned(),
        root_id: None,
    };
    assert!(matches!(
        client.create_post(&sub, &empty_post).await,
        Err(ApiError::InvalidInput {
            field: "message",
            ..
        })
    ));

    let bad_query = ChannelPostsQuery {
        before: None,
        per_page: Some(0),
    };
    assert!(matches!(
        client
            .list_channel_posts(&sub, Uuid::nil(), &bad_query)
            .await,
        Err(ApiError::InvalidInput {
            field: "per_page",
            ..
        })
    ));
    Ok(())
}
