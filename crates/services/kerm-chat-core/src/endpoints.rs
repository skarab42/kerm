//! Loopback-only HTTP API and WebSocket endpoint overrides for offline demo and test runs.

use std::fmt;

use kerm_chat_api::{ApiError, BearerToken, ChatClient, HostResolver};
use kerm_chat_rt::{PusherConfig, WorkspaceSubscription};
use kerm_core::{LoopbackUrlError, parse_loopback_url};
use thiserror::Error;
use url::Url;

/// Endpoint override target that failed loopback validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointTarget {
    /// Local `http://` origin overriding kChat REST API hosts (`--api-url`).
    Api,
    /// Local `ws://` URL overriding the Pusher WebSocket endpoint (`--ws-url`).
    Ws,
}

impl EndpointTarget {
    /// Returns the required URL scheme for this target (`"http"` or `"ws"`).
    #[must_use]
    pub const fn expected_scheme(self) -> &'static str {
        self.spec().scheme
    }

    /// Returns the canonical CLI flag associated with this target (`"--api-url"` or `"--ws-url"`).
    #[must_use]
    pub const fn cli_flag(self) -> &'static str {
        self.spec().flag
    }

    const fn spec(self) -> EndpointTargetSpec {
        match self {
            Self::Api => EndpointTargetSpec {
                scheme: "http",
                flag: "--api-url",
                forbid_query_or_fragment: true,
            },
            Self::Ws => EndpointTargetSpec {
                scheme: "ws",
                flag: "--ws-url",
                forbid_query_or_fragment: false,
            },
        }
    }
}

struct EndpointTargetSpec {
    scheme: &'static str,
    flag: &'static str,
    forbid_query_or_fragment: bool,
}

impl fmt::Display for EndpointTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.cli_flag())
    }
}

/// Failure returned by [`EndpointOverrides::parse`] when an override URL is invalid or violates
/// loopback constraints.
#[derive(Debug, Error)]
#[error("invalid {target} endpoint override: {source}")]
pub struct EndpointOverrideError {
    /// Which endpoint override failed validation (`Api` or `Ws`).
    pub target: EndpointTarget,
    /// Underlying loopback URL validation failure.
    #[source]
    pub source: LoopbackUrlError,
}

/// Optional loopback-only HTTP API and Pusher WebSocket endpoint overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EndpointOverrides {
    /// Local `http://` origin overriding both root and workspace kChat API hosts.
    pub api_url: Option<Url>,
    /// Local `ws://` URL overriding the Pusher WebSocket endpoint.
    pub ws_url: Option<Url>,
}

impl EndpointOverrides {
    /// Parses and validates optional HTTP API and WebSocket endpoint overrides.
    ///
    /// Both URLs are strictly restricted to loopback hosts (`localhost`, `127.0.0.1`, `[::1]`)
    /// without embedded credentials so local overrides can never redirect traffic to remote hosts.
    ///
    /// # Errors
    ///
    /// Returns [`EndpointOverrideError`] if either URL fails parsing or violates loopback rules.
    pub fn parse(
        api_url: Option<&str>,
        ws_url: Option<&str>,
    ) -> Result<Self, EndpointOverrideError> {
        let api_url = api_url
            .map(|raw| validate_target(raw, EndpointTarget::Api))
            .transpose()?;
        let ws_url = ws_url
            .map(|raw| validate_target(raw, EndpointTarget::Ws))
            .transpose()?;
        Ok(Self { api_url, ws_url })
    }

    /// Returns `true` when either the API or WebSocket override is active.
    #[must_use]
    pub const fn is_overridden(&self) -> bool {
        self.api_url.is_some() || self.ws_url.is_some()
    }

    /// Returns `true` when `api_url` is active without `ws_url`, so Pusher must not dial
    /// production `wss://ws-kchat.infomaniak.com`.
    #[must_use]
    pub const fn disables_realtime(&self) -> bool {
        self.api_url.is_some() && self.ws_url.is_none()
    }

    /// Builds a [`ChatClient`] targeting either the loopback override or production Infomaniak
    /// hosts.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] if the underlying HTTP client fails to initialize.
    pub fn build_chat_client(&self, token: &BearerToken) -> Result<ChatClient, ApiError> {
        self.api_url.as_ref().map_or_else(
            || ChatClient::new(token),
            |api_url| {
                let resolver = HostResolver::with_overrides(api_url.clone(), api_url.clone());
                ChatClient::with_resolver(token, resolver)
            },
        )
    }

    /// Builds a [`PusherConfig`] with `ws_url_override` applied when configured.
    #[must_use]
    pub fn build_pusher_config(&self, subscriptions: Vec<WorkspaceSubscription>) -> PusherConfig {
        let mut config = PusherConfig::new(subscriptions);
        config.ws_url_override.clone_from(&self.ws_url);
        config
    }
}

fn validate_target(raw: &str, target: EndpointTarget) -> Result<Url, EndpointOverrideError> {
    let spec = target.spec();
    parse_loopback_url(raw, spec.scheme, spec.forbid_query_or_fragment)
        .map_err(|source| EndpointOverrideError { target, source })
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    use kerm_chat_api::{BearerToken, Subdomain};
    use kerm_chat_rt::WorkspaceSubscription;
    use kerm_core::LoopbackUrlError;
    use url::Url;
    use uuid::Uuid;

    use super::{EndpointOverrides, EndpointTarget};

    #[test]
    fn accepts_valid_loopback_api_and_ws_urls() -> Result<(), Box<dyn std::error::Error>> {
        for api in [
            "http://127.0.0.1:8080",
            "http://localhost:8080",
            "http://[::1]:8080",
        ] {
            let overrides = EndpointOverrides::parse(Some(api), None)?;
            assert!(overrides.is_overridden());
            assert!(overrides.disables_realtime());
            assert_eq!(overrides.api_url, Some(Url::parse(api)?));
            assert!(overrides.ws_url.is_none());
        }

        for ws in [
            "ws://127.0.0.1:8080/ws",
            "ws://localhost:8080/app/kchat",
            "ws://[::1]:8080/app/kchat?protocol=7&client=js",
        ] {
            let overrides = EndpointOverrides::parse(None, Some(ws))?;
            assert!(overrides.is_overridden());
            assert!(!overrides.disables_realtime());
            assert_eq!(overrides.ws_url, Some(Url::parse(ws)?));
        }

        let both = EndpointOverrides::parse(
            Some("http://127.0.0.1:8080"),
            Some("ws://127.0.0.1:8080/ws"),
        )?;
        assert!(both.is_overridden());
        assert!(!both.disables_realtime());

        let none = EndpointOverrides::default();
        assert!(!none.is_overridden());
        assert!(!none.disables_realtime());

        Ok(())
    }

    #[test]
    fn rejects_invalid_or_non_loopback_api_urls() {
        for bad_api in [
            "https://example.com",
            "https://127.0.0.1:8080",
            "http://192.168.1.10:8080",
            "http://user:pass@127.0.0.1:8080",
            "http://user@127.0.0.1:8080",
            "http://127.0.0.1:8080?x=1",
            "http://127.0.0.1:8080#frag",
            "not-a-url",
            "",
        ] {
            let res = EndpointOverrides::parse(Some(bad_api), None);
            assert!(
                matches!(res, Err(ref err) if err.target == EndpointTarget::Api),
                "expected --api-url '{bad_api}' to fail with EndpointTarget::Api"
            );
        }

        let scheme_err = EndpointOverrides::parse(Some("https://127.0.0.1:8080"), None);
        assert!(matches!(
            scheme_err,
            Err(err) if err.target == EndpointTarget::Api
                && matches!(err.source, LoopbackUrlError::InvalidScheme)
        ));
    }

    #[test]
    fn rejects_invalid_or_non_loopback_ws_urls() {
        for bad_ws in [
            "wss://127.0.0.1:8080",
            "wss://127.0.0.1:8080/ws",
            "ws://example.com/ws",
            "ws://192.168.1.10:8080/ws",
            "ws://user:pass@127.0.0.1:8080/ws",
            "http://127.0.0.1:8080/ws",
            "not-a-url",
            "",
        ] {
            let res = EndpointOverrides::parse(None, Some(bad_ws));
            assert!(
                matches!(res, Err(ref err) if err.target == EndpointTarget::Ws),
                "expected --ws-url '{bad_ws}' to fail with EndpointTarget::Ws"
            );
        }
    }

    #[test]
    fn build_pusher_config_applies_ws_url_override() -> Result<(), Box<dyn std::error::Error>> {
        let sub = WorkspaceSubscription {
            subdomain: Subdomain::parse("acme")?,
            team_id: Uuid::nil(),
            team_user_id: Uuid::nil(),
            ik_user_id: 1,
        };
        let plain = EndpointOverrides::default().build_pusher_config(vec![sub.clone()]);
        assert!(plain.ws_url_override.is_none());

        let ws_raw = "ws://127.0.0.1:9090/app/kchat";
        let overrides = EndpointOverrides::parse(None, Some(ws_raw))?;
        let configured = overrides.build_pusher_config(vec![sub]);
        assert_eq!(configured.ws_url_override, Some(Url::parse(ws_raw)?));
        Ok(())
    }

    #[tokio::test]
    async fn build_chat_client_routes_requests_to_loopback_api_override()
    -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let server = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 1024];
                if stream.read(&mut buf).is_ok() {
                    let body = r#"[{"id":"550e8400-e29b-41d4-a716-446655440000","name":"demo","display_name":"Demo"}]"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    if stream.write_all(resp.as_bytes()).is_ok() {
                        drop(stream.flush());
                    }
                }
            }
        });

        let overrides = EndpointOverrides::parse(Some(&format!("http://{addr}")), None)?;
        let token = BearerToken::parse("demo_loopback_token")?;
        let client = overrides.build_chat_client(&token)?;
        let servers = client.list_servers().await?;
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].name.as_str(), "demo");
        assert!(server.join().is_ok());
        Ok(())
    }
}
