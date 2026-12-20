//! Slash command autocomplete and execution REST endpoints on [`ChatClient`].

use serde::Serialize;
use uuid::Uuid;

use super::ChatClient;
use crate::{
    ApiError, Subdomain,
    models::command::{CommandResponse, CommandSuggestion, ExecuteCommandRequest},
    validation::validate_non_empty,
};

#[derive(Serialize)]
struct ExecuteCommandPayload<'a> {
    channel_id: Uuid,
    team_id: Uuid,
    command: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    root_id: Option<Uuid>,
}

impl ChatClient {
    /// Lists server slash-command autocomplete suggestions for `user_input`
    /// (`GET /api/v4/teams/{team_id}/commands/autocomplete_suggestions`).
    ///
    /// Passes `team_id` in both the URL path and query string because live kChat returns
    /// HTTP `422` when the `team_id` query parameter is omitted.
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `user_input` is empty or whitespace-only, or
    /// [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn list_command_suggestions(
        &self,
        subdomain: &Subdomain,
        team_id: Uuid,
        channel_id: Uuid,
        user_input: &str,
    ) -> Result<Vec<CommandSuggestion>, ApiError> {
        validate_non_empty("user_input", user_input)?;
        let path = format!("/api/v4/teams/{team_id}/commands/autocomplete_suggestions");
        let mut url = self.resolver.workspace_url(subdomain, &path)?;
        url.query_pairs_mut()
            .append_pair("team_id", &team_id.to_string())
            .append_pair("channel_id", &channel_id.to_string())
            .append_pair("user_input", user_input);
        self.send_idempotent_json(self.http.get(url)).await
    }

    /// Executes a server slash command (`POST /api/v4/commands/execute`).
    ///
    /// # Errors
    ///
    /// Returns [`ApiError::InvalidInput`] if `request.command` is empty/whitespace-only or does
    /// not start with `'/'`, or [`ApiError`] on transport, HTTP status, or JSON decoding failure.
    pub async fn execute_command(
        &self,
        subdomain: &Subdomain,
        request: &ExecuteCommandRequest,
    ) -> Result<CommandResponse, ApiError> {
        let command = validate_non_empty("command", &request.command)?;
        if !command.starts_with('/') {
            return Err(ApiError::invalid_input("command", "must start with '/'"));
        }
        let payload = ExecuteCommandPayload {
            channel_id: request.channel_id,
            team_id: request.team_id,
            command,
            root_id: request.root_id,
        };
        self.post_json(subdomain, "/api/v4/commands/execute", &payload)
            .await
    }
}
