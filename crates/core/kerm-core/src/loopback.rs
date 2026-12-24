//! Strict loopback URL parsing shared by offline demo/test endpoint overrides.

use thiserror::Error;
use url::{Host, Url};

/// Failure reasons returned by [`parse_loopback_url`].
#[derive(Debug, Error)]
pub enum LoopbackUrlError {
    /// Raw string is not a syntactically valid URL.
    #[error("{0}")]
    InvalidUrl(#[from] url::ParseError),
    /// URL scheme did not match the required scheme (e.g. `http` or `ws`).
    #[error("unexpected URL scheme")]
    InvalidScheme,
    /// Host is not a loopback address (`localhost`, `127.0.0.1`, or `[::1]`).
    #[error("host must be a loopback address")]
    NonLoopbackHost,
    /// URL contained an embedded username or password.
    #[error("embedded credentials are not allowed")]
    EmbeddedCredentials,
    /// URL contained a query string or fragment when forbidden.
    #[error("query string and fragment are not allowed")]
    QueryOrFragmentNotAllowed,
}

/// Parses `raw` and enforces that it uses `expected_scheme`, targets a loopback host
/// (`localhost`, `127.0.0.1`, or `[::1]`), and carries no embedded credentials.
///
/// # Errors
///
/// Returns [`LoopbackUrlError`] when `raw` fails parsing or violates any loopback constraint.
pub fn parse_loopback_url(
    raw: &str,
    expected_scheme: &str,
    forbid_query_or_fragment: bool,
) -> Result<Url, LoopbackUrlError> {
    let url = Url::parse(raw)?;
    if url.scheme() != expected_scheme {
        return Err(LoopbackUrlError::InvalidScheme);
    }
    if !is_loopback_host(url.host().as_ref()) {
        return Err(LoopbackUrlError::NonLoopbackHost);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(LoopbackUrlError::EmbeddedCredentials);
    }
    if forbid_query_or_fragment && (url.query().is_some() || url.fragment().is_some()) {
        return Err(LoopbackUrlError::QueryOrFragmentNotAllowed);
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
