//! Bearer token validation and redaction shared across all `kerm` service clients.

use std::fmt;

use reqwest::header::HeaderValue;

use crate::CoreError;

/// Validated API Bearer token.
///
/// Never exposes the underlying secret in [`fmt::Debug`].
#[derive(Clone, PartialEq, Eq)]
pub struct BearerToken {
    raw: String,
}

impl BearerToken {
    /// Validates and constructs a [`BearerToken`].
    ///
    /// Rejects CR (`\r`), LF (`\n`), and NUL (`\0`) bytes before trimming outer whitespace,
    /// then requires non-empty visible ASCII characters (`0x21..=0x7E`).
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::InvalidInput`] if the token is empty or contains invalid characters.
    pub fn parse(input: &str) -> Result<Self, CoreError> {
        if input.bytes().any(|b| matches!(b, b'\r' | b'\n' | b'\0')) {
            return Err(CoreError::invalid_input(
                "token",
                "must not contain CR, LF, or NUL bytes",
            ));
        }

        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(CoreError::invalid_input("token", "must not be empty"));
        }

        if !trimmed.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(CoreError::invalid_input(
                "token",
                "must contain only visible ASCII characters",
            ));
        }

        Ok(Self {
            raw: trimmed.to_owned(),
        })
    }

    /// Exposes the validated raw token string for secure persistence (e.g. `.env` or keyring).
    ///
    /// Callers must never log, print, or include this value in error messages.
    #[must_use]
    pub fn expose_secret(&self) -> &str {
        &self.raw
    }

    /// Formats the token as a sensitive HTTP `Authorization` header value (`Bearer <token>`).
    ///
    /// # Errors
    ///
    /// Returns [`CoreError::InvalidInput`] if the header value cannot be constructed.
    pub fn to_header_value(&self) -> Result<HeaderValue, CoreError> {
        let mut header = HeaderValue::from_str(&format!("Bearer {}", self.raw))
            .map_err(|_| CoreError::invalid_input("token", "invalid HTTP header value"))?;
        header.set_sensitive(true);
        Ok(header)
    }
}

impl fmt::Debug for BearerToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BearerToken([REDACTED])")
    }
}

#[cfg(test)]
mod tests {
    use super::BearerToken;

    #[test]
    fn accepts_valid_token_and_redacts_debug() {
        let token = BearerToken::parse("  secret_token-123.ABC  ");
        assert!(token.is_ok());

        if let Ok(token) = token {
            assert_eq!(format!("{token:?}"), "BearerToken([REDACTED])");
            let header = token.to_header_value();
            assert!(header.is_ok());
            if let Ok(header) = header {
                assert!(header.is_sensitive());
                assert_eq!(header.to_str().ok(), Some("Bearer secret_token-123.ABC"));
            }
        }
    }

    #[test]
    fn rejects_empty_whitespace_and_control_characters() {
        assert!(BearerToken::parse("").is_err());
        assert!(BearerToken::parse("   \t  ").is_err());
        assert!(BearerToken::parse("abc\ndef").is_err());
        assert!(BearerToken::parse("abc\rdef").is_err());
        assert!(BearerToken::parse("abc\0def").is_err());
        assert!(BearerToken::parse("abc def").is_err());
    }
}
