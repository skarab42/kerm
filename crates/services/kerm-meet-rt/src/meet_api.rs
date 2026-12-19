//! HTTP helpers for 10-digit kMeet conference code resolution and Infomaniak `/2/profile` auto-nick.

use std::time::Duration;

use kerm_core::{
    AuthConfig, BearerToken, KermPaths, SECTION_AUTH, SecretStore, http_client_builder,
    parse_toml_section, read_response_body_bounded,
};
use reqwest::header::AUTHORIZATION;
use serde::Deserialize;
use thiserror::Error;
use tracing::debug;

use crate::{DisplayName, RoomName};

/// Production endpoint prefix for resolving 10-digit kMeet conference codes.
pub const WELCOME_CODE_BASE: &str =
    "https://welcome.infomaniak.com/api/components/meet/conference/code";

/// Production Infomaniak profile endpoint used for one-shot lobby auto-nick prefill.
pub const PROFILE_URL: &str = "https://api.infomaniak.com/2/profile";

const CODE_RESOLVE_TIMEOUT: Duration = Duration::from_secs(5);
const PROFILE_FETCH_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_CODE_RESPONSE_BYTES: usize = 64 * 1024;
const MAX_PROFILE_RESPONSE_BYTES: usize = 256 * 1024;

/// Failure reasons when resolving a 10-digit kMeet conference code.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CodeResolveError {
    /// Server returned HTTP 404 or an error envelope (invalid/expired code).
    #[error("meeting code not found")]
    NotFound,
    /// Network, TLS, timeout, or malformed response payload failure.
    #[error("meeting code resolution failed: {0}")]
    Transport(String),
}

/// Resolves a 10-digit kMeet conference code against Infomaniak's public welcome endpoint.
///
/// # Errors
///
/// Returns [`CodeResolveError::NotFound`] if the code does not exist or has expired, or
/// [`CodeResolveError::Transport`] on network, HTTP, or payload errors.
pub async fn resolve_meeting_code(digits: &str) -> Result<RoomName, CodeResolveError> {
    resolve_meeting_code_from_base(WELCOME_CODE_BASE, digits, true).await
}

async fn resolve_meeting_code_from_base(
    base_url: &str,
    digits: &str,
    https_only: bool,
) -> Result<RoomName, CodeResolveError> {
    let client = http_client_builder(
        concat!("kerm-meet/", env!("CARGO_PKG_VERSION")),
        CODE_RESOLVE_TIMEOUT,
    )
    .https_only(https_only)
    .build()
    .map_err(|err| CodeResolveError::Transport(err.to_string()))?;

    let url = format!("{}/{digits}", base_url.trim_end_matches('/'));
    let mut response = client
        .get(&url)
        .send()
        .await
        .map_err(|err| CodeResolveError::Transport(err.to_string()))?;

    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(CodeResolveError::NotFound);
    }
    if !response.status().is_success() {
        return Err(CodeResolveError::Transport(format!(
            "HTTP {}",
            response.status().as_u16()
        )));
    }

    let body = read_response_body_bounded(&mut response, MAX_CODE_RESPONSE_BYTES, false)
        .await
        .map_err(|err| CodeResolveError::Transport(err.to_string()))?;
    parse_code_response(&body)
}

#[derive(Deserialize)]
struct CodeEnvelope {
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    data: Option<CodeData>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct CodeData {
    #[serde(default)]
    name: Option<String>,
}

fn parse_code_response(body: &[u8]) -> Result<RoomName, CodeResolveError> {
    let parsed: CodeEnvelope =
        serde_json::from_slice(body).map_err(|err| CodeResolveError::Transport(err.to_string()))?;

    if parsed
        .result
        .as_deref()
        .is_some_and(|r| r.eq_ignore_ascii_case("error"))
    {
        return Err(CodeResolveError::NotFound);
    }

    let raw_name = parsed
        .data
        .and_then(|d| d.name)
        .or(parsed.name)
        .ok_or(CodeResolveError::NotFound)?;

    RoomName::parse(&raw_name).map_err(|err| CodeResolveError::Transport(err.to_string()))
}

/// Resolves an Infomaniak API token from [`SecretStore`] (`KERM_MEET_API_TOKEN` ->
/// `KERM_API_TOKEN`) for optional `/2/profile` auto-nick lookup.
#[must_use]
pub fn load_profile_token(paths: KermPaths, isolated: bool) -> Option<BearerToken> {
    let secret_store = if isolated {
        SecretStore::isolated(paths)
    } else {
        let table = paths.load_config_table_or_default();
        let auth: AuthConfig = parse_toml_section(&table, SECTION_AUTH);
        SecretStore::new(paths, auth.backend)
    };
    resolve_profile_token(&secret_store)
}

fn resolve_profile_token(store: &SecretStore) -> Option<BearerToken> {
    let raw = store.resolve_token("meet")?;
    BearerToken::parse(&raw)
        .inspect_err(|err| debug!(error = %err, "ignoring invalid token for profile auto-nick"))
        .ok()
}

/// Fetches the authenticated user's display name from `GET https://api.infomaniak.com/2/profile`.
///
/// Silently returns `None` (logging at `debug!` without exposing the token) on any error or timeout.
pub async fn fetch_profile_display_name(token: &BearerToken) -> Option<DisplayName> {
    fetch_profile_display_name_from_url(PROFILE_URL, token, true).await
}

async fn fetch_profile_display_name_from_url(
    url: &str,
    token: &BearerToken,
    https_only: bool,
) -> Option<DisplayName> {
    let bytes = send_profile_request(url, token, https_only).await?;
    parse_profile_display_name(&bytes)
}

async fn send_profile_request(url: &str, token: &BearerToken, https_only: bool) -> Option<Vec<u8>> {
    let header = token
        .to_header_value()
        .inspect_err(|err| debug!(error = %err, "skipping profile auto-nick: invalid header"))
        .ok()?;
    let client = http_client_builder(
        concat!("kerm-meet/", env!("CARGO_PKG_VERSION")),
        PROFILE_FETCH_TIMEOUT,
    )
    .https_only(https_only)
    .build()
    .inspect_err(|err| debug!(error = %err, "skipping profile auto-nick: HTTP client build failed"))
    .ok()?;
    let mut response = client
        .get(url)
        .header(AUTHORIZATION, header)
        .send()
        .await
        .inspect_err(|err| debug!(error = %err, "profile auto-nick request failed"))
        .ok()?;
    if !response.status().is_success() {
        debug!(
            status = response.status().as_u16(),
            "profile auto-nick returned non-success status"
        );
        return None;
    }
    read_response_body_bounded(&mut response, MAX_PROFILE_RESPONSE_BYTES, false)
        .await
        .inspect_err(|err| debug!(error = %err, "profile auto-nick failed reading body"))
        .ok()
}

#[derive(Deserialize)]
struct ProfileEnvelope {
    #[serde(default)]
    data: Option<ProfileData>,
}

#[derive(Deserialize)]
struct ProfileData {
    #[serde(default, rename = "display_name")]
    display: Option<String>,
    #[serde(default, rename = "first_name")]
    first: Option<String>,
    #[serde(default, rename = "last_name")]
    last: Option<String>,
}

/// Parses a validated [`DisplayName`] from an Infomaniak `/2/profile` JSON response body,
/// falling back from `display_name` to `first_name` + `last_name`.
#[must_use]
pub fn parse_profile_display_name(body: &[u8]) -> Option<DisplayName> {
    let envelope: ProfileEnvelope = serde_json::from_slice(body)
        .inspect_err(|err| debug!(error = %err, "failed to decode profile auto-nick JSON"))
        .ok()?;
    let data = envelope.data?;
    if let Some(name) = data.display.as_deref().map(str::trim)
        && !name.is_empty()
        && let Ok(valid) = DisplayName::parse(name)
    {
        return Some(valid);
    }
    let first = data.first.as_deref().map_or("", str::trim);
    let last = data.last.as_deref().map_or("", str::trim);
    let combined = format!("{first} {last}");
    let combined = combined.trim();
    if combined.is_empty() {
        return None;
    }
    DisplayName::parse(combined)
        .inspect_err(|err| debug!(error = %err, "profile auto-nick failed DisplayName validation"))
        .ok()
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::mpsc,
        thread,
    };

    use kerm_core::{AuthBackend, BearerToken, KermPaths, SecretStore};

    use super::{
        CodeResolveError, fetch_profile_display_name_from_url, parse_code_response,
        parse_profile_display_name, resolve_meeting_code_from_base, resolve_profile_token,
    };

    fn spawn_once(
        response: impl Into<String>,
    ) -> Result<(String, mpsc::Receiver<String>), std::io::Error> {
        let response = response.into();
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 4096];
                let raw_req = stream
                    .read(&mut buf)
                    .map_or_default(|n| String::from_utf8_lossy(&buf[..n]).into_owned());
                drop(tx.send(raw_req));
                drop(stream.write_all(response.as_bytes()));
                drop(stream.flush());
            }
        });
        Ok((format!("http://{addr}"), rx))
    }

    #[test]
    fn parses_code_response_envelope_and_flat_payloads() {
        let wrapped = br#"{"result":"success","data":{"hostname":"kmeet.infomaniak.com","name":"weekly-standup"}}"#;
        assert_eq!(
            parse_code_response(wrapped)
                .ok()
                .map(|r| r.as_str().to_owned()),
            Some("weekly-standup".to_owned())
        );

        let flat = br#"{"hostname":"kmeet.infomaniak.com","name":"flat-room"}"#;
        assert_eq!(
            parse_code_response(flat)
                .ok()
                .map(|r| r.as_str().to_owned()),
            Some("flat-room".to_owned())
        );

        let err = br#"{"result":"error","error":{"code":"not_found"}}"#;
        assert_eq!(parse_code_response(err), Err(CodeResolveError::NotFound));
    }

    #[test]
    fn parses_profile_display_name_with_first_last_fallback() {
        let full = br#"{"result":"success","data":{"display_name":"Alice Martin","first_name":"A","last_name":"M"}}"#;
        assert_eq!(
            parse_profile_display_name(full).map(|d| d.as_str().to_owned()),
            Some("Alice Martin".to_owned())
        );

        let fallback = br#"{"result":"success","data":{"display_name":"","first_name":"Bob","last_name":"Dupont"}}"#;
        assert_eq!(
            parse_profile_display_name(fallback).map(|d| d.as_str().to_owned()),
            Some("Bob Dupont".to_owned())
        );

        let empty = br#"{"result":"success","data":{"display_name":null,"first_name":"","last_name":null}}"#;
        assert_eq!(parse_profile_display_name(empty), None);
    }

    #[tokio::test]
    async fn resolves_meeting_code_and_handles_not_found_and_server_error_over_http()
    -> Result<(), Box<dyn std::error::Error>> {
        let body =
            r#"{"result":"success","data":{"hostname":"kmeet.infomaniak.com","name":"demo1"}}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let (base_ok, req_rx) = spawn_once(resp)?;
        let room = resolve_meeting_code_from_base(&base_ok, "1234567890", false).await;
        assert_eq!(
            room.ok().map(|r| r.as_str().to_owned()),
            Some("demo1".to_owned())
        );
        let raw_req = req_rx.recv()?;
        assert!(
            raw_req.starts_with("GET /1234567890 HTTP/1.1\r\n"),
            "unexpected HTTP request line: {raw_req:?}"
        );

        let (base_404, _) = spawn_once("HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\n{}")?;
        let missing = resolve_meeting_code_from_base(&base_404, "0000000000", false).await;
        assert_eq!(missing, Err(CodeResolveError::NotFound));

        let (base_500, _) =
            spawn_once("HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n")?;
        let failed = resolve_meeting_code_from_base(&base_500, "1234567890", false).await;
        assert!(
            matches!(failed, Err(CodeResolveError::Transport(ref msg)) if msg.contains("500")),
            "expected Transport error for HTTP 500, got {failed:?}"
        );
        Ok(())
    }

    #[tokio::test]
    async fn fetches_profile_display_name_with_bearer_header_and_handles_non_200()
    -> Result<(), Box<dyn std::error::Error>> {
        let body = r#"{"result":"success","data":{"display_name":"Claire Moreau"}}"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let (url, req_rx) = spawn_once(resp)?;
        let token = BearerToken::parse("test-token-123")?;
        let name = fetch_profile_display_name_from_url(&url, &token, false).await;
        assert_eq!(
            name.map(|d| d.as_str().to_owned()),
            Some("Claire Moreau".to_owned())
        );
        let raw_req = req_rx.recv()?;
        assert!(
            raw_req
                .to_ascii_lowercase()
                .contains("authorization: bearer test-token-123"),
            "missing Bearer authorization header in request: {raw_req:?}"
        );

        let (err_url, _) = spawn_once("HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n")?;
        assert_eq!(
            fetch_profile_display_name_from_url(&err_url, &token, false).await,
            None
        );
        Ok(())
    }

    #[test]
    fn resolves_profile_token_from_secret_store_and_rejects_invalid_values()
    -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let paths = KermPaths::from_dir(tmp.path().to_path_buf(), false);

        // Missing token returns None.
        let empty_store =
            SecretStore::with_unavailable_keyring(paths.clone(), AuthBackend::Env, "test");
        assert!(resolve_profile_token(&empty_store).is_none());

        // Service-specific token overrides global token.
        let valid_store =
            SecretStore::with_unavailable_keyring(paths.clone(), AuthBackend::Env, "test")
                .with_env_lookup(|key| match key {
                    "KERM_MEET_API_TOKEN" => Some("meet-secret-token".to_owned()),
                    "KERM_API_TOKEN" => Some("global-secret-token".to_owned()),
                    _ => None,
                });
        let resolved = resolve_profile_token(&valid_store);
        assert_eq!(
            resolved.as_ref().map(BearerToken::expose_secret),
            Some("meet-secret-token")
        );

        // Invalid token (control character) is safely ignored as None.
        let invalid_store = SecretStore::with_unavailable_keyring(paths, AuthBackend::Env, "test")
            .with_env_lookup(|key| {
                (key == "KERM_MEET_API_TOKEN").then(|| "bad\x07token".to_owned())
            });
        assert!(resolve_profile_token(&invalid_store).is_none());
        Ok(())
    }

    #[tokio::test]
    async fn oversized_chunked_meet_api_responses_abort_early()
    -> Result<(), Box<dyn std::error::Error>> {
        // Unterminated chunked stream exceeding both 64 KiB (code) and 256 KiB (profile) caps.
        let chunk = format!("{:x}\r\n{}\r\n", 16 * 1024, "z".repeat(16 * 1024));
        let mut resp = String::from("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
        for _ in 0..20 {
            resp.push_str(&chunk);
        }

        let (code_base, _) = spawn_once(resp.clone())?;
        let code_res = resolve_meeting_code_from_base(&code_base, "1234567890", false).await;
        assert!(
            matches!(code_res, Err(CodeResolveError::Transport(ref msg)) if msg.contains("maximum allowed size")),
            "expected Transport size-limit error, got {code_res:?}"
        );

        let (profile_url, _) = spawn_once(resp)?;
        let token = BearerToken::parse("test-token-123")?;
        let profile_res = fetch_profile_display_name_from_url(&profile_url, &token, false).await;
        assert_eq!(profile_res, None);
        Ok(())
    }

    #[test]
    fn isolated_load_profile_token_reads_only_isolated_env_and_never_touches_keyring()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let paths = KermPaths::from_dir(dir.path().to_path_buf(), true);
        std::fs::write(paths.config_path(), "[auth]\nbackend = \"keyring\"\n")?;
        std::fs::write(
            paths.env_path(),
            "KERM_MEET_API_TOKEN=isolated-meet-token\n",
        )?;

        let token = super::load_profile_token(paths, true);
        assert_eq!(
            token.as_ref().map(BearerToken::expose_secret),
            Some("isolated-meet-token")
        );
        Ok(())
    }
}
