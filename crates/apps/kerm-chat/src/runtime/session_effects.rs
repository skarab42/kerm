//! Pusher real-time session lifecycle, workspace switching, auth connect, and config persistence effects.

use kerm_chat_api::{BearerToken, ChatClient, Subdomain};
use kerm_chat_rt::{PusherConfig, RealtimeCommand, WorkspaceSubscription, run_session};
use kerm_tui::{
    KeymapFile, KeymapPreset, TerminalSession, ThemePreset, ThemeRegistry, UiConfigStore,
    UiPreferences, ensure_keymap_file, ensure_theme_file, open_file_in_os,
};
use rust_i18n::t;
use tokio::sync::mpsc;
use tracing::{info, warn};

use super::{
    REALTIME_CHANNEL_CAPACITY, RealtimeHandle, RuntimeContext, auth_failed_action,
    draft_tasks::PendingDraftWrites, load_error_to_action, send_action,
};
use crate::{
    action::{Action, WorkspaceAction, WorkspaceSnapshot, WorkspaceSwitchOutcome},
    config::{ConfigStore, NotificationConfig, UserConfig},
    loader::{LoadError, WorkspaceTarget, load_workspace},
};

pub(super) fn handle_connect_effect(
    ctx: &mut RuntimeContext,
    token: BearerToken,
    save_token: bool,
    generation: u64,
) {
    let env_display = ctx.env_display();
    info!(
        save_token,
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
                persist_connected_config(&store, &cfg, &token, save_token);
                Action::Workspace(WorkspaceAction::Loaded {
                    generation,
                    snapshot: Box::new(snapshot),
                })
            }
            Err(err) => auth_failed_action(generation, err.message, env_display),
        };
        send_action(&tx, action).await;
    });
}

fn persist_connected_config(
    store: &ConfigStore,
    cfg: &UserConfig,
    token: &BearerToken,
    save_token: bool,
) {
    if save_token && let Err(err) = store.save_token(token) {
        warn!(error = %err, "failed to save token to config .env");
    }
    if let Err(err) = store.save_service_config(cfg) {
        warn!(error = %err, "failed to save config.toml");
    }
}

pub(super) fn handle_save_command_history(ctx: &RuntimeContext, commands: &[String]) {
    if let Err(err) = ctx.store.save_command_history(commands) {
        warn!("failed to persist command history: {err}");
    }
}

pub(super) fn handle_save_collapsed_sections(ctx: &mut RuntimeContext, sections: Vec<String>) {
    ctx.user_config.collapsed_sections = sections;
    persist_service_preferences(ctx, "collapsed sidebar sections");
}

pub(super) fn handle_save_notifications(
    ctx: &mut RuntimeContext,
    notifications: NotificationConfig,
) {
    ctx.user_config.notifications = notifications;
    persist_service_preferences(ctx, "notifications");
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
            None => Err(LoadError::unauthorized(
                t!("error.invalid_token").into_owned(),
            )),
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

pub(super) fn save_workspace_preference(ctx: &mut RuntimeContext, subdomain: &Subdomain) {
    ctx.user_config.workspace = Some(subdomain.as_str().to_owned());
    persist_service_preferences(ctx, "workspace");
}

pub(super) fn handle_save_theme(ctx: &mut RuntimeContext, name: String) {
    ctx.user_config.ui.theme.clone_from(&name);
    persist_ui_preference(ctx, "theme", |ui| ui.theme = name);
}

pub(super) fn handle_edit_theme(ctx: &RuntimeContext, name: String, base: ThemePreset) {
    let dir = ctx.store.themes_dir();
    spawn_config_task(
        ctx,
        dir,
        "theme edit",
        move |dir| {
            let result = ensure_theme_file(&dir, &name, base)
                .and_then(|(path, _)| open_file_in_os(&path).map(|()| path))
                .map_err(|err| err.to_string());
            WorkspaceAction::ThemeEditResult(result)
        },
        |err| Some(WorkspaceAction::ThemeEditResult(Err(err))),
    );
}

pub(super) fn handle_reload_config(ctx: &RuntimeContext, reload_themes: bool) {
    let (path, label) = if reload_themes {
        (ctx.store.themes_dir(), "theme reload")
    } else {
        (ctx.store.keymap_path(), "keymap reload")
    };
    spawn_config_task(
        ctx,
        path,
        label,
        move |path| {
            if reload_themes {
                WorkspaceAction::ThemesReloaded(ThemeRegistry::load_from_dir(&path))
            } else {
                WorkspaceAction::KeymapReloaded(KeymapFile::load(&path))
            }
        },
        |_| None,
    );
}

pub(super) fn handle_save_keymap(ctx: &mut RuntimeContext, preset: KeymapPreset) {
    ctx.user_config.ui.keymap = preset;
    persist_ui_preference(ctx, "keymap", |ui| ui.keymap = preset);
}

pub(super) fn handle_edit_keymap(ctx: &RuntimeContext) {
    let path = ctx.store.keymap_path();
    spawn_config_task(
        ctx,
        path,
        "keymap edit",
        |path| {
            let result = ensure_keymap_file(&path)
                .and_then(|_| open_file_in_os(&path))
                .map(|()| path)
                .map_err(|err| err.to_string());
            WorkspaceAction::KeymapEditResult(result)
        },
        |err| Some(WorkspaceAction::KeymapEditResult(Err(err))),
    );
}

fn spawn_config_task(
    ctx: &RuntimeContext,
    path: std::path::PathBuf,
    label: &'static str,
    task: impl FnOnce(std::path::PathBuf) -> WorkspaceAction + Send + 'static,
    on_join_error: impl FnOnce(String) -> Option<WorkspaceAction> + Send + 'static,
) {
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let action = match tokio::task::spawn_blocking(move || task(path)).await {
            Ok(action) => Some(action),
            Err(err) => {
                warn!(kind = label, error = %err, "blocking config task failed");
                on_join_error(err.to_string())
            }
        };
        if let Some(action) = action {
            send_action(&tx, Action::Workspace(action)).await;
        }
    });
}

fn persist_service_preferences(ctx: &RuntimeContext, preference: &'static str) {
    if let Err(err) = ctx.store.save_service_config(&ctx.user_config) {
        warn!(preference, error = %err, "failed to persist chat preferences");
    }
}

fn persist_ui_preference(
    ctx: &mut RuntimeContext,
    preference: &'static str,
    mutate: impl FnOnce(&mut UiPreferences),
) {
    match ctx.store.update_ui_preferences(mutate) {
        Ok(ui) => ctx.user_config.ui = ui,
        Err(err) => warn!(preference, error = %err, "failed to persist UI preference"),
    }
}

pub(super) fn handle_set_mouse_capture(
    session: Option<&mut TerminalSession>,
    ctx: &mut RuntimeContext,
    enabled: bool,
) {
    if let Some(session) = session
        && let Err(err) = session.set_mouse_capture(enabled)
    {
        warn!(enabled, error = %err, "failed to toggle terminal mouse capture");
    }
    ctx.user_config.ui.mouse_capture = enabled;
    persist_ui_preference(ctx, "mouse capture", |ui| ui.mouse_capture = enabled);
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
    ctx.realtime_cmd_tx = Some(cmd_tx);

    let config = PusherConfig::new(vec![sub]);
    let session = tokio::spawn(async move {
        run_session(&api, &config, &rt_tx, &mut cmd_rx).await;
    });
    let forwarder = tokio::spawn(async move {
        while let Some(event) = rt_rx.recv().await {
            if tx_actions
                .send(Action::Realtime { generation, event })
                .await
                .is_err()
            {
                break;
            }
        }
    });
    ctx.realtime = Some(RealtimeHandle { session, forwarder });
}

pub(super) fn stop_realtime_session(ctx: &mut RuntimeContext) {
    ctx.realtime = None;
    ctx.realtime_cmd_tx = None;
}

pub(super) fn send_realtime_cmd(ctx: &RuntimeContext, cmd: RealtimeCommand) {
    if let Some(cmd_tx) = &ctx.realtime_cmd_tx
        && let Err(err) = cmd_tx.try_send(cmd)
    {
        warn!(error = %err, "failed to enqueue realtime command");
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
                auth_failed_action(generation, err.message, env_path_display)
            }
            Err(err) => load_error_to_action(err, &env_path_display, generation, None, None),
        };
        send_action(&tx, action).await;
    });
}
