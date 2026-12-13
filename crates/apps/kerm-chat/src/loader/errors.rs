//! Typed loader failure classification and localized API error formatting.

use kerm_chat_api::ApiError;
use rust_i18n::t;
use tracing::error;

use crate::format::sanitize_terminal_text;

/// Classification of a loader failure for TEA runtime routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadErrorKind {
    /// Session credentials were rejected (`HTTP 401`).
    Unauthorized,
    /// Permission was refused for the requested resource or scope (`HTTP 403`).
    Forbidden,
    /// Any other transient, validation, network, or server error.
    Other,
}

/// Typed loader failure preserving auth vs permission vs transient classification for runtime routing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LoadError {
    pub(crate) kind: LoadErrorKind,
    pub(crate) message: String,
}

impl LoadError {
    pub(crate) const fn new(kind: LoadErrorKind, message: String) -> Self {
        Self { kind, message }
    }

    pub(crate) const fn unauthorized(message: String) -> Self {
        Self::new(LoadErrorKind::Unauthorized, message)
    }

    pub(crate) const fn other(message: String) -> Self {
        Self::new(LoadErrorKind::Other, message)
    }

    pub(crate) const fn from_api_error(error: &ApiError, message: String) -> Self {
        let kind = match error {
            ApiError::Unauthorized { .. } => LoadErrorKind::Unauthorized,
            ApiError::Forbidden { .. } => LoadErrorKind::Forbidden,
            _ => LoadErrorKind::Other,
        };
        Self::new(kind, message)
    }

    pub(crate) const fn is_unauthorized(&self) -> bool {
        matches!(self.kind, LoadErrorKind::Unauthorized)
    }

    pub(crate) const fn is_auth_or_scope_failure(&self) -> bool {
        self.is_unauthorized() || matches!(self.kind, LoadErrorKind::Forbidden)
    }
}

pub(super) fn log_and_format_error(stage: &'static str, error: &ApiError) -> LoadError {
    error!(stage, error = ?error, "kChat API request failed");
    LoadError::from_api_error(error, format_api_error(error))
}

/// Formats sign-in / account-bootstrap errors where HTTP 403 indicates missing `kchat` token scope.
pub(super) fn log_and_format_sign_in_error(stage: &'static str, error: &ApiError) -> LoadError {
    error!(stage, error = ?error, "kChat API request failed");
    let message = match error {
        ApiError::Forbidden { reason, .. } => format_with_reason(
            t!("error.token_missing_scope").into_owned(),
            reason.as_deref(),
        ),
        _ => format_api_error(error),
    };
    LoadError::from_api_error(error, message)
}

pub(crate) fn format_api_error(error: &ApiError) -> String {
    match error {
        ApiError::Unauthorized { code, reason } => {
            format_unauthorized_error(code.as_deref(), reason.as_deref())
        }
        ApiError::Forbidden { reason, .. } => {
            format_with_reason(t!("error.forbidden").into_owned(), reason.as_deref())
        }
        ApiError::RateLimited { .. } => t!("error.rate_limited").into_owned(),
        ApiError::Transport(_) => t!("error.network").into_owned(),
        ApiError::Decode(_) => t!("error.decode").into_owned(),
        _ => t!("error.unexpected").into_owned(),
    }
}

fn format_unauthorized_error(code: Option<&str>, reason: Option<&str>) -> String {
    let combined = format!(
        "{} {}",
        code.unwrap_or_default(),
        reason.unwrap_or_default()
    )
    .to_ascii_lowercase();

    let base = if combined.contains("expired") {
        t!("error.token_expired").into_owned()
    } else if combined.contains("scope") || combined.contains("permission") {
        t!("error.token_missing_scope").into_owned()
    } else {
        t!("error.token_invalid").into_owned()
    };

    format_with_reason(base, reason)
}

fn format_with_reason(base: String, reason: Option<&str>) -> String {
    match reason
        .map(sanitize_terminal_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        Some(detail) => format!("{base} ({detail})"),
        None => base,
    }
}
