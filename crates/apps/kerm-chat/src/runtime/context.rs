//! Runtime execution context, realtime task handles, and request coalescing guards.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use kerm_chat_api::ChatClient;
use kerm_chat_rt::RealtimeCommand;
use tokio::{sync::mpsc, task::JoinHandle};

use super::api_tasks::PostLoadParams;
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

/// RAII flag guard that clears an in-flight atomic coalescing bit when a task completes or aborts.
pub(super) struct InFlightGuard(Arc<AtomicBool>);

impl InFlightGuard {
    pub(super) fn try_acquire(flag: &Arc<AtomicBool>) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(Arc::clone(flag)))
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Default)]
struct PostsRefreshState {
    in_flight: bool,
    pending: Option<PostLoadParams>,
}

/// Coalesces rapid active-channel `LoadChannelPosts` refreshes to at most 1 in-flight + 1 trailing fetch.
#[derive(Clone, Default)]
pub(super) struct PostsRefreshCoalescer(Arc<Mutex<PostsRefreshState>>);

impl PostsRefreshCoalescer {
    pub(super) fn try_start_or_queue(&self, params: PostLoadParams) -> Option<PostLoadParams> {
        let Ok(mut guard) = self.0.lock() else {
            return Some(params);
        };
        if guard.in_flight {
            guard.pending = Some(params);
            None
        } else {
            guard.in_flight = true;
            Some(params)
        }
    }

    pub(super) fn take_pending_or_finish(&self) -> Option<PostLoadParams> {
        let Ok(mut guard) = self.0.lock() else {
            return None;
        };
        guard.pending.take().map_or_else(
            || {
                guard.in_flight = false;
                None
            },
            Some,
        )
    }

    pub(super) fn clear_pending(&self) {
        if let Ok(mut guard) = self.0.lock() {
            guard.pending = None;
        }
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
    pub(super) channels_refresh_in_flight: Arc<AtomicBool>,
    pub(super) statuses_refresh_in_flight: Arc<AtomicBool>,
    pub(super) posts_refresh: PostsRefreshCoalescer,
}

impl RuntimeContext {
    pub(super) fn new(
        api: Option<ChatClient>,
        store: ConfigStore,
        user_config: UserConfig,
        tx: mpsc::Sender<Action>,
    ) -> Self {
        let external_http = kerm_core::build_http_client(
            concat!("kerm-chat/", env!("CARGO_PKG_VERSION")),
            Duration::from_secs(15),
        )
        .ok();
        Self {
            api,
            external_http,
            store,
            user_config,
            tx,
            realtime: None,
            realtime_cmd_tx: None,
            channels_refresh_in_flight: Arc::new(AtomicBool::new(false)),
            statuses_refresh_in_flight: Arc::new(AtomicBool::new(false)),
            posts_refresh: PostsRefreshCoalescer::default(),
        }
    }

    pub(super) fn reset_in_flight_guards(&mut self) {
        self.channels_refresh_in_flight = Arc::new(AtomicBool::new(false));
        self.statuses_refresh_in_flight = Arc::new(AtomicBool::new(false));
        self.posts_refresh = PostsRefreshCoalescer::default();
    }
}
