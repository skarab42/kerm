//! Loopback-only HTTP API and WebSocket endpoint overrides for offline demo and test runs.

use color_eyre::{
    Result,
    eyre::{bail, eyre},
};
use kerm_chat_api::{ApiError, BearerToken, ChatClient, HostResolver};
use kerm_chat_rt::{PusherConfig, WorkspaceSubscription};
use rust_i18n::t;
use url::{Host, Url};

/// Optional loopback-only HTTP API and Pusher WebSocket endpoint overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct EndpointOverrides {
    /// Local `http://` origin overriding both root and workspace kChat API hosts.
    pub(crate) api_url: Option<Url>,
    /// Local `ws://` URL overriding the Pusher WebSocket endpoint.
    pub(crate) ws_url: Option<Url>,
}

impl EndpointOverrides {
    /// Parses and validates optional `--api-url` and `--ws-url` CLI/environment overrides.
    ///
    /// Both URLs are strictly restricted to loopback hosts (`localhost`, `127.0.0.1`, `[::1]`)
    /// without embedded credentials so local overrides can never redirect traffic to remote hosts.
    ///
    /// # Errors
    ///
    /// Returns a [`color_eyre::Report`] if either URL fails parsing or violates loopback rules.
    pub(crate) fn from_cli(api_url: Option<&str>, ws_url: Option<&str>) -> Result<Self> {
        let api_url = api_url
            .map(|raw| validate_loopback_url(raw, "http", "--api-url", true))
            .transpose()?;
        let ws_url = ws_url
            .map(|raw| validate_loopback_url(raw, "ws", "--ws-url", false))
            .transpose()?;
        Ok(Self { api_url, ws_url })
    }

    /// Returns `true` when either `--api-url` or `--ws-url` override is active.
    pub(crate) const fn is_overridden(&self) -> bool {
        self.api_url.is_some() || self.ws_url.is_some()
    }

    /// Returns `true` when `--api-url` is active without `--ws-url`, so Pusher must not dial
    /// production `wss://ws-kchat.infomaniak.com`.
    pub(crate) const fn disables_realtime(&self) -> bool {
        self.api_url.is_some() && self.ws_url.is_none()
    }

    /// Builds a [`ChatClient`] targeting either the loopback override or production Infomaniak hosts.
    pub(crate) fn build_chat_client(&self, token: &BearerToken) -> Result<ChatClient, ApiError> {
        self.api_url.as_ref().map_or_else(
            || ChatClient::new(token),
            |api_url| {
                let resolver = HostResolver::with_overrides(api_url.clone(), api_url.clone());
                ChatClient::with_resolver(token, resolver)
            },
        )
    }

    /// Builds a [`PusherConfig`] with `ws_url_override` applied when configured.
    pub(crate) fn build_pusher_config(
        &self,
        subscriptions: Vec<WorkspaceSubscription>,
    ) -> PusherConfig {
        let mut config = PusherConfig::new(subscriptions);
        config.ws_url_override.clone_from(&self.ws_url);
        config
    }
}

fn validate_loopback_url(
    raw: &str,
    expected_scheme: &str,
    flag: &str,
    forbid_query_or_fragment: bool,
) -> Result<Url> {
    let url = Url::parse(raw).map_err(|err| {
        eyre!(t!(
            "error.invalid_endpoint_url",
            flag = flag,
            detail = err.to_string()
        ))
    })?;

    if url.scheme() != expected_scheme {
        bail!(t!(
            "error.invalid_endpoint_scheme",
            flag = flag,
            expected = expected_scheme
        ));
    }
    if !is_loopback_host(url.host().as_ref()) {
        bail!(t!("error.invalid_endpoint_host", flag = flag));
    }
    if !url.username().is_empty() || url.password().is_some() {
        bail!(t!("error.invalid_endpoint_credentials", flag = flag));
    }
    if forbid_query_or_fragment && (url.query().is_some() || url.fragment().is_some()) {
        bail!(t!("error.invalid_endpoint_query_fragment", flag = flag));
    }
    Ok(url)
}

const fn is_loopback_host(host: Option<&Host<&str>>) -> bool {
    match host {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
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
    use url::Url;
    use uuid::Uuid;

    use super::EndpointOverrides;

    #[test]
    fn accepts_valid_loopback_api_and_ws_urls() -> color_eyre::Result<()> {
        for api in [
            "http://127.0.0.1:8080",
            "http://localhost:8080",
            "http://[::1]:8080",
        ] {
            let overrides = EndpointOverrides::from_cli(Some(api), None)?;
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
            let overrides = EndpointOverrides::from_cli(None, Some(ws))?;
            assert!(overrides.is_overridden());
            assert!(!overrides.disables_realtime());
            assert_eq!(overrides.ws_url, Some(Url::parse(ws)?));
        }

        let both = EndpointOverrides::from_cli(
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
    fn endpoint_validation_errors_respect_active_french_locale() {
        let _guard = crate::i18n::TestLocaleGuard::set("fr");
        let err = EndpointOverrides::from_cli(Some("https://example.com"), None);
        let msg = match err {
            Err(report) => report.to_string(),
            Ok(_) => String::new(),
        };
        assert!(
            msg.contains("le schéma doit être http://"),
            "expected French error message, got: {msg}"
        );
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
            let res = EndpointOverrides::from_cli(Some(bad_api), None);
            assert!(res.is_err(), "expected --api-url '{bad_api}' to fail");
        }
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
            let res = EndpointOverrides::from_cli(None, Some(bad_ws));
            assert!(res.is_err(), "expected --ws-url '{bad_ws}' to fail");
        }
    }

    #[test]
    fn build_pusher_config_applies_ws_url_override() -> color_eyre::Result<()> {
        let sub = WorkspaceSubscription {
            subdomain: Subdomain::parse("acme")?,
            team_id: Uuid::nil(),
            team_user_id: Uuid::nil(),
            ik_user_id: 1,
        };
        let plain = EndpointOverrides::default().build_pusher_config(vec![sub.clone()]);
        assert!(plain.ws_url_override.is_none());

        let ws_raw = "ws://127.0.0.1:9090/app/kchat";
        let overrides = EndpointOverrides::from_cli(None, Some(ws_raw))?;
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

        let overrides = EndpointOverrides::from_cli(Some(&format!("http://{addr}")), None)?;
        let token = BearerToken::parse("demo_loopback_token")?;
        let client = overrides.build_chat_client(&token)?;
        let servers = client.list_servers().await?;
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].name.as_str(), "demo");
        assert!(server.join().is_ok());
        Ok(())
    }
}
