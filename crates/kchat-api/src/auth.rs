//! Bearer token validation and redaction for Infomaniak kChat API requests.

use std::fmt;

use reqwest::header::HeaderValue;

use crate::ApiError;

/// Validated Infomaniak API Bearer token.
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
    /// Returns [`ApiError::InvalidInput`] if the token is empty or contains invalid characters.
    pub fn parse(input: &str) -> Result<Self, ApiError> {
        if input.bytes().any(|b| matches!(b, b'\r' | b'\n' | b'\0')) {
            return Err(ApiError::invalid_input(
                "token",
                "must not contain CR, LF, or NUL bytes",
            ));
        }

        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(ApiError::invalid_input("token", "must not be empty"));
        }

        if !trimmed.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(ApiError::invalid_input(
                "token",
                "must contain only visible ASCII characters",
            ));
        }

        Ok(Self {
            raw: trimmed.to_owned(),
        })
    }

    /// Exposes the validated raw token string for secure persistence (e.g. `.env`).
    ///
    /// Callers must never log, print, or include this value in error messages.
    #[must_use]
    pub fn expose_secret(&self) -> &str {
        &self.raw
    }

    /// Formats the token as an HTTP `Authorization` header value (`Bearer <token>`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if the header value cannot be constructed.
    pub(crate) fn to_header_value(&self) -> Result<HeaderValue, ApiError> {
        let mut header = HeaderValue::from_str(&format!("Bearer {}", self.raw))
            .map_err(|_| ApiError::invalid_input("token", "invalid HTTP header value"))?;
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
    fn parses_trimmed_visible_ascii_token() {
        let token = BearerToken::parse("  ik_live_token_123  ");
        assert!(token.is_ok());
    }

    #[test]
    fn rejects_empty_or_control_char_tokens() {
        assert!(BearerToken::parse("").is_err());
        assert!(BearerToken::parse("   ").is_err());
        assert!(BearerToken::parse("abc\ndef").is_err());
        assert!(BearerToken::parse("abc\rdef").is_err());
        assert!(BearerToken::parse("abc\0def").is_err());
        assert!(BearerToken::parse("abc def").is_err());
    }

    #[test]
    fn debug_redacts_secret_value() -> Result<(), crate::ApiError> {
        let token = BearerToken::parse("super-secret-value")?;
        let rendered = format!("{token:?}");
        assert!(!rendered.contains("super-secret-value"));
        assert!(rendered.contains("REDACTED"));
        Ok(())
    }
}
