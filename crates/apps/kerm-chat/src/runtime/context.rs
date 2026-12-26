//! Runtime execution context, realtime task handles, and request coalescing guards.

mod realtime_handle;
mod tick_timer;

use std::{collections::HashSet, sync::Arc};

use kerm_chat_api::ChatClient;
use kerm_chat_core::{
    config::{ConfigStore, UserConfig},
    loader::{ExternalImageClient, LoadError},
    sync::{DebouncedBatcher, RefreshCoalescer, SerializedWriteQueue},
};
use kerm_tui::{NotifyCapabilities, ProgressGuard, ProgressTracker, TuiPreferences};
use tokio::{sync::mpsc, task::JoinHandle};
use uuid::Uuid;

pub(super) use self::{realtime_handle::RealtimeHandle, tick_timer::UiTickTimer};
use super::{
    EndpointOverrides,
    api_tasks::{RefreshChannelsJob, RefreshStatusesParams},
    category_tasks::CategoryTaskKey,
    draft_tasks::DraftTaskKey,
    load_error_to_action,
    pin_tasks::PinTaskKey,
    refresh_tasks::{
        DraftsRefreshParams, MAX_USER_REFRESH_BATCH, USER_REFRESH_DEBOUNCE, WorkspaceRefreshParams,
    },
    search_tasks::BookmarkTaskKey,
    send_action, unauthorized_action,
};
use crate::action::{
    Action, WorkspaceAction,
    params::{PostLoadParams, ThreadLoadParams, ThreadsListLoadParams},
};

pub(super) struct RuntimeContext {
    pub(super) api: Option<ChatClient>,
    pub(super) endpoints: EndpointOverrides,
    pub(super) external_http: Option<ExternalImageClient>,
    pub(super) store: ConfigStore,
    pub(super) user_config: UserConfig,
    pub(super) tui_prefs: TuiPreferences,
    pub(super) notify_caps: NotifyCapabilities,
    pub(super) progress: ProgressTracker,
    pub(super) tx: mpsc::Sender<Action>,
    pub(super) realtime: Option<RealtimeHandle>,
    pub(super) channels_refresh: RefreshCoalescer<RefreshChannelsJob>,
    pub(super) statuses_refresh: RefreshCoalescer<RefreshStatusesParams>,
    pub(super) users_refresh: DebouncedBatcher<WorkspaceRefreshParams, Uuid>,
    pub(super) me_refresh: RefreshCoalescer<WorkspaceRefreshParams>,
    pub(super) custom_emojis_refresh: RefreshCoalescer<WorkspaceRefreshParams>,
    pub(super) drafts_refresh: RefreshCoalescer<DraftsRefreshParams>,
    pub(super) servers_refresh: RefreshCoalescer<u64>,
    pub(super) conferences_refresh: RefreshCoalescer<WorkspaceRefreshParams>,
    pub(super) posts_refresh: RefreshCoalescer<PostLoadParams>,
    pub(super) thread_refresh: RefreshCoalescer<ThreadLoadParams>,
    pub(super) threads_list_refresh: RefreshCoalescer<ThreadsListLoadParams>,
    pub(super) draft_tasks: SerializedWriteQueue<DraftTaskKey>,
    pub(super) bookmark_tasks: SerializedWriteQueue<BookmarkTaskKey>,
    pub(super) pin_tasks: SerializedWriteQueue<PinTaskKey>,
    pub(super) category_tasks: SerializedWriteQueue<CategoryTaskKey>,
    pub(super) mention_search_task: Option<JoinHandle<()>>,
    pub(super) browse_channels_task: Option<JoinHandle<()>>,
    pub(super) switcher_channels_task: Option<JoinHandle<()>>,
    #[cfg(test)]
    pub(super) fake_io: bool,
}

impl RuntimeContext {
    pub(super) fn new(
        (api, endpoints): (Option<ChatClient>, EndpointOverrides),
        store: ConfigStore,
        (user_config, tui_prefs): (UserConfig, TuiPreferences),
        tx: mpsc::Sender<Action>,
        notify_caps: NotifyCapabilities,
    ) -> Self {
        let external_http =
            ExternalImageClient::new(concat!("kerm-chat/", env!("CARGO_PKG_VERSION")))
                .inspect_err(|err| {
                    tracing::warn!(
                        error = %err,
                        "failed to build external HTTP client; external image previews disabled"
                    );
                })
                .ok();
        Self {
            api,
            endpoints,
            external_http,
            store,
            user_config,
            tui_prefs,
            notify_caps,
            progress: if cfg!(test) {
                ProgressTracker::disabled()
            } else {
                ProgressTracker::new(notify_caps.in_tmux)
            },
            tx,
            realtime: None,
            channels_refresh: RefreshCoalescer::default(),
            statuses_refresh: RefreshCoalescer::default(),
            users_refresh: DebouncedBatcher::new(USER_REFRESH_DEBOUNCE, MAX_USER_REFRESH_BATCH),
            me_refresh: RefreshCoalescer::default(),
            custom_emojis_refresh: RefreshCoalescer::default(),
            drafts_refresh: RefreshCoalescer::default(),
            servers_refresh: RefreshCoalescer::default(),
            conferences_refresh: RefreshCoalescer::default(),
            posts_refresh: RefreshCoalescer::default(),
            thread_refresh: RefreshCoalescer::default(),
            threads_list_refresh: RefreshCoalescer::default(),
            draft_tasks: SerializedWriteQueue::new(),
            bookmark_tasks: SerializedWriteQueue::new(),
            pin_tasks: SerializedWriteQueue::new(),
            category_tasks: SerializedWriteQueue::new(),
            mention_search_task: None,
            browse_channels_task: None,
            switcher_channels_task: None,
            #[cfg(test)]
            fake_io: true,
        }
    }

    pub(super) fn reset_in_flight_guards(&mut self) {
        self.channels_refresh = RefreshCoalescer::default();
        self.statuses_refresh = RefreshCoalescer::default();
        self.users_refresh.clear_pending();
        self.users_refresh = DebouncedBatcher::new(USER_REFRESH_DEBOUNCE, MAX_USER_REFRESH_BATCH);
        self.me_refresh = RefreshCoalescer::default();
        self.custom_emojis_refresh = RefreshCoalescer::default();
        self.drafts_refresh = RefreshCoalescer::default();
        self.servers_refresh = RefreshCoalescer::default();
        self.conferences_refresh = RefreshCoalescer::default();
        self.posts_refresh = RefreshCoalescer::default();
        self.thread_refresh = RefreshCoalescer::default();
        self.threads_list_refresh = RefreshCoalescer::default();
        if let Some(handle) = self.mention_search_task.take() {
            handle.abort();
        }
        if let Some(handle) = self.browse_channels_task.take() {
            handle.abort();
        }
        if let Some(handle) = self.switcher_channels_task.take() {
            handle.abort();
        }
    }

    pub(super) async fn shutdown_realtime(&mut self) {
        if let Some(rt) = self.realtime.take() {
            rt.shutdown().await;
        }
    }

    pub(super) fn env_display(&self) -> String {
        self.store.env_path().display().to_string()
    }

    pub(super) fn begin_progress(&self) -> ProgressGuard {
        self.progress.begin_indeterminate()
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

    /// Spawns a fetch task that shares `known_users`, either coalesced through `coalescer` or
    /// immediately (optionally clearing any pending trailing refresh).
    pub(super) fn spawn_fetch<T, F, Fut>(
        &self,
        coalescer: &RefreshCoalescer<T>,
        mode: CoalesceMode,
        (params, known_users): (T, &HashSet<Uuid>),
        mut fetch: F,
    ) where
        T: Send + 'static,
        F: FnMut(ChatClient, T, Arc<HashSet<Uuid>>, String) -> Fut + Send + 'static,
        Fut: Future<Output = Action> + Send,
    {
        let known = Arc::new(known_users.clone());
        match mode {
            CoalesceMode::Coalesce => {
                self.spawn_coalesced_api_action(
                    coalescer,
                    params,
                    move |api, env_display, next_params| {
                        let fut = fetch(api, next_params, Arc::clone(&known), env_display);
                        async move { Some(fut.await) }
                    },
                );
            }
            CoalesceMode::ImmediateClearPending => {
                coalescer.clear_pending();
                self.spawn_api_action(move |api, env_display| {
                    let fut = fetch(api, params, known, env_display);
                    async move { Some(fut.await) }
                });
            }
            CoalesceMode::Immediate => {
                self.spawn_api_action(move |api, env_display| {
                    let fut = fetch(api, params, known, env_display);
                    async move { Some(fut.await) }
                });
            }
        }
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

/// Coalescing policy for [`RuntimeContext::spawn_fetch`].
#[derive(Clone, Copy)]
pub(super) enum CoalesceMode {
    /// Route through the [`RefreshCoalescer`] (at most 1 in-flight + 1 trailing).
    Coalesce,
    /// Run immediately and drop any queued trailing refresh.
    ImmediateClearPending,
    /// Run immediately without touching queued refreshes (e.g. pagination).
    Immediate,
}

impl CoalesceMode {
    pub(super) const fn for_paged(coalesce: bool, is_paged: bool) -> Self {
        match (coalesce, is_paged) {
            (true, false) => Self::Coalesce,
            (false, false) => Self::ImmediateClearPending,
            (_, true) => Self::Immediate,
        }
    }
}
