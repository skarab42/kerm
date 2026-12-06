//! Two-tier host routing for Infomaniak kChat API requests.

use url::Url;

use crate::{ApiError, Subdomain};

/// Canonical Infomaniak kChat root host (used for workspace discovery).
pub const KCHAT_ROOT_ORIGIN: &str = "https://kchat.infomaniak.com";

/// Canonical Infomaniak kChat root domain suffix for workspace subdomains.
const KCHAT_DOMAIN_SUFFIX: &str = "kchat.infomaniak.com";

/// Resolves canonical root and workspace-scoped kChat URLs.
#[derive(Debug, Clone)]
pub struct HostResolver {
    root_origin: Url,
    workspace_override: Option<Url>,
}

impl HostResolver {
    /// Creates a resolver targeting production Infomaniak kChat hosts.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidUrl`] only if the built-in origin fails to parse.
    pub fn production() -> Result<Self, ApiError> {
        Ok(Self {
            root_origin: Url::parse(KCHAT_ROOT_ORIGIN)?,
            workspace_override: None,
        })
    }

    /// Creates a resolver pointing both root and workspace requests to custom base URLs
    /// (intended for deterministic local mock-server tests).
    #[must_use]
    pub const fn with_overrides(root_origin: Url, workspace_origin: Url) -> Self {
        Self {
            root_origin,
            workspace_override: Some(workspace_origin),
        }
    }

    /// Builds a URL against the root discovery host (`https://kchat.infomaniak.com`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `path` contains forbidden traversal or query syntax.
    pub fn root_url(&self, path: &str) -> Result<Url, ApiError> {
        validate_path(path)?;
        Ok(self.root_origin.join(path)?)
    }

    /// Builds a URL against a validated workspace subdomain
    /// (`https://<subdomain>.kchat.infomaniak.com`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `path` is malformed, or [`ApiError::InvalidUrl`]
    /// if URL construction fails.
    pub fn workspace_url(&self, subdomain: &Subdomain, path: &str) -> Result<Url, ApiError> {
        validate_path(path)?;

        if let Some(override_origin) = &self.workspace_override {
            return Ok(override_origin.join(path)?);
        }

        let expected_host = format!("{}.{KCHAT_DOMAIN_SUFFIX}", subdomain.as_str());
        let origin = Url::parse(&format!("https://{expected_host}"))?;
        if origin.host_str() != Some(expected_host.as_str()) {
            return Err(ApiError::invalid_input(
                "subdomain",
                "resolved hostname did not match validated subdomain",
            ));
        }

        Ok(origin.join(path)?)
    }
}

/// Rejects query/fragment delimiters, backslashes, double slashes, and path traversal segments.
fn validate_path(path: &str) -> Result<(), ApiError> {
    let invalid = !path.starts_with('/')
        || path.contains(['?', '#', '\\'])
        || path.contains("//")
        || path.bytes().any(|b| b.is_ascii_control())
        || path.split('/').any(|seg| seg == "." || seg == "..");

    if invalid {
        return Err(ApiError::invalid_input(
            "path",
            "must be a normalized absolute API path",
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::HostResolver;
    use crate::Subdomain;

    #[test]
    fn builds_production_root_and_workspace_urls() {
        let Ok(resolver) = HostResolver::production() else {
            return;
        };
        let Ok(sub) = Subdomain::parse("acme") else {
            return;
        };

        let root = resolver.root_url("/api/v4/users/me/servers");
        assert_eq!(
            root.ok().map(|u| u.to_string()),
            Some("https://kchat.infomaniak.com/api/v4/users/me/servers".to_owned())
        );

        let ws = resolver.workspace_url(&sub, "/api/v4/users/me");
        assert_eq!(
            ws.ok().map(|u| u.to_string()),
            Some("https://acme.kchat.infomaniak.com/api/v4/users/me".to_owned())
        );
    }

    #[test]
    fn rejects_traversal_and_malformed_paths() {
        let Ok(resolver) = HostResolver::production() else {
            return;
        };
        assert!(resolver.root_url("relative/path").is_err());
        assert!(resolver.root_url("/api/../secret").is_err());
        assert!(resolver.root_url("/api/v4/users?foo=1").is_err());
        assert!(resolver.root_url("/api//v4").is_err());
    }
}
