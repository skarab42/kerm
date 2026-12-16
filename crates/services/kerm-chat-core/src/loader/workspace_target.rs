//! Distinguishes startup preferences from a user-selected workspace switch.

use kerm_chat_api::{ApiError, Subdomain, models::server::Server};
use tracing::warn;

use super::{LoadError, LoadErrorReason, log_and_format_error, log_and_format_sign_in_error};

/// Distinguishes startup preference resolution from an explicit user workspace switch.
#[derive(Debug, Clone, Copy)]
pub enum WorkspaceTarget<'a> {
    /// Initial workspace selection honoring an optional saved preference.
    Preferred(Option<&'a str>),
    /// Explicit switch to a specific workspace subdomain.
    Switch(&'a Subdomain),
}

impl WorkspaceTarget<'_> {
    pub(super) fn select(self, servers: &[Server]) -> Result<usize, LoadError> {
        match self {
            Self::Preferred(preferred) => Ok(preferred
                .and_then(|name| {
                    servers
                        .iter()
                        .position(|server| server.name.as_str().eq_ignore_ascii_case(name))
                })
                .unwrap_or(0)),
            Self::Switch(target) => servers
                .iter()
                .position(|server| &server.name == target)
                .ok_or_else(|| {
                    LoadError::other(LoadErrorReason::WorkspaceNotFound(
                        target.as_str().to_owned(),
                    ))
                }),
        }
    }

    pub(super) fn format_error(self, stage: &'static str, error: &ApiError) -> LoadError {
        match (self, error) {
            (Self::Switch(target), ApiError::Unauthorized { .. } | ApiError::Forbidden { .. }) => {
                let status = if matches!(error, ApiError::Unauthorized { .. }) {
                    401_u16
                } else {
                    403_u16
                };
                warn!(stage, workspace = %target, status, "target workspace refused access");
                LoadError::other(LoadErrorReason::WorkspaceAccessDenied(
                    target.as_str().to_owned(),
                ))
            }
            (Self::Preferred(_), _) => log_and_format_sign_in_error(stage, error),
            (Self::Switch(target), _) => {
                let mut failure = log_and_format_error(stage, error);
                failure.reason = LoadErrorReason::WorkspaceLoadFailed {
                    name: target.as_str().to_owned(),
                    detail: Box::new(failure.reason),
                };
                failure
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::{ApiError, Subdomain, models::server::Server};
    use uuid::Uuid;

    use super::WorkspaceTarget;
    use crate::loader::{LoadError, LoadErrorKind, LoadErrorReason};

    fn sample_server(name: &str) -> Result<Server, ApiError> {
        Ok(Server {
            id: Uuid::nil(),
            name: Subdomain::parse(name)?,
            display_name: name.to_owned(),
            description: None,
            product_id: None,
            account_id: None,
            pack_name: None,
            user_id: None,
            role: None,
            status: None,
            badges: None,
            user: None,
            team_id: None,
        })
    }

    #[test]
    fn select_resolves_preferred_case_insensitively_and_falls_back() -> Result<(), ApiError> {
        let servers = [sample_server("alpha")?, sample_server("beta")?];

        assert_eq!(WorkspaceTarget::Preferred(None).select(&servers), Ok(0));
        assert_eq!(
            WorkspaceTarget::Preferred(Some("BETA")).select(&servers),
            Ok(1)
        );
        assert_eq!(
            WorkspaceTarget::Preferred(Some("unknown")).select(&servers),
            Ok(0)
        );
        Ok(())
    }

    #[test]
    fn select_switch_finds_exact_target_or_reports_not_found() -> Result<(), ApiError> {
        let servers = [sample_server("alpha")?, sample_server("beta")?];
        let beta = Subdomain::parse("beta")?;
        let missing = Subdomain::parse("gamma")?;

        assert_eq!(WorkspaceTarget::Switch(&beta).select(&servers), Ok(1));
        assert_eq!(
            WorkspaceTarget::Switch(&missing).select(&servers),
            Err(LoadError::other(LoadErrorReason::WorkspaceNotFound(
                "gamma".to_owned(),
            )))
        );
        Ok(())
    }

    #[test]
    fn format_error_switch_auth_failures_do_not_invalidate_session() -> Result<(), ApiError> {
        let beta = Subdomain::parse("beta")?;
        let unauth = ApiError::Unauthorized {
            code: Some("invalid_token".to_owned()),
            reason: None,
        };
        let forbidden = ApiError::Forbidden {
            code: None,
            reason: Some("denied".to_owned()),
        };

        for api_error in [&unauth, &forbidden] {
            let err = WorkspaceTarget::Switch(&beta).format_error("switch", api_error);
            assert_eq!(err.kind, LoadErrorKind::Other);
            assert!(!err.is_unauthorized());
            assert!(!err.is_auth_or_scope_failure());
            assert_eq!(
                err.reason,
                LoadErrorReason::WorkspaceAccessDenied("beta".to_owned())
            );
        }
        Ok(())
    }

    #[test]
    fn format_error_switch_other_errors_wrap_in_workspace_load_failed() -> Result<(), ApiError> {
        let beta = Subdomain::parse("beta")?;
        let rate_limited = ApiError::RateLimited {
            retry_after_secs: Some(3),
        };
        let err = WorkspaceTarget::Switch(&beta).format_error("switch", &rate_limited);

        assert_eq!(err.kind, LoadErrorKind::Other);
        assert_eq!(
            err.reason,
            LoadErrorReason::WorkspaceLoadFailed {
                name: "beta".to_owned(),
                detail: Box::new(LoadErrorReason::RateLimited),
            }
        );
        Ok(())
    }

    #[test]
    fn format_error_preferred_uses_sign_in_classification() {
        let forbidden = ApiError::Forbidden {
            code: None,
            reason: Some("missing scope".to_owned()),
        };
        assert_eq!(
            WorkspaceTarget::Preferred(None).format_error("bootstrap", &forbidden),
            LoadError::new(
                LoadErrorKind::Forbidden,
                LoadErrorReason::TokenMissingScope(Some("missing scope".to_owned())),
            )
        );

        let expired = ApiError::Unauthorized {
            code: Some("expired_token".to_owned()),
            reason: None,
        };
        assert_eq!(
            WorkspaceTarget::Preferred(Some("alpha")).format_error("bootstrap", &expired),
            LoadError::unauthorized(LoadErrorReason::TokenExpired(None))
        );
    }
}
