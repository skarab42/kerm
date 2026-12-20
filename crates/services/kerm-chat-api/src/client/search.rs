//! Global post search and flagged/saved-post REST methods on [`ChatClient`].

use serde::Serialize;
use uuid::Uuid;

use super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::post::PostList,
    validation::{validate_non_empty, validate_per_page},
};

/// Pagination options for [`ChatClient::search_posts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchPostsPage {
    /// Zero-based page index.
    pub page: u32,
    /// Maximum number of posts to return (`1..=200`).
    pub per_page: u16,
}

#[derive(Serialize)]
struct SearchPostsBody<'a> {
    terms: &'a str,
    is_or_search: bool,
    page: u32,
    per_page: u16,
}

#[derive(Serialize)]
struct FlaggedPostPreference {
    user_id: Uuid,
    category: &'static str,
    name: String,
    value: &'static str,
}

fn flagged_preference_payload(user_id: Uuid, post_id: Uuid) -> [FlaggedPostPreference; 1] {
    [FlaggedPostPreference {
        user_id,
        category: "flagged_post",
        name: post_id.to_string(),
        value: "true",
    }]
}

impl ChatClient {
    /// Searches posts across `team_id` (`POST /api/v4/teams/{team_id}/posts/search`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `terms` is blank or `paging.per_page` is outside
    /// `1..=200`, or [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn search_posts(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        terms: &str,
        paging: SearchPostsPage,
    ) -> Result<PostList, ApiError> {
        let terms = validate_non_empty("terms", terms)?;
        validate_per_page(paging.per_page)?;
        let path = format!("/api/v4/teams/{team_id}/posts/search");
        let url = self.resolver.workspace_url(subdomain, &path)?;
        let body = SearchPostsBody {
            terms,
            is_or_search: false,
            page: paging.page,
            per_page: paging.per_page,
        };
        self.send_idempotent_json(self.http.post(url).json(&body))
            .await
    }

    /// Lists the authenticated user's flagged/saved posts in `team_id`
    /// (`GET /api/v4/users/me/posts/flagged?team_id={team_id}&page={page}&per_page={per_page}`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `per_page` is outside `1..=200`, or [`ApiError`]
    /// on transport, HTTP status, or JSON decoding failure.
    pub async fn list_flagged_posts(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        page: u32,
        per_page: u16,
    ) -> Result<PostList, ApiError> {
        validate_per_page(per_page)?;
        let mut url = self
            .resolver
            .workspace_url(subdomain, "/api/v4/users/me/posts/flagged")?;
        url.query_pairs_mut()
            .append_pair("team_id", &team_id.to_string())
            .append_pair("page", &page.to_string())
            .append_pair("per_page", &per_page.to_string());
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Saves/flags `post` for `user` (`PUT /api/v4/users/me/preferences`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn flag_post(&self, sub: &Subdomain, user: Uuid, post: Uuid) -> Result<(), ApiError> {
        self.send_flagged_preference(sub, user, post, true).await
    }

    /// Removes the saved/flagged marker on `post` for `user`
    /// (`POST /api/v4/users/me/preferences/delete`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn unflag_post(
        &self,
        sub: &Subdomain,
        user: Uuid,
        post: Uuid,
    ) -> Result<(), ApiError> {
        self.send_flagged_preference(sub, user, post, false).await
    }

    async fn send_flagged_preference(
        &self,
        subdomain: &Subdomain,
        user_id: Uuid,
        post_id: Uuid,
        flagged: bool,
    ) -> Result<(), ApiError> {
        let path = if flagged {
            "/api/v4/users/me/preferences"
        } else {
            "/api/v4/users/me/preferences/delete"
        };
        let url = self.resolver.workspace_url(subdomain, path)?;
        let req = if flagged {
            self.http.put(url)
        } else {
            self.http.post(url)
        };
        let payload = flagged_preference_payload(user_id, post_id);
        let _ignored: serde_json::Value = self.send_json(req.json(&payload)).await?;
        Ok(())
    }
}
