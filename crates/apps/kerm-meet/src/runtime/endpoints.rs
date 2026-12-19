//! Loopback-only XMPP WebSocket endpoint override for offline demo and test runs.

use color_eyre::{Result, eyre::eyre};
use kerm_core::{LoopbackUrlError, parse_loopback_url};
use kerm_meet_rt::{DisplayName, MeetSessionConfig, RoomName};
use rust_i18n::t;
use url::Url;

const WS_FLAG: &str = "--ws-url";

/// Optional loopback-only XMPP WebSocket endpoint override.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct EndpointOverrides {
    /// Local `ws://` URL overriding the kMeet XMPP WebSocket endpoint.
    pub(crate) ws_url: Option<Url>,
}

impl EndpointOverrides {
    /// Parses and validates an optional `--ws-url` CLI/environment override.
    ///
    /// The URL is strictly restricted to `ws://` on loopback hosts (`localhost`, `127.0.0.1`,
    /// `[::1]`) without embedded credentials so local overrides never dial remote hosts.
    ///
    /// # Errors
    ///
    /// Returns a [`color_eyre::Report`] if the URL fails parsing or violates loopback rules.
    pub(crate) fn from_cli(ws_url: Option<&str>) -> Result<Self> {
        let ws_url = ws_url.map(validate_ws_url).transpose()?;
        Ok(Self { ws_url })
    }

    /// Returns `true` when `--ws-url` override is active.
    pub(crate) const fn is_overridden(&self) -> bool {
        self.ws_url.is_some()
    }

    /// Builds a [`MeetSessionConfig`] with `ws_base` overridden when configured.
    pub(crate) fn build_session_config(
        &self,
        room: RoomName,
        nick: DisplayName,
    ) -> MeetSessionConfig {
        let mut config = MeetSessionConfig::production(room, nick);
        if let Some(ws_url) = &self.ws_url {
            config.ws_base = ws_url.to_string();
        }
        config
    }
}

fn validate_ws_url(raw: &str) -> Result<Url> {
    parse_loopback_url(raw, "ws", false).map_err(|err| match err {
        LoopbackUrlError::InvalidUrl(detail) => eyre!(t!(
            "error.invalid_endpoint_url",
            flag = WS_FLAG,
            detail = detail.to_string()
        )),
        LoopbackUrlError::InvalidScheme => eyre!(t!(
            "error.invalid_endpoint_scheme",
            flag = WS_FLAG,
            expected = "ws"
        )),
        LoopbackUrlError::NonLoopbackHost => {
            eyre!(t!("error.invalid_endpoint_host", flag = WS_FLAG))
        }
        LoopbackUrlError::EmbeddedCredentials | LoopbackUrlError::QueryOrFragmentNotAllowed => {
            eyre!(t!("error.invalid_endpoint_credentials", flag = WS_FLAG))
        }
    })
}

#[cfg(test)]
mod tests {
    use kerm_meet_rt::{DisplayName, RoomName};
    use url::Url;

    use super::EndpointOverrides;

    #[test]
    fn accepts_valid_loopback_ws_urls() -> color_eyre::Result<()> {
        for raw in [
            "ws://127.0.0.1:8080/xmpp-websocket",
            "ws://localhost:8080",
            "ws://[::1]:8080",
        ] {
            let overrides = EndpointOverrides::from_cli(Some(raw))?;
            assert!(overrides.is_overridden());
            assert_eq!(overrides.ws_url, Some(Url::parse(raw)?));
        }

        let none = EndpointOverrides::default();
        assert!(!none.is_overridden());
        assert!(none.ws_url.is_none());
        Ok(())
    }

    #[test]
    fn rejects_invalid_or_non_loopback_ws_urls() {
        for bad_ws in [
            "wss://kmeet.infomaniak.com",
            "wss://127.0.0.1:8080/xmpp-websocket",
            "ws://192.168.1.5:8080",
            "http://127.0.0.1:8080",
            "ws://user:pass@127.0.0.1:8080",
            "not-a-url",
            "",
        ] {
            let res = EndpointOverrides::from_cli(Some(bad_ws));
            assert!(res.is_err(), "expected --ws-url '{bad_ws}' to fail");
        }
    }

    #[test]
    fn endpoint_validation_error_respects_french_locale() {
        let _guard = crate::i18n::TestLocaleGuard::set("fr");
        let err = EndpointOverrides::from_cli(Some("wss://kmeet.infomaniak.com"));
        let msg = match err {
            Err(report) => report.to_string(),
            Ok(_) => String::new(),
        };
        assert!(
            msg.contains("le schéma doit être ws://"),
            "expected French error message, got: {msg}"
        );
    }

    #[test]
    fn build_session_config_applies_ws_url_override() -> color_eyre::Result<()> {
        let room = RoomName::parse("standup-dev")?;
        let nick = DisplayName::parse("Alice")?;

        let plain = EndpointOverrides::default().build_session_config(room.clone(), nick.clone());
        assert!(plain.ws_base.starts_with("wss://"));

        let raw = "ws://127.0.0.1:8080/xmpp-websocket";
        let overridden = EndpointOverrides::from_cli(Some(raw))?.build_session_config(room, nick);
        assert_eq!(overridden.ws_base, raw);
        Ok(())
    }
}
