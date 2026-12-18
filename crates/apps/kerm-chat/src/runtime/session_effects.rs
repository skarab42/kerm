//! Pusher real-time session lifecycle, workspace switching, and auth connect effects.

use kerm_chat_api::{BearerToken, ChatClient, Subdomain};
use kerm_chat_core::{
    config::{ConfigStore, UserConfig},
    loader::{LoadError, LoadErrorReason, WorkspaceTarget, load_workspace},
};
use kerm_chat_rt::{PusherConfig, RealtimeCommand, WorkspaceSubscription, run_session};
use kerm_core::AuthBackend;
use rust_i18n::t;
use tokio::sync::{mpsc, oneshot};
use tracing::{info, warn};

use super::{
    REALTIME_CHANNEL_CAPACITY, RealtimeHandle, RuntimeContext, auth_failed_action,
    draft_tasks::PendingDraftWrites, load_error_to_action, send_action,
};
use crate::{
    action::{Action, WorkspaceAction, WorkspaceSnapshot, WorkspaceSwitchOutcome},
    i18n::{format_load_error, format_logout_message},
};

pub(super) fn handle_connect_effect(
    ctx: &mut RuntimeContext,
    token: BearerToken,
    save_backend: Option<AuthBackend>,
    generation: u64,
) {
    let env_display = ctx.env_display();
    info!(
        save_backend = ?save_backend,
        "attempting kChat connection with user-provided token"
    );
    let Ok(client) = ChatClient::new(&token) else {
        warn!("failed to construct HTTP client for validated token");
        let tx = ctx.tx.clone();
        tokio::spawn(async move {
            send_action(
                &tx,
                auth_failed_action(
                    generation,
                    t!("error.invalid_token").into_owned(),
                    env_display,
                ),
            )
            .await;
        });
        return;
    };

    ctx.reset_in_flight_guards();
    ctx.api = Some(client.clone());
    let store = ctx.store.clone();
    let cfg = ctx.user_config.clone();
    let tx = ctx.tx.clone();
    let draft_writes = ctx.pending_draft_writes();

    tokio::spawn(async move {
        let action = match load_workspace_after_pending_drafts(
            &client,
            WorkspaceTarget::Preferred(cfg.workspace.as_deref()),
            draft_writes,
        )
        .await
        {
            Ok(snapshot) => {
                persist_connected_config_async(store, cfg, token, save_backend).await;
                Action::Workspace(WorkspaceAction::Loaded {
                    generation,
                    snapshot: Box::new(snapshot),
                })
            }
            Err(err) => auth_failed_action(generation, format_load_error(&err), env_display),
        };
        send_action(&tx, action).await;
    });
}

fn persist_connected_config(
    store: &ConfigStore,
    cfg: &UserConfig,
    token: &BearerToken,
    save_backend: Option<AuthBackend>,
) {
    if let Some(backend) = save_backend {
        match store.save_token_with_backend(backend, token) {
            Ok(()) => {
                if let Err(err) = store.save_auth_backend(backend) {
                    warn!(error = %err, "failed to save [auth] backend to config.toml");
                }
            }
            Err(err) => {
                warn!(error = %err, "failed to save token to secret store");
            }
        }
    }
    if let Err(err) = store.save_service_config(cfg) {
        warn!(error = %err, "failed to save config.toml");
    }
}

async fn persist_connected_config_async(
    store: ConfigStore,
    cfg: UserConfig,
    token: BearerToken,
    save_backend: Option<AuthBackend>,
) {
    if let Err(err) = tokio::task::spawn_blocking(move || {
        persist_connected_config(&store, &cfg, &token, save_backend);
    })
    .await
    {
        warn!(error = %err, "token persistence worker task failed");
    }
}

pub(super) fn handle_logout_effect(ctx: &mut RuntimeContext, generation: u64) {
    stop_realtime_session(ctx);
    ctx.reset_in_flight_guards();
    ctx.api = None;
    let store = ctx.store.clone();
    let env_path_display = ctx.env_display();
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let (message, is_error) =
            match tokio::task::spawn_blocking(move || store.clear_token()).await {
                Ok(Ok(report)) => (format_logout_message(report), false),
                Ok(Err(err)) => {
                    warn!(error = %err, "failed to clear stored token during /logout");
                    (
                        t!("cmd.logout_failed", detail = err.to_string()).into_owned(),
                        true,
                    )
                }
                Err(err) => {
                    warn!(error = %err, "logout worker task failed");
                    (
                        t!("cmd.logout_failed", detail = err.to_string()).into_owned(),
                        true,
                    )
                }
            };
        send_action(
            &tx,
            Action::Workspace(WorkspaceAction::LoggedOut {
                generation,
                message,
                is_error,
                env_path_display,
            }),
        )
        .await;
    });
}

pub(super) fn handle_switch_workspace(ctx: &RuntimeContext, subdomain: Subdomain, request_id: u64) {
    let api = ctx.api.clone();
    let env_path_display = ctx.env_display();
    let tx = ctx.tx.clone();
    let draft_writes = ctx.pending_draft_writes();
    tokio::spawn(async move {
        let result = match api {
            Some(api) => load_workspace_after_pending_drafts(
                &api,
                WorkspaceTarget::Switch(&subdomain),
                draft_writes,
            )
            .await
            .map(Box::new),
            None => Err(LoadError::unauthorized(LoadErrorReason::TokenInvalid(None))),
        };
        send_action(
            &tx,
            Action::Workspace(WorkspaceAction::SwitchCompleted(WorkspaceSwitchOutcome {
                request_id,
                result,
                env_path_display,
            })),
        )
        .await;
    });
}

pub(super) fn start_realtime_session(
    ctx: &mut RuntimeContext,
    generation: u64,
    sub: WorkspaceSubscription,
) {
    stop_realtime_session(ctx);
    ctx.reset_in_flight_guards();
    let Some(api) = ctx.api.clone() else {
        return;
    };

    let tx_actions = ctx.tx.clone();
    let (cmd_tx, mut cmd_rx) = mpsc::channel(REALTIME_CHANNEL_CAPACITY);
    let (rt_tx, mut rt_rx) = mpsc::channel(REALTIME_CHANNEL_CAPACITY);
    let (stop_tx, mut stop_rx) = oneshot::channel::<()>();

    let config = PusherConfig::new(vec![sub]);
    let session = tokio::spawn(async move {
        run_session(&api, &config, &rt_tx, &mut cmd_rx).await;
    });
    let forwarder = tokio::spawn(async move {
        loop {
            let event = tokio::select! {
                biased;
                _ = &mut stop_rx => break,
                maybe_event = rt_rx.recv() => match maybe_event {
                    Some(ev) => ev,
                    None => break,
                },
            };
            tokio::select! {
                biased;
                _ = &mut stop_rx => break,
                res = tx_actions.send(Action::Realtime { generation, event }) => {
                    if res.is_err() {
                        break;
                    }
                }
            }
        }
    });
    ctx.realtime = Some(RealtimeHandle::new(session, forwarder, stop_tx, cmd_tx));
}

pub(super) fn stop_realtime_session(ctx: &mut RuntimeContext) {
    ctx.realtime = None;
}

pub(super) fn send_realtime_cmd(ctx: &RuntimeContext, cmd: RealtimeCommand) {
    if let Some(rt) = &ctx.realtime {
        rt.send(cmd);
    }
}

pub(super) fn wake_realtime_session(ctx: &RuntimeContext) {
    if let Some(rt) = &ctx.realtime {
        rt.wake();
    }
}

async fn load_workspace_after_pending_drafts(
    api: &ChatClient,
    target: WorkspaceTarget<'_>,
    draft_writes: PendingDraftWrites,
) -> Result<WorkspaceSnapshot, LoadError> {
    load_workspace(api, target, async move |workspace, user_id| {
        draft_writes.wait_for_workspace(workspace, user_id).await;
    })
    .await
}

pub(super) fn spawn_workspace_load(
    api: ChatClient,
    preferred_workspace: Option<String>,
    env_path_display: String,
    generation: u64,
    tx: mpsc::Sender<Action>,
) {
    tokio::spawn(async move {
        let action = match load_workspace_after_pending_drafts(
            &api,
            WorkspaceTarget::Preferred(preferred_workspace.as_deref()),
            PendingDraftWrites::default(),
        )
        .await
        {
            Ok(snapshot) => Action::Workspace(WorkspaceAction::Loaded {
                generation,
                snapshot: Box::new(snapshot),
            }),
            Err(err) if err.is_auth_or_scope_failure() => {
                auth_failed_action(generation, format_load_error(&err), env_path_display)
            }
            Err(err) => load_error_to_action(&err, &env_path_display, generation, None, None),
        };
        send_action(&tx, action).await;
    });
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::BearerToken;
    use kerm_chat_core::config::{ConfigStore, UserConfig};
    use kerm_core::{AuthBackend, KermPaths};

    use super::persist_connected_config;

    #[test]
    fn persist_connected_config_only_updates_auth_backend_after_token_save_succeeds()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "kerm-chat-persist-order-test-{}",
            std::process::id()
        ));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;

        let store = ConfigStore::from_paths(KermPaths::from_dir(dir.clone(), true));
        store.save_auth_backend(AuthBackend::Auto)?;
        let token = BearerToken::parse("test-token-value")?;
        let cfg = UserConfig::default();

        // Malformed `.env` makes `save_token_with_backend(Env)` fail -> `[auth] backend` stays Auto.
        std::fs::write(store.env_path(), "MALFORMED LINE WITHOUT EQUALS\n")?;
        persist_connected_config(&store, &cfg, &token, Some(AuthBackend::Env));
        assert_eq!(store.load_config().auth.backend, AuthBackend::Auto);

        // Once `.env` is valid, saving succeeds and `[auth] backend` is updated to Env.
        std::fs::remove_file(store.env_path())?;
        persist_connected_config(&store, &cfg, &token, Some(AuthBackend::Env));
        assert_eq!(store.load_config().auth.backend, AuthBackend::Env);
        assert!(
            std::fs::read_to_string(store.env_path())?.contains("KERM_API_TOKEN=test-token-value")
        );

        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
