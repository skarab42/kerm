//! Typed, locale-agnostic loader failure classification for TEA runtime routing.

use kerm_app::sanitize_display_text;
use kerm_chat_api::ApiError;
use thiserror::Error;
use tracing::error;

/// Classification of a loader failure for TEA runtime routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadErrorKind {
    /// Session credentials were rejected (`HTTP 401`).
    Unauthorized,
    /// Permission was refused for the requested resource or scope (`HTTP 403`).
    Forbidden,
    /// Any other transient, validation, network, or server error.
    Other,
}

/// Locale-agnostic semantic reason for a loader or API failure.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LoadErrorReason {
    /// API token has expired (with optional sanitized server detail).
    #[error("{}", format_optional_detail("API token expired", .0.as_deref()))]
    TokenExpired(Option<String>),
    /// API token is missing required `kchat` scope/permissions (with optional sanitized detail).
    #[error(
        "{}",
        format_optional_detail("API token missing required kchat scope", .0.as_deref())
    )]
    TokenMissingScope(Option<String>),
    /// API token is invalid or rejected (with optional sanitized detail).
    #[error("{}", format_optional_detail("API token invalid", .0.as_deref()))]
    TokenInvalid(Option<String>),
    /// Resource access was forbidden (`HTTP 403`, with optional sanitized detail).
    #[error("{}", format_optional_detail("access forbidden", .0.as_deref()))]
    Forbidden(Option<String>),
    /// Request conflicted with server state or plan quota (`HTTP 409`, with optional sanitized detail).
    #[error("{}", format_optional_detail("request conflict", .0.as_deref()))]
    Conflict(Option<String>),
    /// Server rejected request payload or parameters (`HTTP 422`, with optional sanitized detail).
    #[error("{}", format_optional_detail("unprocessable request", .0.as_deref()))]
    Unprocessable(Option<String>),
    /// Endpoint or feature is not implemented or disabled on the server (`HTTP 501`, with optional sanitized detail).
    #[error(
        "{}",
        format_optional_detail("feature not implemented or disabled", .0.as_deref())
    )]
    NotImplemented(Option<String>),
    /// Rate limit exceeded (`HTTP 429`).
    #[error("rate limited by kChat API")]
    RateLimited,
    /// Network or transport failure.
    #[error("network or transport failure")]
    Network,
    /// Response JSON decoding failure.
    #[error("failed to decode API response")]
    Decode,
    /// Unexpected API or server failure.
    #[error("unexpected API failure")]
    Unexpected,
    /// Account has no accessible workspaces.
    #[error("no accessible workspaces")]
    NoWorkspace,
    /// Requested workspace switch target was not found.
    #[error("workspace '{0}' not found")]
    WorkspaceNotFound(String),
    /// Requested workspace switch target denied access (`401`/`403`).
    #[error("access denied for workspace '{0}'")]
    WorkspaceAccessDenied(String),
    /// Failed to load a switched workspace with an underlying failure reason.
    #[error("failed to load workspace '{name}': {detail}")]
    WorkspaceLoadFailed {
        /// Target workspace subdomain name.
        name: String,
        /// Underlying failure reason.
        detail: Box<Self>,
    },
    /// Attachment file is empty (0 bytes).
    #[error("attachment file is empty")]
    AttachmentEmpty,
    /// Attachment exceeds maximum upload size.
    #[error("attachment exceeds maximum upload size")]
    AttachmentTooLarge,
    /// Attachment stat, read, or upload failed for the named file.
    #[error("failed to upload attachment '{0}'")]
    AttachmentUploadFailed(String),
    /// Meet target user was not found.
    #[error("Meet user '{0}' not found")]
    MeetUserNotFound(String),
    /// Meet conference URL is invalid.
    #[error("invalid Meet conference URL")]
    MeetInvalidUrl,
}

fn format_optional_detail(prefix: &str, detail: Option<&str>) -> String {
    detail.map_or_else(|| prefix.to_owned(), |d| format!("{prefix}: {d}"))
}

/// Typed loader failure preserving auth vs permission vs transient classification for runtime routing.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{reason}")]
pub struct LoadError {
    /// High-level failure category (`Unauthorized`, `Forbidden`, or `Other`).
    pub kind: LoadErrorKind,
    /// Locale-agnostic semantic failure reason.
    #[source]
    pub reason: LoadErrorReason,
}

impl LoadError {
    /// Creates a [`LoadError`] with explicit `kind` and `reason`.
    #[must_use]
    pub const fn new(kind: LoadErrorKind, reason: LoadErrorReason) -> Self {
        Self { kind, reason }
    }

    /// Creates an unauthorized (`HTTP 401`) [`LoadError`].
    #[must_use]
    pub const fn unauthorized(reason: LoadErrorReason) -> Self {
        Self::new(LoadErrorKind::Unauthorized, reason)
    }

    /// Creates a non-auth [`LoadError`].
    #[must_use]
    pub const fn other(reason: LoadErrorReason) -> Self {
        Self::new(LoadErrorKind::Other, reason)
    }

    /// Derives [`LoadErrorKind`] from `error` and wraps `reason`.
    #[must_use]
    pub const fn from_api_error(error: &ApiError, reason: LoadErrorReason) -> Self {
        let kind = match error {
            ApiError::Unauthorized { .. } => LoadErrorKind::Unauthorized,
            ApiError::Forbidden { .. } => LoadErrorKind::Forbidden,
            _ => LoadErrorKind::Other,
        };
        Self::new(kind, reason)
    }

    /// Returns `true` when this error represents an `HTTP 401` authentication failure.
    #[must_use]
    pub const fn is_unauthorized(&self) -> bool {
        matches!(self.kind, LoadErrorKind::Unauthorized)
    }

    /// Returns `true` when this error represents an `HTTP 401` or `HTTP 403` failure.
    #[must_use]
    pub const fn is_auth_or_scope_failure(&self) -> bool {
        self.is_unauthorized() || matches!(self.kind, LoadErrorKind::Forbidden)
    }
}

/// Logs `error` under `stage` and converts it into a classified [`LoadError`].
#[must_use]
pub fn log_and_format_error(stage: &'static str, error: &ApiError) -> LoadError {
    error!(stage, error = ?error, "kChat API request failed");
    LoadError::from_api_error(error, classify_api_error(error))
}

/// Awaits a `kerm-chat-api` future and maps any [`ApiError`] into a logged [`LoadError`].
pub(super) async fn call_api<T>(
    stage: &'static str,
    fut: impl Future<Output = Result<T, ApiError>>,
) -> Result<T, LoadError> {
    fut.await.map_err(|err| log_and_format_error(stage, &err))
}

/// Classifies sign-in / account-bootstrap errors where HTTP 403 indicates missing `kchat` scope.
pub(super) fn log_and_format_sign_in_error(stage: &'static str, error: &ApiError) -> LoadError {
    error!(stage, error = ?error, "kChat API request failed");
    let reason = match error {
        ApiError::Forbidden { reason, .. } => {
            LoadErrorReason::TokenMissingScope(clean_detail(reason.as_deref()))
        }
        _ => classify_api_error(error),
    };
    LoadError::from_api_error(error, reason)
}

/// Maps an [`ApiError`] to a locale-agnostic [`LoadErrorReason`].
#[must_use]
pub fn classify_api_error(error: &ApiError) -> LoadErrorReason {
    match error {
        ApiError::Unauthorized { code, reason } => {
            classify_unauthorized_error(code.as_deref(), reason.as_deref())
        }
        ApiError::Forbidden { reason, .. } => {
            LoadErrorReason::Forbidden(clean_detail(reason.as_deref()))
        }
        ApiError::HttpStatus {
            status: 409,
            message,
        } => LoadErrorReason::Conflict(clean_detail(Some(message.as_str()))),
        ApiError::HttpStatus {
            status: 422,
            message,
        } => LoadErrorReason::Unprocessable(clean_detail(Some(message.as_str()))),
        ApiError::HttpStatus {
            status: 501,
            message,
        } => LoadErrorReason::NotImplemented(clean_detail(Some(message.as_str()))),
        ApiError::RateLimited { .. } => LoadErrorReason::RateLimited,
        ApiError::Transport(_) => LoadErrorReason::Network,
        ApiError::Decode(_) => LoadErrorReason::Decode,
        _ => LoadErrorReason::Unexpected,
    }
}

fn classify_unauthorized_error(code: Option<&str>, reason: Option<&str>) -> LoadErrorReason {
    let combined = format!(
        "{} {}",
        code.unwrap_or_default(),
        reason.unwrap_or_default()
    )
    .to_ascii_lowercase();
    let detail = clean_detail(reason);

    if combined.contains("expired") {
        LoadErrorReason::TokenExpired(detail)
    } else if combined.contains("scope") || combined.contains("permission") {
        LoadErrorReason::TokenMissingScope(detail)
    } else {
        LoadErrorReason::TokenInvalid(detail)
    }
}

fn clean_detail(reason: Option<&str>) -> Option<String> {
    reason
        .map(sanitize_display_text)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::ApiError;

    use super::{
        LoadError, LoadErrorKind, LoadErrorReason, classify_api_error, classify_unauthorized_error,
        clean_detail, log_and_format_error, log_and_format_sign_in_error,
    };

    #[test]
    fn classify_unauthorized_error_routes_expired_scope_and_invalid() {
        assert_eq!(
            classify_unauthorized_error(Some("expired_token"), Some("Token has expired")),
            LoadErrorReason::TokenExpired(Some("Token has expired".to_owned()))
        );
        assert_eq!(
            classify_unauthorized_error(Some("not_authorized"), Some("Missing kchat scope")),
            LoadErrorReason::TokenMissingScope(Some("Missing kchat scope".to_owned()))
        );
        assert_eq!(
            classify_unauthorized_error(Some("permission_denied"), None),
            LoadErrorReason::TokenMissingScope(None)
        );
        assert_eq!(
            classify_unauthorized_error(Some("invalid_token"), Some("Bad credentials")),
            LoadErrorReason::TokenInvalid(Some("Bad credentials".to_owned()))
        );
        assert_eq!(
            classify_unauthorized_error(None, None),
            LoadErrorReason::TokenInvalid(None)
        );
    }

    #[test]
    fn clean_detail_collapses_empty_and_sanitizes_ansi() {
        assert_eq!(clean_detail(None), None);
        assert_eq!(clean_detail(Some("   \t\n  ")), None);
        assert_eq!(clean_detail(Some("\x1b[31m\x1b[0m")), None);
        assert_eq!(
            clean_detail(Some("  \x1b[31mAccess denied\x1b[0m  ")),
            Some("Access denied".to_owned())
        );
    }

    #[test]
    fn log_and_format_sign_in_error_maps_forbidden_to_missing_scope() {
        let forbidden = ApiError::Forbidden {
            code: Some("not_authorized".to_owned()),
            reason: Some("  missing kchat scope  ".to_owned()),
        };
        assert_eq!(
            log_and_format_sign_in_error("bootstrap", &forbidden),
            LoadError::new(
                LoadErrorKind::Forbidden,
                LoadErrorReason::TokenMissingScope(Some("missing kchat scope".to_owned())),
            )
        );
        assert_eq!(
            log_and_format_error("channel", &forbidden),
            LoadError::new(
                LoadErrorKind::Forbidden,
                LoadErrorReason::Forbidden(Some("missing kchat scope".to_owned())),
            )
        );
    }

    #[test]
    fn log_and_format_sign_in_error_delegates_unauthorized_and_other_errors() {
        let expired = ApiError::Unauthorized {
            code: Some("expired_token".to_owned()),
            reason: Some("Session expired".to_owned()),
        };
        assert_eq!(
            log_and_format_sign_in_error("sign_in", &expired),
            LoadError::unauthorized(LoadErrorReason::TokenExpired(Some(
                "Session expired".to_owned(),
            )))
        );

        let invalid = ApiError::Unauthorized {
            code: Some("invalid_token".to_owned()),
            reason: None,
        };
        assert_eq!(
            log_and_format_sign_in_error("sign_in", &invalid),
            LoadError::unauthorized(LoadErrorReason::TokenInvalid(None))
        );

        let rate_limited = ApiError::RateLimited {
            retry_after_secs: Some(10),
        };
        assert_eq!(
            classify_api_error(&rate_limited),
            LoadErrorReason::RateLimited
        );
        let http_err = ApiError::HttpStatus {
            status: 500,
            message: "internal".to_owned(),
        };
        assert_eq!(classify_api_error(&http_err), LoadErrorReason::Unexpected);

        let unprocessable = ApiError::HttpStatus {
            status: 422,
            message: "  invalid target_time\x1b[31m  ".to_owned(),
        };
        assert_eq!(
            classify_api_error(&unprocessable),
            LoadErrorReason::Unprocessable(Some("invalid target_time".to_owned()))
        );

        let conflict = ApiError::HttpStatus {
            status: 409,
            message: "  category quota reached\x1b[31m  ".to_owned(),
        };
        assert_eq!(
            classify_api_error(&conflict),
            LoadErrorReason::Conflict(Some("category quota reached".to_owned()))
        );
    }

    #[test]
    fn classify_api_error_maps_http_501_to_not_implemented() {
        let not_implemented = ApiError::HttpStatus {
            status: 501,
            message: "  wrangler disabled\x1b[31m  ".to_owned(),
        };
        assert_eq!(
            classify_api_error(&not_implemented),
            LoadErrorReason::NotImplemented(Some("wrangler disabled".to_owned()))
        );
    }

    #[test]
    fn load_error_from_api_error_and_predicates() {
        let unauth = LoadError::from_api_error(
            &ApiError::Unauthorized {
                code: None,
                reason: None,
            },
            LoadErrorReason::TokenInvalid(None),
        );
        assert_eq!(unauth.kind, LoadErrorKind::Unauthorized);
        assert!(unauth.is_unauthorized());
        assert!(unauth.is_auth_or_scope_failure());

        let forbidden = LoadError::from_api_error(
            &ApiError::Forbidden {
                code: None,
                reason: None,
            },
            LoadErrorReason::Forbidden(None),
        );
        assert_eq!(forbidden.kind, LoadErrorKind::Forbidden);
        assert!(!forbidden.is_unauthorized());
        assert!(forbidden.is_auth_or_scope_failure());

        let other = LoadError::from_api_error(
            &ApiError::RateLimited {
                retry_after_secs: None,
            },
            LoadErrorReason::RateLimited,
        );
        assert_eq!(other.kind, LoadErrorKind::Other);
        assert!(!other.is_unauthorized());
        assert!(!other.is_auth_or_scope_failure());
    }

    #[test]
    fn public_errors_implement_std_error_and_display() {
        use std::{error::Error, path::PathBuf};

        use crate::attachments::{
            AttachmentError, AttachmentSizeError, ClipboardImageError, FileSaveError,
            ImageDecodeError,
        };

        fn assert_error<E: Error>(err: &E) {
            assert_ne!(err.to_string().trim(), "");
        }

        let load_err = LoadError::unauthorized(LoadErrorReason::TokenExpired(Some(
            "session expired".to_owned(),
        )));
        assert_error(&load_err);
        assert!(load_err.source().is_some());
        assert!(load_err.to_string().contains("session expired"));
        assert_error(&LoadError::other(LoadErrorReason::Network));

        assert_error(&AttachmentSizeError::Empty);
        assert_error(&AttachmentSizeError::TooLarge);
        assert_error(&AttachmentError::NotFound(PathBuf::from("missing.png")));
        assert_error(&AttachmentError::NotAFile(PathBuf::from("dir")));
        assert_error(&AttachmentError::Empty);
        assert_error(&AttachmentError::TooLarge);
        assert_error(&ClipboardImageError::Unavailable);
        let clip_size = ClipboardImageError::from(AttachmentSizeError::TooLarge);
        assert_error(&clip_size);
        assert!(clip_size.source().is_some());
        assert_error(&FileSaveError::SaveFailed("report.pdf".to_owned()));
        assert_error(&FileSaveError::OpenBlocked("run.sh".to_owned()));
        assert_error(&FileSaveError::OpenFailed(
            "https://example.test".to_owned(),
        ));
        assert_error(&ImageDecodeError::Unsupported);
        assert_error(&ImageDecodeError::Failed);
    }
}
