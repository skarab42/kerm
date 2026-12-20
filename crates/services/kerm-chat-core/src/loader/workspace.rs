//! Workspace discovery and initial bootstrap data loaders.

use std::collections::HashSet;

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{channel::Channel, server::Server},
};
use tracing::{error, info};
use uuid::Uuid;

use super::{
    LoadError, LoadErrorReason, UnreadThreadsTotals, WorkspaceTarget, collect_dm_peer_ids,
    errors::log_and_format_sign_in_error, load_drafts, load_flagged_post_ids, load_scheduled_posts,
    load_unread_threads_totals,
};
use crate::{
    command::{COMMAND_SPECS, ServerCommand, normalize_server_commands},
    model::WorkspaceSnapshot,
};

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
    let servers = api
        .list_servers()
        .await
        .map_err(|err| log_and_format_sign_in_error("list_servers", &err))?;
    if servers.is_empty() {
        error!("kChat list_servers returned 0 workspaces");
        return Err(LoadError::other(LoadErrorReason::NoWorkspace));
    }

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
    let extras = load_workspace_extras(api, extras_ctx, before_drafts).await;
    info!(subdomain = %subdomain, channels = channels.len(), users = users.len(), "workspace loaded");
    Ok(WorkspaceSnapshot {
        servers,
        active_server_idx,
        me,
        channels,
        members,
        categories: categories.categories,
        category_order: categories.order,
        users,
        statuses: status_list
            .into_iter()
            .map(|e| (e.user_id, e.status))
            .collect(),
        unread_threads_totals: extras.unread_threads_totals,
        drafts: extras.drafts,
        scheduled_posts: extras.scheduled_posts,
        flagged_post_ids: extras.flagged_post_ids,
        custom_emojis: extras.custom_emojis,
        server_commands: extras.server_commands,
        reminder_custom_date: extras.reminder_custom_date,
    })
}

fn initial_peer_and_status_ids(channels: &[Channel], me_id: Uuid) -> (Vec<Uuid>, Vec<Uuid>) {
    let dm_peers = collect_dm_peer_ids(channels, me_id);
    let mut status_ids = dm_peers.clone();
    if !status_ids.contains(&me_id) {
        status_ids.push(me_id);
    }
    (dm_peers, status_ids)
}

struct WorkspaceExtrasContext<'a> {
    subdomain: &'a Subdomain,
    team_id: Uuid,
    me_id: Uuid,
    first_channel_id: Option<Uuid>,
}

struct WorkspaceExtras {
    unread_threads_totals: UnreadThreadsTotals,
    drafts: Vec<kerm_chat_api::models::draft::Draft>,
    scheduled_posts: Vec<kerm_chat_api::models::scheduled::ScheduledPost>,
    flagged_post_ids: HashSet<Uuid>,
    custom_emojis: Vec<kerm_chat_api::models::emoji::CustomEmoji>,
    server_commands: Vec<ServerCommand>,
    reminder_custom_date: bool,
}

async fn load_workspace_extras(
    api: &ChatClient,
    ctx: WorkspaceExtrasContext<'_>,
    before_drafts: impl AsyncFnOnce(&Subdomain, Uuid),
) -> WorkspaceExtras {
    let (
        unread_threads_totals,
        drafts,
        scheduled_posts,
        flagged_post_ids,
        custom_emojis,
        server_commands,
        reminder_custom_date,
    ) = tokio::join!(
        load_unread_threads_totals(api, ctx.subdomain, ctx.team_id),
        async {
            before_drafts(ctx.subdomain, ctx.me_id).await;
            load_drafts(api, ctx.subdomain, ctx.team_id).await
        },
        async {
            load_scheduled_posts(api, ctx.subdomain, ctx.team_id)
                .await
                .unwrap_or_else(|err| {
                    tracing::warn!(
                        subdomain = %ctx.subdomain,
                        team_id = %ctx.team_id,
                        error = %err,
                        "failed to load scheduled posts during bootstrap"
                    );
                    Vec::new()
                })
        },
        load_flagged_post_ids(api, ctx.subdomain, ctx.team_id),
        load_custom_emojis(api, ctx.subdomain),
        load_server_commands(api, ctx.subdomain, ctx.team_id, ctx.first_channel_id),
        load_reminder_custom_date(api, ctx.subdomain),
    );
    WorkspaceExtras {
        unread_threads_totals,
        drafts,
        scheduled_posts,
        flagged_post_ids,
        custom_emojis,
        server_commands,
        reminder_custom_date,
    }
}

async fn load_server_commands(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    first_channel_id: Option<Uuid>,
) -> Vec<ServerCommand> {
    let Some(channel_id) = first_channel_id else {
        return Vec::new();
    };
    match api
        .list_command_suggestions(subdomain, team_id, channel_id, "/")
        .await
    {
        Ok(suggestions) => normalize_server_commands(suggestions, COMMAND_SPECS),
        Err(err) => {
            tracing::warn!(
                subdomain = %subdomain,
                %team_id,
                %channel_id,
                error = ?err,
                "failed to load server slash commands; continuing without server commands"
            );
            Vec::new()
        }
    }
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

async fn load_custom_emojis(
    api: &ChatClient,
    subdomain: &Subdomain,
) -> Vec<kerm_chat_api::models::emoji::CustomEmoji> {
    match api.list_custom_emojis(subdomain, 0, 200).await {
        Ok(emojis) => emojis,
        Err(err) => {
            tracing::warn!(
                subdomain = %subdomain,
                error = ?err,
                "failed to load custom emojis; continuing without custom emojis"
            );
            Vec::new()
        }
    }
}

async fn load_reminder_custom_date(api: &ChatClient, subdomain: &Subdomain) -> bool {
    match api.get_cloud_limits(subdomain).await {
        Ok(limits) => limits.reminder_custom_date.unwrap_or(true),
        Err(err) => {
            tracing::debug!(
                subdomain = %subdomain,
                error = ?err,
                "failed to load cloud limits; defaulting reminder_custom_date to true"
            );
            true
        }
    }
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

    use super::{load_reminder_custom_date, load_server_commands};
    use crate::command::ServerCommand;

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
            {"Complete": "/Header", "Suggestion": "/header", "Hint": " [text] ", "Description": " Set header "},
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
                    name: "header".to_owned(),
                    hint: "[text]".to_owned(),
                    description: "Set header".to_owned(),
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
    async fn load_reminder_custom_date_honors_limits_and_defaults_true_on_missing_or_error()
    -> TestResult {
        let sub = Subdomain::parse("acme")?;

        let (api_false, _) =
            spawn_single_http_reply("200 OK", r#"{"reminder_custom_date":false}"#)?;
        assert!(!load_reminder_custom_date(&api_false, &sub).await);

        let (api_true, _) = spawn_single_http_reply("200 OK", r#"{"reminder_custom_date":true}"#)?;
        assert!(load_reminder_custom_date(&api_true, &sub).await);

        let (api_omitted, _) = spawn_single_http_reply("200 OK", "{}")?;
        assert!(load_reminder_custom_date(&api_omitted, &sub).await);

        let (api_err, _) =
            spawn_single_http_reply("500 Internal Server Error", r#"{"message":"boom"}"#)?;
        assert!(load_reminder_custom_date(&api_err, &sub).await);
        Ok(())
    }
}
