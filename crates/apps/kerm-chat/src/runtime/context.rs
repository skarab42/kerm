//! Runtime execution context, realtime task handles, and request coalescing guards.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use kerm_chat_api::ChatClient;
use kerm_chat_rt::RealtimeCommand;
use kerm_tui::NotifyCapabilities;
use tokio::{sync::mpsc, task::JoinHandle};
use uuid::Uuid;

use super::{
    api_tasks::{RefreshChannelsJob, RefreshStatusesParams},
    draft_tasks::{DraftTask, DraftTaskKey},
    load_error_to_action,
    search_tasks::{BookmarkTask, BookmarkTaskKey},
    send_action, unauthorized_action,
};
use crate::{
    action::{Action, PostLoadParams, WorkspaceAction},
    config::{ConfigStore, UserConfig},
    loader::LoadError,
};

/// Owns both the Pusher session task and its event-forwarding task, aborting both on drop.
pub(super) struct RealtimeHandle {
    pub(super) session: JoinHandle<()>,
    pub(super) forwarder: JoinHandle<()>,
}

impl Drop for RealtimeHandle {
    fn drop(&mut self) {
        self.session.abort();
        self.forwarder.abort();
    }
}

struct CoalescerState<T> {
    in_flight: bool,
    pending: Option<T>,
}

impl<T> Default for CoalescerState<T> {
    fn default() -> Self {
        Self {
            in_flight: false,
            pending: None,
        }
    }
}

/// Coalesces rapid refresh requests to at most 1 in-flight + 1 trailing fetch.
pub(super) struct RefreshCoalescer<T>(Arc<Mutex<CoalescerState<T>>>);

impl<T> Clone for RefreshCoalescer<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Default for RefreshCoalescer<T> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(CoalescerState::default())))
    }
}

impl<T> RefreshCoalescer<T> {
    fn lock_state(&self) -> std::sync::MutexGuard<'_, CoalescerState<T>> {
        match self.0.lock() {
            Ok(guard) => guard,
            Err(poisoned) => {
                tracing::warn!("refresh coalescer mutex poisoned; recovering");
                poisoned.into_inner()
            }
        }
    }

    pub(super) fn try_start_or_queue(&self, params: T) -> Option<T> {
        let mut guard = self.lock_state();
        if guard.in_flight {
            guard.pending = Some(params);
            None
        } else {
            guard.in_flight = true;
            drop(guard);
            Some(params)
        }
    }

    pub(super) fn take_pending_or_finish(&self) -> Option<T> {
        let mut guard = self.lock_state();
        let next = guard.pending.take();
        if next.is_none() {
            guard.in_flight = false;
        }
        next
    }

    pub(super) fn clear_pending(&self) {
        self.lock_state().pending = None;
    }

    fn clear_pending_and_finish(&self) {
        let mut guard = self.lock_state();
        guard.pending = None;
        guard.in_flight = false;
    }

    /// Spawns a coalesced worker for `initial`, draining at most one trailing pending job.
    /// Returning `true` from `run_once` cancels any queued pending job and stops draining.
    pub(super) fn spawn_coalesced<F, Fut>(&self, initial: T, mut run_once: F)
    where
        T: Send + 'static,
        F: FnMut(T) -> Fut + Send + 'static,
        Fut: Future<Output = bool> + Send,
    {
        let Some(first) = self.try_start_or_queue(initial) else {
            return;
        };
        let coalescer = self.clone();
        tokio::spawn(async move {
            let mut current = Some(first);
            while let Some(job) = current {
                if run_once(job).await {
                    coalescer.clear_pending_and_finish();
                    break;
                }
                current = coalescer.take_pending_or_finish();
            }
        });
    }
}

pub(super) struct RuntimeContext {
    pub(super) api: Option<ChatClient>,
    pub(super) external_http: Option<reqwest::Client>,
    pub(super) store: ConfigStore,
    pub(super) user_config: UserConfig,
    pub(super) notify_caps: NotifyCapabilities,
    pub(super) tx: mpsc::Sender<Action>,
    pub(super) realtime: Option<RealtimeHandle>,
    pub(super) realtime_cmd_tx: Option<mpsc::Sender<RealtimeCommand>>,
    pub(super) channels_refresh: RefreshCoalescer<RefreshChannelsJob>,
    pub(super) statuses_refresh: RefreshCoalescer<RefreshStatusesParams>,
    pub(super) posts_refresh: RefreshCoalescer<PostLoadParams>,
    pub(super) draft_tasks: HashMap<DraftTaskKey, DraftTask>,
    pub(super) bookmark_tasks: HashMap<BookmarkTaskKey, BookmarkTask>,
}

impl RuntimeContext {
    pub(super) fn new(
        api: Option<ChatClient>,
        store: ConfigStore,
        user_config: UserConfig,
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
            notify_caps,
            tx,
            realtime: None,
            realtime_cmd_tx: None,
            channels_refresh: RefreshCoalescer::default(),
            statuses_refresh: RefreshCoalescer::default(),
            posts_refresh: RefreshCoalescer::default(),
            draft_tasks: HashMap::new(),
            bookmark_tasks: HashMap::new(),
        }
    }

    pub(super) fn reset_in_flight_guards(&mut self) {
        self.channels_refresh = RefreshCoalescer::default();
        self.statuses_refresh = RefreshCoalescer::default();
        self.posts_refresh = RefreshCoalescer::default();
    }

    pub(super) fn env_display(&self) -> String {
        self.store
            .token_storage_display(self.user_config.auth.backend)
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
            load_error_to_action(err, env, generation, channel_id, None)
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
            match run(api).await {
                Ok(()) => {}
                Err(err) => {
                    if let Some(action) = unauthorized_action(&err, &env_display, generation) {
                        send_action(&tx, action).await;
                    } else {
                        tracing::warn!(error = %err.message, "{context}");
                    }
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
