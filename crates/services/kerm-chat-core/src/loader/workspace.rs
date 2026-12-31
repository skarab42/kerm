//! Workspace discovery and initial bootstrap data loaders.

mod extras;

use kerm_chat_api::{
    BearerToken, ChatClient, Subdomain,
    models::{channel::Channel, conference::Conference, server::Server},
};
use tracing::{error, info};
use uuid::Uuid;

use self::extras::{WorkspaceExtrasContext, load_workspace_extras};
use super::{
    LoadError, LoadErrorReason, WorkspaceTarget, collect_dm_peer_ids,
    errors::{call_api, log_and_format_sign_in_error},
};
use crate::model::WorkspaceSnapshot;

/// Verifies credentials by discovering accessible kChat workspaces
/// (`GET /api/v4/users/me/servers`), rejecting accounts with zero workspaces.
///
/// # Errors
///
/// Returns [`LoadError`] with sign-in classification (`TokenExpired`, `TokenMissingScope`,
/// `TokenInvalid`, `RateLimited`, `Network`, `Decode`, `Unexpected`, or `NoWorkspace`).
pub async fn verify_token_servers(api: &ChatClient) -> Result<Vec<Server>, LoadError> {
    let servers = api
        .list_servers()
        .await
        .map_err(|err| log_and_format_sign_in_error("list_servers", &err))?;
    if servers.is_empty() {
        error!("kChat list_servers returned 0 workspaces");
        return Err(LoadError::other(LoadErrorReason::NoWorkspace));
    }
    Ok(servers)
}

/// Builds a [`ChatClient`] from `token` and verifies it via [`verify_token_servers`].
///
/// # Errors
///
/// Returns [`LoadError`] if client construction or workspace discovery fails.
pub async fn verify_token(token: &BearerToken) -> Result<Vec<Server>, LoadError> {
    let api = ChatClient::new(token)
        .map_err(|err| log_and_format_sign_in_error("verify_token_client", &err))?;
    verify_token_servers(&api).await
}

/// Loads the accessible workspaces and initial metadata for the selected workspace.
///
/// # Errors
///
/// Returns [`LoadError`] if workspace discovery, selection, or initial bootstrap fails.
pub async fn load_workspace(
    api: &ChatClient,
    target: WorkspaceTarget<'_>,
    before_drafts: impl AsyncFnOnce(&Subdomain, Uuid),
) -> Result<WorkspaceSnapshot, LoadError> {
    info!(?target, "discovering kChat workspaces");
    let servers = verify_token_servers(api).await?;

    let active_server_idx = target.select(&servers)?;
    load_workspace_details(api, servers, active_server_idx, target, before_drafts).await
}

async fn load_workspace_details(
    api: &ChatClient,
    servers: Vec<Server>,
    active_server_idx: usize,
    target: WorkspaceTarget<'_>,
    before_drafts: impl AsyncFnOnce(&Subdomain, Uuid),
) -> Result<WorkspaceSnapshot, LoadError> {
    let subdomain = &servers[active_server_idx].name;
    let team_id = servers[active_server_idx].effective_team_id();
    info!(subdomain = %subdomain, %team_id, total_servers = servers.len(), "loading workspace data");

    let (me, channels, members, categories) = tokio::try_join!(
        api.get_me(subdomain),
        api.list_team_channels(subdomain, team_id),
        api.list_channel_members(subdomain, team_id),
        api.list_channel_categories(subdomain, team_id),
    )
    .map_err(|err| target.format_error("workspace_bootstrap", &err))?;

    let (dm_peers, status_ids) = initial_peer_and_status_ids(&channels, me.id);
    let (users, status_list) = tokio::try_join!(
        api.get_users_by_ids(subdomain, &dm_peers),
        api.get_user_statuses_by_ids(subdomain, &status_ids),
    )
    .map_err(|err| target.format_error("dm_peers_lookup", &err))?;
    let extras_ctx = WorkspaceExtrasContext {
        subdomain,
        team_id,
        me_id: me.id,
        first_channel_id: channels.first().map(|c| c.id),
    };
    let extras = Box::pin(load_workspace_extras(api, extras_ctx, before_drafts)).await;
    info!(subdomain = %subdomain, channels = channels.len(), users = users.len(), "workspace loaded");
    Ok(extras.into_snapshot(
        servers,
        active_server_idx,
        me,
        channels,
        members,
        categories,
        users,
        status_list,
    ))
}

fn initial_peer_and_status_ids(channels: &[Channel], me_id: Uuid) -> (Vec<Uuid>, Vec<Uuid>) {
    let dm_peers = collect_dm_peer_ids(channels, me_id);
    let mut status_ids = dm_peers.clone();
    if !status_ids.contains(&me_id) {
        status_ids.push(me_id);
    }
    (dm_peers, status_ids)
}

/// Lists accessible workspaces (`GET /api/v4/users/me/servers`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn load_servers(api: &ChatClient) -> Result<Vec<Server>, LoadError> {
    call_api("load_servers", api.list_servers()).await
}

/// Lists active kMeet conferences in the workspace (`GET /api/v4/conferences`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn load_conferences(
    api: &ChatClient,
    subdomain: &Subdomain,
) -> Result<Vec<Conference>, LoadError> {
    let conferences = call_api("load_conferences", api.list_conferences(subdomain)).await?;
    tracing::debug!(subdomain = %subdomain, count = conferences.len(), "loaded active conferences");
    Ok(conferences)
}

/// Refreshes workspace custom emojis (`GET /api/v4/emoji`).
///
/// # Errors
///
/// Returns [`LoadError`] if the kChat API request fails.
pub async fn refresh_custom_emojis(
    api: &ChatClient,
    subdomain: &Subdomain,
) -> Result<Vec<kerm_chat_api::models::emoji::CustomEmoji>, LoadError> {
    let res = api.list_custom_emojis(subdomain, 0, 200).await;
    res.map_err(|err| super::log_and_format_error("refresh_custom_emojis", &err))
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
    };

    use kerm_chat_api::{BearerToken, ChatClient, HostResolver, Subdomain, Url};
    use uuid::Uuid;

    use super::{
        WorkspaceTarget,
        extras::{
            load_client_config, load_cloud_limits_extras, load_server_commands,
            load_sidebar_preferences_best_effort,
        },
        load_workspace, verify_token_servers,
    };
    use crate::{
        command::ServerCommand,
        loader::{LoadErrorKind, LoadErrorReason, tests::read_http_request},
        sidebar::HiddenConversations,
        validation::DEFAULT_MAX_POST_SIZE,
    };

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    fn spawn_single_http_reply(
        status: &str,
        body: &str,
    ) -> TestResult<(ChatClient, Arc<AtomicUsize>)> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let requests = Arc::new(AtomicUsize::new(0));
        let reqs_bg = Arc::clone(&requests);
        let resp = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 2048];
                if stream.read(&mut buf).is_ok() {
                    reqs_bg.fetch_add(1, Ordering::SeqCst);
                    if stream.write_all(resp.as_bytes()).is_ok() {
                        drop(stream.flush());
                    }
                }
            }
        });
        let url = Url::parse(&format!("http://{addr}"))?;
        let token = BearerToken::parse("ik_workspace_test_token")?;
        let api =
            ChatClient::with_resolver(&token, HostResolver::with_overrides(url.clone(), url))?
                .with_retry_policy(kerm_chat_api::RetryPolicy::disabled());
        Ok((api, requests))
    }

    #[tokio::test]
    async fn load_server_commands_normalizes_and_filters_suggestions() -> TestResult {
        let body = r#"[
            {"Complete": "/Giphy", "Suggestion": "/giphy", "Hint": " [query] ", "Description": " Send a GIF "},
            {"Complete": "/Header", "Suggestion": "/header", "Hint": "[text]", "Description": "Local collision"},
            {"Complete": "settings", "Suggestion": "/settings", "Hint": "", "Description": "Web only"},
            {"Complete": "mute", "Suggestion": "/mute", "Hint": "", "Description": "Local collision"},
            {"Complete": "leave", "Suggestion": "/leave", "Hint": "", "Description": "Leave channel"}
        ]"#;
        let (api, requests) = spawn_single_http_reply("200 OK", body)?;
        let sub = Subdomain::parse("acme")?;

        let commands =
            load_server_commands(&api, &sub, Uuid::from_u128(1), Some(Uuid::from_u128(2))).await;
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert_eq!(
            commands,
            vec![
                ServerCommand {
                    name: "giphy".to_owned(),
                    hint: "[query]".to_owned(),
                    description: "Send a GIF".to_owned(),
                },
                ServerCommand {
                    name: "leave".to_owned(),
                    hint: String::new(),
                    description: "Leave channel".to_owned(),
                },
            ]
        );
        Ok(())
    }

    #[tokio::test]
    async fn load_server_commands_falls_back_to_empty_on_http_error() -> TestResult {
        let (api, requests) =
            spawn_single_http_reply("500 Internal Server Error", r#"{"message":"boom"}"#)?;
        let sub = Subdomain::parse("acme")?;

        let commands =
            load_server_commands(&api, &sub, Uuid::from_u128(1), Some(Uuid::from_u128(2))).await;
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert_eq!(commands, Vec::new());
        Ok(())
    }

    #[tokio::test]
    async fn load_server_commands_skips_http_when_channel_is_none() -> TestResult {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let url = Url::parse(&format!("http://{addr}"))?;
        let token = BearerToken::parse("ik_workspace_test_token")?;
        let api =
            ChatClient::with_resolver(&token, HostResolver::with_overrides(url.clone(), url))?
                .with_retry_policy(kerm_chat_api::RetryPolicy::disabled());
        let sub = Subdomain::parse("acme")?;

        let commands = load_server_commands(&api, &sub, Uuid::from_u128(1), None).await;
        assert_eq!(commands, Vec::new());
        assert!(listener.accept().is_err());
        Ok(())
    }

    #[tokio::test]
    async fn load_cloud_limits_extras_honors_limits_and_defaults_on_missing_or_error() -> TestResult
    {
        let sub = Subdomain::parse("acme")?;

        let (api_false, _) = spawn_single_http_reply(
            "200 OK",
            r#"{"reminder_custom_date":false,"sidebar_categories":1}"#,
        )?;
        assert_eq!(
            load_cloud_limits_extras(&api_false, &sub).await,
            (false, Some(1))
        );

        let (api_true, _) = spawn_single_http_reply(
            "200 OK",
            r#"{"reminder_custom_date":true,"sidebar_categories":null}"#,
        )?;
        assert_eq!(
            load_cloud_limits_extras(&api_true, &sub).await,
            (true, None)
        );

        let (api_omitted, _) = spawn_single_http_reply("200 OK", "{}")?;
        assert_eq!(
            load_cloud_limits_extras(&api_omitted, &sub).await,
            (true, None)
        );

        let (api_err, _) =
            spawn_single_http_reply("500 Internal Server Error", r#"{"message":"boom"}"#)?;
        assert_eq!(load_cloud_limits_extras(&api_err, &sub).await, (true, None));
        Ok(())
    }

    #[tokio::test]
    async fn load_sidebar_preferences_best_effort_parses_both_in_single_call_and_defaults_on_error()
    -> TestResult {
        let sub = Subdomain::parse("acme")?;
        let uid = Uuid::from_u128(1);
        let peer_id = Uuid::from_u128(10);
        let gm_id = Uuid::from_u128(20);
        let (api_on, requests) = spawn_single_http_reply(
            "200 OK",
            &format!(
                r#"[
                    {{"user_id":"{uid}","category":"sidebar_settings","name":"show_unread_section","value":"true"}},
                    {{"user_id":"{uid}","category":"direct_channel_show","name":"{peer_id}","value":"false"}},
                    {{"user_id":"{uid}","category":"group_channel_show","name":"{gm_id}","value":"false"}},
                    {{"user_id":"{uid}","category":"display_settings","name":"collapse_previews","value":"true"}}
                ]"#
            ),
        )?;
        let (show_unreads, hidden, collapse_previews) =
            load_sidebar_preferences_best_effort(&api_on, &sub).await;
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert!(show_unreads);
        assert!(collapse_previews);
        assert!(hidden.hidden_direct_peers.contains(&peer_id));
        assert!(hidden.hidden_group_channels.contains(&gm_id));

        let (api_err, _) =
            spawn_single_http_reply("500 Internal Server Error", r#"{"message":"boom"}"#)?;
        assert_eq!(
            load_sidebar_preferences_best_effort(&api_err, &sub).await,
            (false, HiddenConversations::default(), false)
        );
        Ok(())
    }

    fn workspace_test_reply(
        path: &str,
        (team_id, me_id, ch_id): (Uuid, Uuid, Uuid),
        conferences_reply: (&'static str, &'static str),
    ) -> (&'static str, String) {
        if path.starts_with("/api/v4/users/me/servers?") {
            (
                "200 OK",
                format!(r#"[{{"id":"{team_id}","name":"acme","display_name":"Acme"}}]"#),
            )
        } else if path == "/api/v4/users/me" {
            (
                "200 OK",
                format!(r#"{{"id":"{me_id}","user_id":42,"username":"me"}}"#),
            )
        } else if path.ends_with("/channels") {
            (
                "200 OK",
                format!(
                    r#"[{{"id":"{ch_id}","team_id":"{team_id}","type":"O","name":"general","display_name":"General"}}]"#
                ),
            )
        } else if path == "/api/v4/conferences" {
            (conferences_reply.0, conferences_reply.1.to_owned())
        } else if path.ends_with("/channels/categories")
            || path.contains("/threads?")
            || path.contains("/posts/flagged?")
            || path.contains("/posts/scheduled/team/")
            || path == "/api/v4/cloud/limits"
        {
            ("200 OK", "{}".to_owned())
        } else if path.starts_with("/api/v4/config/client") {
            (
                "200 OK",
                r#"{"MaxPostSize":"8000","HasImageProxy":"true"}"#.to_owned(),
            )
        } else {
            ("200 OK", "[]".to_owned())
        }
    }

    fn spawn_workspace_server(
        conferences_reply: (&'static str, &'static str),
    ) -> TestResult<ChatClient> {
        let ids = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        thread::spawn(move || {
            for _ in 0..16 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let Ok(raw) = read_http_request(&mut stream) else {
                    break;
                };
                let path = raw
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or_default();
                let (status, body) = workspace_test_reply(path, ids, conferences_reply);
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                if stream.write_all(resp.as_bytes()).is_ok() {
                    drop(stream.flush());
                }
            }
        });
        let url = Url::parse(&format!("http://{addr}"))?;
        let token = BearerToken::parse("ik_workspace_test_token")?;
        Ok(
            ChatClient::with_resolver(&token, HostResolver::with_overrides(url.clone(), url))?
                .with_retry_policy(kerm_chat_api::RetryPolicy::disabled()),
        )
    }

    #[tokio::test]
    async fn load_workspace_populates_active_conferences() -> TestResult {
        let api = spawn_workspace_server((
            "200 OK",
            r#"[{"id":"call-1","channel_id":"chan-1","url":"https://kmeet.infomaniak.com/room-1","participants":["u1"]}]"#,
        ))?;
        let snapshot = Box::pin(load_workspace(
            &api,
            WorkspaceTarget::Preferred(None),
            async |_, _| {},
        ))
        .await?;
        assert_eq!(snapshot.active_conferences.len(), 1);
        assert_eq!(snapshot.active_conferences[0].id, "call-1");
        assert_eq!(snapshot.active_conferences[0].channel_id, "chan-1");
        assert_eq!(snapshot.max_post_size, 8_000);
        assert!(snapshot.has_image_proxy);
        assert!(!snapshot.collapse_previews);
        Ok(())
    }

    #[tokio::test]
    async fn load_client_config_honors_fields_and_falls_back_on_missing_or_error() -> TestResult {
        let sub = Subdomain::parse("acme")?;

        let (api_str, _) =
            spawn_single_http_reply("200 OK", r#"{"MaxPostSize":"4096","HasImageProxy":"true"}"#)?;
        assert_eq!(load_client_config(&api_str, &sub).await, (4_096, true));

        let (api_missing, _) = spawn_single_http_reply("200 OK", "{}")?;
        assert_eq!(
            load_client_config(&api_missing, &sub).await,
            (DEFAULT_MAX_POST_SIZE, false)
        );

        let (api_err, _) =
            spawn_single_http_reply("500 Internal Server Error", r#"{"message":"boom"}"#)?;
        assert_eq!(
            load_client_config(&api_err, &sub).await,
            (DEFAULT_MAX_POST_SIZE, false)
        );
        Ok(())
    }

    #[tokio::test]
    async fn load_workspace_degrades_gracefully_when_conferences_endpoint_fails() -> TestResult {
        let api = spawn_workspace_server(("500 Internal Server Error", r#"{"message":"boom"}"#))?;
        let snapshot = Box::pin(load_workspace(
            &api,
            WorkspaceTarget::Preferred(None),
            async |_, _| {},
        ))
        .await?;
        assert_eq!(snapshot.active_conferences, Vec::new());
        Ok(())
    }

    #[tokio::test]
    async fn verify_token_servers_handles_success_empty_and_forbidden() -> TestResult {
        let team_id = Uuid::from_u128(42);
        let (ok_api, _) = spawn_single_http_reply(
            "200 OK",
            &format!(r#"[{{"id":"{team_id}","name":"acme","display_name":"Acme Corp"}}]"#),
        )?;
        let servers = verify_token_servers(&ok_api).await?;
        assert_eq!(servers.len(), 1);
        assert_eq!(servers[0].display_name, "Acme Corp");

        let (empty_api, _) = spawn_single_http_reply("200 OK", "[]")?;
        let empty_err = verify_token_servers(&empty_api).await.err();
        assert_eq!(
            empty_err.map(|e| e.reason),
            Some(LoadErrorReason::NoWorkspace)
        );

        let (forbidden_api, _) = spawn_single_http_reply(
            "403 Forbidden",
            r#"{"result":"error","error":{"code":"not_authorized","description":"Missing kchat scope"}}"#,
        )?;
        let forbidden_err = verify_token_servers(&forbidden_api).await.err();
        assert_eq!(
            forbidden_err.as_ref().map(|e| e.kind),
            Some(LoadErrorKind::Forbidden)
        );
        assert!(matches!(
            forbidden_err.map(|e| e.reason),
            Some(LoadErrorReason::TokenMissingScope(_))
        ));
        Ok(())
    }
}
