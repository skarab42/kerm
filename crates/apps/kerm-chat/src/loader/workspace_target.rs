//! Distinguishes startup preferences from a user-selected workspace switch.

use kerm_chat_api::{ApiError, Subdomain, models::server::Server};
use rust_i18n::t;
use tracing::warn;

use super::{LoadError, log_and_format_error};

#[derive(Debug, Clone, Copy)]
pub(crate) enum WorkspaceTarget<'a> {
    Preferred(Option<&'a str>),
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
                .ok_or_else(|| LoadError {
                    is_unauthorized: false,
                    message: t!("cmd.ws_not_found", query = target.as_str()).into_owned(),
                }),
        }
    }

    pub(super) fn format_error(self, stage: &'static str, error: &ApiError) -> LoadError {
        if let (
            Self::Switch(target),
            ApiError::Unauthorized {
                status: status @ (401 | 403),
                ..
            },
        ) = (self, error)
        {
            warn!(stage, workspace = %target, status = *status, "target workspace refused access");
            return LoadError {
                is_unauthorized: false,
                message: t!("cmd.ws_access_denied", name = target.as_str()).into_owned(),
            };
        }
        let mut failure = log_and_format_error(stage, error);
        if !failure.is_unauthorized
            && let Self::Switch(target) = self
        {
            failure.message = t!(
                "cmd.ws_load_failed",
                name = target.as_str(),
                detail = failure.message.as_str()
            )
            .into_owned();
        }
        failure
    }
}
