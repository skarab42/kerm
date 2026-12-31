//! Deterministic loopback HTTP tests for the external image proxy (`GET /api/v4/image`).

#[path = "support/http.rs"]
mod http_harness;

use http_harness::{http_json_response, make_client, spawn_single_response_server};
use kerm_chat_api::{ApiError, Subdomain};

fn http_binary_response(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(body);
    out
}

#[tokio::test]
async fn download_proxied_image_sends_encoded_query_and_bearer_to_workspace_host()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let payload = b"PNG-MOCK-BYTES";
    let resp = String::from_utf8(http_binary_response("200 OK", "image/png", payload))?;
    let (url, rx) = spawn_single_response_server(resp)?;

    let bytes = make_client(url)?
        .download_proxied_image(&sub, "https://cdn.example.com/pic.png?w=320", 1024)
        .await?;
    assert_eq!(bytes, payload);

    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        "GET /api/v4/image?url=https%3A%2F%2Fcdn.example.com%2Fpic.png%3Fw%3D320 HTTP/1.1"
    );
    assert!(
        req.headers
            .contains("authorization: bearer ik_test_token_42")
    );
    assert_eq!(req.body, "");
    Ok(())
}

#[tokio::test]
async fn download_proxied_image_propagates_http_error_status()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let body = r#"{"id":"api.image.proxy.app_error","message":"Image proxy disabled"}"#;
    let (url, _rx) = spawn_single_response_server(http_json_response("403 Forbidden", body))?;

    let err = make_client(url)?
        .download_proxied_image(&sub, "https://cdn.example.com/pic.png", 1024)
        .await
        .err();
    assert!(matches!(
        err,
        Some(ApiError::Forbidden {
            code: Some(ref c),
            reason: Some(ref r),
        }) if c == "api.image.proxy.app_error" && r == "Image proxy disabled"
    ));
    Ok(())
}

#[tokio::test]
async fn download_proxied_image_enforces_max_bytes_cap() -> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let oversized = vec![b'X'; 512];
    let resp = String::from_utf8(http_binary_response("200 OK", "image/png", &oversized))?;
    let (url, _rx) = spawn_single_response_server(resp)?;

    let err = make_client(url)?
        .download_proxied_image(&sub, "https://cdn.example.com/big.png", 128)
        .await
        .err();
    assert!(
        matches!(
            err,
            Some(ApiError::InvalidInput {
                field: "response",
                ..
            })
        ),
        "expected InvalidInput(response) for oversized proxied image, got {err:?}"
    );
    Ok(())
}
