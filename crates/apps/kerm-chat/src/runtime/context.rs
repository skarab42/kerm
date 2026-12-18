//! Runtime execution context, realtime task handles, and request coalescing guards.

use std::time::Duration;

use kerm_chat_api::ChatClient;
use kerm_chat_core::{
    config::{ConfigStore, UserConfig},
    loader::LoadError,
    sync::{RefreshCoalescer, SerializedWriteQueue},
};
use kerm_chat_rt::RealtimeCommand;
use kerm_tui::{NotifyCapabilities, TuiPreferences};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};
use uuid::Uuid;

use super::{
    api_tasks::{RefreshChannelsJob, RefreshStatusesParams},
    draft_tasks::DraftTaskKey,
    load_error_to_action,
    search_tasks::BookmarkTaskKey,
    send_action, unauthorized_action,
};
use crate::action::{Action, WorkspaceAction, params::PostLoadParams};

const REALTIME_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

/// Owns the Pusher session task, its event-forwarding task, and its command sender.
///
/// Shutting down or dropping the handle signals the forwarder to stop (dropping `rt_rx` so
/// `kerm_chat_rt::run_session` sends a WebSocket close frame `ws.close(None)` before exiting)
/// and waits up to [`REALTIME_SHUTDOWN_TIMEOUT`] before falling back to task abort.
pub(super) struct RealtimeHandle {
    session: Option<JoinHandle<()>>,
    forwarder: JoinHandle<()>,
    stop_tx: Option<oneshot::Sender<()>>,
    cmd_tx: mpsc::Sender<RealtimeCommand>,
}

impl RealtimeHandle {
    pub(super) const fn new(
        session: JoinHandle<()>,
        forwarder: JoinHandle<()>,
        stop_tx: oneshot::Sender<()>,
        cmd_tx: mpsc::Sender<RealtimeCommand>,
    ) -> Self {
        Self {
            session: Some(session),
            forwarder,
            stop_tx: Some(stop_tx),
            cmd_tx,
        }
    }

    #[cfg(test)]
    pub(super) fn stub(cmd_tx: mpsc::Sender<RealtimeCommand>) -> Self {
        let (stop_tx, stop_rx) = oneshot::channel::<()>();
        let forwarder = tokio::spawn(async move {
            drop(stop_rx.await);
        });
        let session = tokio::spawn(async {});
        Self::new(session, forwarder, stop_tx, cmd_tx)
    }

    pub(super) fn send(&self, cmd: RealtimeCommand) {
        if let Err(err) = self.cmd_tx.try_send(cmd) {
            tracing::warn!(error = %err, "failed to enqueue realtime command");
        }
    }

    /// Interrupts reconnect backoff or immediately probes an active Pusher connection.
    pub(super) fn wake(&self) {
        self.send(RealtimeCommand::Wake);
    }

    /// Gracefully shuts down the realtime session and awaits its WebSocket close handshake up to
    /// [`REALTIME_SHUTDOWN_TIMEOUT`].
    pub(super) async fn shutdown(mut self) {
        drop(self.stop_tx.take());
        if let Some(mut session) = self.session.take()
            && tokio::time::timeout(REALTIME_SHUTDOWN_TIMEOUT, &mut session)
                .await
                .is_err()
        {
            session.abort();
        }
    }
}

impl Drop for RealtimeHandle {
    fn drop(&mut self) {
        drop(self.stop_tx.take());
        let Some(mut session) = self.session.take() else {
            return;
        };
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                if tokio::time::timeout(REALTIME_SHUTDOWN_TIMEOUT, &mut session)
                    .await
                    .is_err()
                {
                    session.abort();
                }
            });
        } else {
            self.forwarder.abort();
            session.abort();
        }
    }
}

pub(super) struct RuntimeContext {
    pub(super) api: Option<ChatClient>,
    pub(super) external_http: Option<reqwest::Client>,
    pub(super) store: ConfigStore,
    pub(super) user_config: UserConfig,
    pub(super) tui_prefs: TuiPreferences,
    pub(super) notify_caps: NotifyCapabilities,
    pub(super) tx: mpsc::Sender<Action>,
    pub(super) realtime: Option<RealtimeHandle>,
    pub(super) channels_refresh: RefreshCoalescer<RefreshChannelsJob>,
    pub(super) statuses_refresh: RefreshCoalescer<RefreshStatusesParams>,
    pub(super) posts_refresh: RefreshCoalescer<PostLoadParams>,
    pub(super) draft_tasks: SerializedWriteQueue<DraftTaskKey>,
    pub(super) bookmark_tasks: SerializedWriteQueue<BookmarkTaskKey>,
    #[cfg(test)]
    pub(super) fake_io: bool,
}

impl RuntimeContext {
    pub(super) fn new(
        api: Option<ChatClient>,
        store: ConfigStore,
        (user_config, tui_prefs): (UserConfig, TuiPreferences),
        tx: mpsc::Sender<Action>,
        notify_caps: NotifyCapabilities,
    ) -> Self {
        let external_http = match kerm_core::build_http_client(
            concat!("kerm-chat/", env!("CARGO_PKG_VERSION")),
            Duration::from_secs(15),
        ) {
            Ok(client) => Some(client),
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "failed to build external HTTP client; external image previews disabled"
                );
                None
            }
        };
        Self {
            api,
            external_http,
            store,
            user_config,
            tui_prefs,
            notify_caps,
            tx,
            realtime: None,
            channels_refresh: RefreshCoalescer::default(),
            statuses_refresh: RefreshCoalescer::default(),
            posts_refresh: RefreshCoalescer::default(),
            draft_tasks: SerializedWriteQueue::new(),
            bookmark_tasks: SerializedWriteQueue::new(),
            #[cfg(test)]
            fake_io: true,
        }
    }

    pub(super) fn reset_in_flight_guards(&mut self) {
        self.channels_refresh = RefreshCoalescer::default();
        self.statuses_refresh = RefreshCoalescer::default();
        self.posts_refresh = RefreshCoalescer::default();
    }

    pub(super) async fn shutdown_realtime(&mut self) {
        if let Some(rt) = self.realtime.take() {
            rt.shutdown().await;
        }
    }

    pub(super) fn env_display(&self) -> String {
        self.store.env_path().display().to_string()
    }

    /// Spawns an API task when a client is configured and forwards any returned [`Action`].
    pub(super) fn spawn_api_action<F, Fut>(&self, run: F)
    where
        F: FnOnce(ChatClient, String) -> Fut + Send + 'static,
        Fut: Future<Output = Option<Action>> + Send,
    {
        let Some(api) = self.api.clone() else {
            return;
        };
        let tx = self.tx.clone();
        let env_display = self.env_display();
        tokio::spawn(async move {
            if let Some(action) = run(api, env_display).await {
                send_action(&tx, action).await;
            }
        });
    }

    /// Spawns a coalesced API task when a client is configured, forwarding any returned
    /// [`Action`] and cancelling queued trailing work on [`Action::AuthFailed`].
    pub(super) fn spawn_coalesced_api_action<T, F, Fut>(
        &self,
        coalescer: &RefreshCoalescer<T>,
        initial: T,
        mut run: F,
    ) where
        T: Send + 'static,
        F: FnMut(ChatClient, String, T) -> Fut + Send + 'static,
        Fut: Future<Output = Option<Action>> + Send,
    {
        let Some(api) = self.api.clone() else {
            return;
        };
        let tx = self.tx.clone();
        let env_display = self.env_display();
        coalescer.spawn_coalesced(initial, move |job| {
            let fut = run(api.clone(), env_display.clone(), job);
            let tx = tx.clone();
            async move {
                let Some(action) = fut.await else {
                    return false;
                };
                let stop_pending = matches!(
                    action,
                    Action::Workspace(WorkspaceAction::AuthFailed { .. })
                );
                send_action(&tx, action).await;
                stop_pending
            }
        });
    }

    pub(super) fn spawn_api_result<T, F, Fut, MapOk>(
        &self,
        generation: u64,
        channel_id: Option<Uuid>,
        run: F,
        map_ok: MapOk,
    ) where
        F: FnOnce(ChatClient) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, LoadError>> + Send,
        MapOk: FnOnce(T) -> Action + Send + 'static,
    {
        self.spawn_api_result_or(run, map_ok, move |err, env| {
            load_error_to_action(&err, env, generation, channel_id, None)
        });
    }

    pub(super) fn spawn_api_result_or<T, F, Fut, MapOk, MapErr>(
        &self,
        run: F,
        map_ok: MapOk,
        map_err: MapErr,
    ) where
        F: FnOnce(ChatClient) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, LoadError>> + Send,
        MapOk: FnOnce(T) -> Action + Send + 'static,
        MapErr: FnOnce(LoadError, &str) -> Action + Send + 'static,
    {
        self.spawn_api_action(move |api, env| async move {
            Some(match run(api).await {
                Ok(value) => map_ok(value),
                Err(err) => map_err(err, &env),
            })
        });
    }

    /// Spawns a fire-and-forget unit API task that routes `401 Unauthorized` to
    /// [`Action::AuthFailed`] and logs non-auth failures with `tracing::warn!`.
    pub(super) fn spawn_api_unit_with_auth_check<F, Fut>(
        &self,
        generation: u64,
        context: &'static str,
        run: F,
    ) where
        F: FnOnce(ChatClient) -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), LoadError>> + Send,
    {
        drop(self.spawn_api_unit_handle(generation, context, run));
    }

    pub(super) fn spawn_api_unit_handle<F, Fut>(
        &self,
        generation: u64,
        context: &'static str,
        run: F,
    ) -> Option<JoinHandle<()>>
    where
        F: FnOnce(ChatClient) -> Fut + Send + 'static,
        Fut: Future<Output = Result<(), LoadError>> + Send,
    {
        let api = self.api.clone()?;
        let tx = self.tx.clone();
        let env_display = self.env_display();
        Some(tokio::spawn(async move {
            if let Err(err) = run(api).await {
                if let Some(action) = unauthorized_action(&err, &env_display, generation) {
                    send_action(&tx, action).await;
                } else {
                    tracing::warn!(error = ?err.reason, "{context}");
                }
            }
        }))
    }
}

/// Periodic UI tick timer with `Delay` missed-tick policy and idle-to-active reset.
pub(super) struct UiTickTimer {
    interval: tokio::time::Interval,
    was_armed: bool,
}

impl UiTickTimer {
    pub(super) fn with_period(period: Duration) -> Self {
        let mut interval = tokio::time::interval(period);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        Self {
            interval,
            was_armed: false,
        }
    }

    pub(super) fn sync(&mut self, needs_tick: bool) -> &mut tokio::time::Interval {
        if needs_tick && !self.was_armed {
            self.interval.reset();
        }
        self.was_armed = needs_tick;
        &mut self.interval
    }
}
