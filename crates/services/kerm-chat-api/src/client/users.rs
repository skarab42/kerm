//! Team user listing and search REST endpoints on [`ChatClient`].

use serde::Serialize;
use uuid::Uuid;

use super::ChatClient;
use crate::{ApiError, Subdomain, models::user::User};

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
}
