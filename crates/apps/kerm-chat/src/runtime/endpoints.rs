//! Localized CLI error mapping over [`kerm_chat_core::endpoints::EndpointOverrides`].

use color_eyre::{Result, eyre::eyre};
use kerm_chat_core::endpoints::EndpointOverrideError;
pub(crate) use kerm_chat_core::endpoints::EndpointOverrides;
use kerm_core::LoopbackUrlError;
use rust_i18n::t;

/// Parses and validates optional `--api-url` and `--ws-url` CLI/environment overrides, formatting
/// validation errors in the active UI locale.
///
/// # Errors
///
/// Returns a localized [`color_eyre::Report`] if either URL fails parsing or violates loopback
/// constraints.
pub(crate) fn parse_cli_endpoints(
    api_url: Option<&str>,
    ws_url: Option<&str>,
) -> Result<EndpointOverrides> {
    EndpointOverrides::parse(api_url, ws_url).map_err(|err| format_endpoint_error(&err))
}

fn format_endpoint_error(err: &EndpointOverrideError) -> color_eyre::Report {
    let flag = err.target.cli_flag();
    let expected = err.target.expected_scheme();
    match &err.source {
        LoopbackUrlError::InvalidUrl(detail) => {
            eyre!(t!(
                "error.invalid_endpoint_url",
                flag = flag,
                detail = detail.to_string()
            ))
        }
        LoopbackUrlError::InvalidScheme => {
            eyre!(t!(
                "error.invalid_endpoint_scheme",
                flag = flag,
                expected = expected
            ))
        }
        LoopbackUrlError::NonLoopbackHost => eyre!(t!("error.invalid_endpoint_host", flag = flag)),
        LoopbackUrlError::EmbeddedCredentials => {
            eyre!(t!("error.invalid_endpoint_credentials", flag = flag))
        }
        LoopbackUrlError::QueryOrFragmentNotAllowed => {
            eyre!(t!("error.invalid_endpoint_query_fragment", flag = flag))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_cli_endpoints;

    #[test]
    fn endpoint_validation_errors_respect_active_french_locale() {
        let _guard = crate::i18n::TestLocaleGuard::set("fr");
        let err = parse_cli_endpoints(Some("https://example.com"), None);
        let msg = match err {
            Err(report) => report.to_string(),
            Ok(_) => String::new(),
        };
        assert!(
            msg.contains("le schéma doit être http://"),
            "expected French error message, got: {msg}"
        );
    }
}
