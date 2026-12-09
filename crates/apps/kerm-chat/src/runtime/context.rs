//! Runtime execution context, realtime task handles, and request coalescing guards.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use kerm_chat_api::ChatClient;
use kerm_chat_rt::RealtimeCommand;
use tokio::{sync::mpsc, task::JoinHandle};

use super::api_tasks::{PostLoadParams, RefreshChannelsJob, RefreshStatusesParams};
use crate::{
    action::Action,
    config::{ConfigStore, UserConfig},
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
        guard.pending.take().map_or_else(
            || {
                guard.in_flight = false;
                None
            },
            Some,
        )
    }

    pub(super) fn clear_pending(&self) {
        self.lock_state().pending = None;
    }
}

pub(super) struct RuntimeContext {
    pub(super) api: Option<ChatClient>,
    pub(super) external_http: Option<reqwest::Client>,
    pub(super) store: ConfigStore,
    pub(super) user_config: UserConfig,
    pub(super) tx: mpsc::Sender<Action>,
    pub(super) realtime: Option<RealtimeHandle>,
    pub(super) realtime_cmd_tx: Option<mpsc::Sender<RealtimeCommand>>,
    pub(super) channels_refresh: RefreshCoalescer<RefreshChannelsJob>,
    pub(super) statuses_refresh: RefreshCoalescer<RefreshStatusesParams>,
    pub(super) posts_refresh: RefreshCoalescer<PostLoadParams>,
}

impl RuntimeContext {
    pub(super) fn new(
        api: Option<ChatClient>,
        store: ConfigStore,
        user_config: UserConfig,
        tx: mpsc::Sender<Action>,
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
            tx,
            realtime: None,
            realtime_cmd_tx: None,
            channels_refresh: RefreshCoalescer::default(),
            statuses_refresh: RefreshCoalescer::default(),
            posts_refresh: RefreshCoalescer::default(),
        }
    }

    pub(super) fn reset_in_flight_guards(&mut self) {
        self.channels_refresh = RefreshCoalescer::default();
        self.statuses_refresh = RefreshCoalescer::default();
        self.posts_refresh = RefreshCoalescer::default();
    }
}
