//! Team user listing, search, and preference REST endpoints on [`ChatClient`].

use serde::Serialize;
use uuid::Uuid;

use super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::user::{User, UserPreference},
};

#[derive(Serialize)]
struct SearchUsersBody<'a> {
    term: &'a str,
    team_id: Uuid,
    allow_inactive: bool,
}

impl ChatClient {
    /// Lists users in `team_id` (`GET /api/v4/users?in_team={team_id}&page={page}&per_page={per_page}`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_team_users(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        page: u32,
        per_page: u32,
    ) -> Result<Vec<User>, ApiError> {
        let mut url = self.resolver.workspace_url(subdomain, "/api/v4/users")?;
        url.query_pairs_mut().extend_pairs([
            ("in_team", team_id.to_string()),
            ("page", page.to_string()),
            ("per_page", per_page.to_string()),
        ]);
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Searches active users in `team_id` matching `term` (`POST /api/v4/users/search`).
    ///
    /// Short-circuits with an empty vector without hitting the network when `term` is blank
    /// (live kChat returns HTTP 422 on an empty `term`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn search_users(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        term: &str,
    ) -> Result<Vec<User>, ApiError> {
        let trimmed = term.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let body = SearchUsersBody {
            term: trimmed,
            team_id,
            allow_inactive: false,
        };
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/search")?;
        self.send_idempotent_json(self.http.post(url).json(&body))
            .await
    }

    /// Lists all user preferences for the authenticated user (`GET /api/v4/users/me/preferences`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_my_preferences(
        &self,
        subdomain: &Subdomain,
    ) -> Result<Vec<UserPreference>, ApiError> {
        let prefs: Vec<UserPreference> = self
            .get_json(subdomain, "/api/v4/users/me/preferences")
            .await?;
        tracing::debug!(subdomain = %subdomain, count = prefs.len(), "loaded user preferences");
        Ok(prefs)
    }

    /// Saves one or more user preferences (`PUT /api/v4/users/me/preferences`).
    ///
    /// Short-circuits without hitting the network when `prefs` is empty, and discards the
    /// response body on any HTTP 2xx status.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport or HTTP status failure.
    pub async fn save_my_preferences(
        &self,
        subdomain: &Subdomain,
        prefs: &[UserPreference],
    ) -> Result<(), ApiError> {
        if prefs.is_empty() {
            return Ok(());
        }
        let url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/me/preferences")?;
        self.send_bytes(self.http.put(url).json(prefs)).await?;
        Ok(())
    }
}
