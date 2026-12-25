//! Global post/file search and flagged/saved-post REST methods on [`ChatClient`].

use serde::{Serialize, de::DeserializeOwned};
use uuid::Uuid;

use super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::{
        post::PostList,
        search::{FileSearchResults, PostSearchResults},
        user::UserPreference,
    },
    validation::{validate_non_empty, validate_per_page},
};

/// Request options for [`ChatClient::search_posts`] and [`ChatClient::search_files`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SearchOptions {
    /// Zero-based page index.
    pub page: u32,
    /// Maximum number of items to return (`1..=200`).
    pub per_page: u16,
    /// Whether to combine terms with OR instead of AND.
    pub is_or_search: bool,
    /// Optional client timezone offset in seconds from UTC (used for date filters in post and file search).
    pub time_zone_offset: Option<i32>,
}

impl SearchOptions {
    /// Creates standard AND search options for `(page, per_page)` without a timezone offset.
    #[must_use]
    pub fn new(page: u32, per_page: u16) -> Self {
        Self {
            page,
            per_page,
            ..Self::default()
        }
    }
}

#[derive(Serialize)]
struct SearchBody<'a> {
    terms: &'a str,
    is_or_search: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    time_zone_offset: Option<i32>,
    page: u32,
    per_page: u16,
}

fn flagged_preference_payload(user_id: Uuid, post_id: Uuid) -> [UserPreference; 1] {
    [UserPreference {
        user_id,
        category: "flagged_post".to_owned(),
        name: post_id.to_string(),
        value: "true".to_owned(),
    }]
}

macro_rules! define_team_search {
    (
        $(#[$meta:meta])*
        $fn_name:ident, $resource:literal -> $response:ty
    ) => {
        $(#[$meta])*
        pub async fn $fn_name(
            &self,
            subdomain: &Subdomain,
            team_id: Uuid,
            terms: &str,
            options: SearchOptions,
        ) -> Result<$response, ApiError> {
            let path = format!("/api/v4/teams/{team_id}/{}/search", $resource);
            self.post_team_search(subdomain, &path, terms, options)
                .await
        }
    };
}

impl ChatClient {
    async fn post_team_search<T: DeserializeOwned>(
        &self,
        subdomain: &Subdomain,
        path: &str,
        terms: &str,
        options: SearchOptions,
    ) -> Result<T, ApiError> {
        let terms = validate_non_empty("terms", terms)?;
        validate_per_page(options.per_page)?;
        let url = self.resolver.workspace_url(subdomain, path)?;
        let body = SearchBody {
            terms,
            is_or_search: options.is_or_search,
            time_zone_offset: options.time_zone_offset,
            page: options.page,
            per_page: options.per_page,
        };
        self.send_idempotent_json(self.http.post(url).json(&body))
            .await
    }

    define_team_search!(
        /// Searches posts across `team_id` (`POST /api/v4/teams/{team_id}/posts/search`).
        ///
        /// # Errors
        ///
        /// Returns [`ApiError::InvalidInput`] if `terms` is blank or `options.per_page` is
        /// outside `1..=200`, or [`ApiError`] on transport, HTTP status, or JSON decoding failure.
        search_posts, "posts" -> PostSearchResults
    );

    define_team_search!(
        /// Searches files across `team_id` (`POST /api/v4/teams/{team_id}/files/search`).
        ///
        /// # Errors
        ///
        /// Returns [`ApiError::InvalidInput`] if `terms` is blank or `options.per_page` is
        /// outside `1..=200`, or [`ApiError`] on transport, HTTP status, or JSON decoding failure.
        search_files, "files" -> FileSearchResults
    );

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
        let payload = flagged_preference_payload(user, post);
        self.save_my_preferences(sub, &payload).await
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
        let payload = flagged_preference_payload(user, post);
        self.post_json_discard(sub, "/api/v4/users/me/preferences/delete", &payload)
            .await
    }
}
