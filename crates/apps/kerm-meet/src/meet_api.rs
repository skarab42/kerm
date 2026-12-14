//! HTTP helpers for 10-digit kMeet conference code resolution and Infomaniak `/2/profile` auto-nick.

use std::time::Duration;

use kerm_core::{
    AuthConfig, BearerToken, SECTION_AUTH, SecretStore, http_client_builder, parse_toml_section,
};
use kerm_meet_rt::{DisplayName, RoomName};
use kerm_tui::UiConfigStore;
use reqwest::header::AUTHORIZATION;
use serde::Deserialize;
use tracing::debug;

use crate::config::ConfigStore;

/// Production endpoint prefix for resolving 10-digit kMeet conference codes.
pub(crate) const WELCOME_CODE_BASE: &str =
    "https://welcome.infomaniak.com/api/components/meet/conference/code";

/// Production Infomaniak profile endpoint used for one-shot lobby auto-nick prefill.
pub(crate) const PROFILE_URL: &str = "https://api.infomaniak.com/2/profile";

const CODE_RESOLVE_TIMEOUT: Duration = Duration::from_secs(5);
const PROFILE_FETCH_TIMEOUT: Duration = Duration::from_secs(3);

/// Failure reasons when resolving a 10-digit kMeet conference code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CodeResolveError {
    /// Server returned HTTP 404 or an error envelope (invalid/expired code).
    NotFound,
    /// Network, TLS, timeout, or malformed response payload failure.
    Transport(String),
}

/// Parses a 10-digit kMeet conference code (accepting optional ASCII spaces and hyphens, e.g.
/// `123-4567-890` or `1234567890`) into its 10 canonical digits.
#[must_use]
pub(crate) fn parse_meeting_code(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_digit() || b == b'-' || b == b' ')
    {
        return None;
    }
    let digits: String = trimmed.chars().filter(char::is_ascii_digit).collect();
    (digits.len() == 10).then_some(digits)
}

/// Resolves a 10-digit kMeet conference code against Infomaniak's public welcome endpoint.
pub(crate) async fn resolve_meeting_code(digits: &str) -> Result<RoomName, CodeResolveError> {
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
    let response = client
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

    let body = response
        .bytes()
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

/// Resolves an Infomaniak API token from `SecretStore` (`KERM_MEET_API_TOKEN` -> `KERM_API_TOKEN`)
/// for optional `/2/profile` auto-nick lookup.
#[must_use]
pub(crate) fn load_profile_token(store: &ConfigStore) -> Option<BearerToken> {
    let paths = store.kerm_paths().clone();
    let table = paths.load_config_table_or_default();
    let auth: AuthConfig = parse_toml_section(&table, SECTION_AUTH);
    let raw = SecretStore::new(paths, auth.backend).resolve_token("meet")?;
    BearerToken::parse(&raw)
        .inspect_err(|err| debug!(error = %err, "ignoring invalid token for profile auto-nick"))
        .ok()
}

/// Fetches the authenticated user's display name from `GET https://api.infomaniak.com/2/profile`.
///
/// Silently returns `None` (logging at `debug!` without exposing the token) on any error or timeout.
pub(crate) async fn fetch_profile_display_name(token: &BearerToken) -> Option<DisplayName> {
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
    let response = client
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
    response
        .bytes()
        .await
        .inspect_err(|err| debug!(error = %err, "profile auto-nick failed reading body"))
        .ok()
        .map(|b| b.to_vec())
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

pub(crate) fn parse_profile_display_name(body: &[u8]) -> Option<DisplayName> {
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
        thread,
    };

    use kerm_core::BearerToken;

    use super::{
        CodeResolveError, fetch_profile_display_name_from_url, parse_code_response,
        parse_meeting_code, parse_profile_display_name, resolve_meeting_code_from_base,
    };

    fn spawn_once(response: &'static str) -> Result<String, std::io::Error> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 1024];
                drop(stream.read(&mut buf));
                drop(stream.write_all(response.as_bytes()));
                drop(stream.flush());
            }
        });
        Ok(format!("http://{addr}"))
    }

    #[test]
    fn parses_valid_ten_digit_codes_and_rejects_others() {
        assert_eq!(
            parse_meeting_code("123-4567-890").as_deref(),
            Some("1234567890")
        );
        assert_eq!(
            parse_meeting_code("  1234567890  ").as_deref(),
            Some("1234567890")
        );
        assert_eq!(
            parse_meeting_code("123 456 7890").as_deref(),
            Some("1234567890")
        );
        assert_eq!(parse_meeting_code("123456789"), None);
        assert_eq!(parse_meeting_code("12345678901"), None);
        assert_eq!(parse_meeting_code("room-1234567890"), None);
        assert_eq!(parse_meeting_code("standup-dev"), None);
        assert_eq!(parse_meeting_code(""), None);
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
    async fn resolves_meeting_code_and_handles_not_found_over_http()
    -> Result<(), Box<dyn std::error::Error>> {
        let body =
            r#"{"result":"success","data":{"hostname":"kmeet.infomaniak.com","name":"demo1"}}"#;
        let resp = Box::leak(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_boxed_str(),
        );
        let base_ok = spawn_once(resp)?;
        let room = resolve_meeting_code_from_base(&base_ok, "1234567890", false).await;
        assert_eq!(
            room.ok().map(|r| r.as_str().to_owned()),
            Some("demo1".to_owned())
        );

        let base_404 = spawn_once("HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\n{}")?;
        let missing = resolve_meeting_code_from_base(&base_404, "0000000000", false).await;
        assert_eq!(missing, Err(CodeResolveError::NotFound));
        Ok(())
    }

    #[tokio::test]
    async fn fetches_profile_display_name_over_http() -> Result<(), Box<dyn std::error::Error>> {
        let body = r#"{"result":"success","data":{"display_name":"Claire Moreau"}}"#;
        let resp = Box::leak(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_boxed_str(),
        );
        let url = spawn_once(resp)?;
        let token = BearerToken::parse("test-token-123")?;
        let name = fetch_profile_display_name_from_url(&url, &token, false).await;
        assert_eq!(
            name.map(|d| d.as_str().to_owned()),
            Some("Claire Moreau".to_owned())
        );
        Ok(())
    }
}
