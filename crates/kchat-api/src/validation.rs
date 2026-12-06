//! Pre-transport input validation for kChat subdomains, UUIDs, and query bounds.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::ApiError;

/// Maximum length of a DNS label per RFC 1035.
const MAX_DNS_LABEL_LEN: usize = 63;

/// Maximum `per_page` value accepted by kChat list endpoints.
pub const MAX_PER_PAGE: u16 = 200;

/// Reserved prefixes that cannot be used as kChat workspace subdomains.
const RESERVED_SUBDOMAINS: [&str; 2] = ["api", "broadcasting"];

/// Validated Infomaniak kChat workspace DNS subdomain label.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Subdomain(String);

impl Subdomain {
    /// Validates and constructs a [`Subdomain`].
    ///
    /// Must match `^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$` and must not be reserved
    /// (`api`, `broadcasting`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if validation fails.
    pub fn parse(raw: &str) -> Result<Self, ApiError> {
        if !is_valid_dns_label(raw) {
            return Err(ApiError::invalid_input(
                "subdomain",
                "must be a lowercase RFC 1035 DNS label",
            ));
        }

        if RESERVED_SUBDOMAINS.contains(&raw) {
            return Err(ApiError::invalid_input(
                "subdomain",
                "uses a reserved Infomaniak prefix",
            ));
        }

        Ok(Self(raw.to_owned()))
    }

    /// Returns the validated subdomain label as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Subdomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Subdomain {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

/// Checks `^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$`.
fn is_valid_dns_label(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_DNS_LABEL_LEN {
        return false;
    }

    let is_alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let Some((&first, rest)) = bytes.split_first() else {
        return false;
    };
    let Some(&last) = bytes.last() else {
        return false;
    };

    is_alnum(first) && is_alnum(last) && rest.iter().all(|&b| is_alnum(b) || b == b'-')
}

/// Parses a 36-character hyphenated UUID parameter before transport.
///
/// # Errors
///
/// Returns [`ApiError::InvalidInput`] if `raw` is not a valid hyphenated UUID.
pub fn parse_uuid(field: &'static str, raw: &str) -> Result<Uuid, ApiError> {
    if raw.len() != 36 {
        return Err(ApiError::invalid_input(
            field,
            "expected a 36-character hyphenated UUID",
        ));
    }

    Uuid::parse_str(raw)
        .map_err(|_| ApiError::invalid_input(field, "expected a valid hyphenated UUID"))
}

/// Validates a `per_page` query parameter (`1..=200`).
///
/// # Errors
///
/// Returns [`ApiError::InvalidInput`] if `per_page` is `0` or greater than [`MAX_PER_PAGE`].
pub fn validate_per_page(per_page: u16) -> Result<u16, ApiError> {
    if (1..=MAX_PER_PAGE).contains(&per_page) {
        Ok(per_page)
    } else {
        Err(ApiError::invalid_input(
            "per_page",
            format!("must be between 1 and {MAX_PER_PAGE}"),
        ))
    }
}

/// Validates that a required string parameter is non-empty after trimming.
///
/// # Errors
///
/// Returns [`ApiError::InvalidInput`] if `value` is empty or whitespace-only.
pub fn validate_non_empty<'a>(field: &'static str, value: &'a str) -> Result<&'a str, ApiError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(ApiError::invalid_input(field, "must not be empty"));
    }
    Ok(trimmed)
}

#[cfg(test)]
mod tests {
    use super::{MAX_PER_PAGE, Subdomain, parse_uuid, validate_non_empty, validate_per_page};

    #[test]
    fn validates_subdomains() {
        assert!(Subdomain::parse("my-team-01").is_ok());
        assert!(Subdomain::parse("a").is_ok());
        assert!(Subdomain::parse("").is_err());
        assert!(Subdomain::parse("-bad").is_err());
        assert!(Subdomain::parse("bad-").is_err());
        assert!(Subdomain::parse("UpperCase").is_err());
        assert!(Subdomain::parse("a.b").is_err());
        assert!(Subdomain::parse("api").is_err());
        assert!(Subdomain::parse("broadcasting").is_err());
    }

    #[test]
    fn validates_hyphenated_uuids() {
        assert!(parse_uuid("team_id", "550e8400-e29b-41d4-a716-446655440000").is_ok());
        assert!(parse_uuid("team_id", "550e8400e29b41d4a716446655440000").is_err());
        assert!(parse_uuid("team_id", "not-a-uuid").is_err());
    }

    #[test]
    fn validates_per_page_and_non_empty() {
        assert_eq!(validate_per_page(1).ok(), Some(1));
        assert_eq!(validate_per_page(MAX_PER_PAGE).ok(), Some(MAX_PER_PAGE));
        assert!(validate_per_page(0).is_err());
        assert!(validate_per_page(MAX_PER_PAGE + 1).is_err());
        assert_eq!(validate_non_empty("message", " hi ").ok(), Some("hi"));
        assert!(validate_non_empty("message", "   ").is_err());
    }
}
