//! Concurrency primitives for coalesced refreshes, debounced batching, and per-key serialized async write queues.

mod batch;

use std::{
    collections::HashMap,
    hash::Hash,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use tokio::{sync::watch, task::JoinHandle};
use tracing::warn;

pub use self::batch::DebouncedBatcher;

#[derive(Debug)]
struct CoalescerState<T> {
    in_flight: bool,
    pending: Option<T>,
}

/// Coalesces rapid refresh requests to at most 1 in-flight + 1 trailing fetch.
#[derive(Debug)]
pub struct RefreshCoalescer<T>(Arc<Mutex<CoalescerState<T>>>);

impl<T> Clone for RefreshCoalescer<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> Default for RefreshCoalescer<T> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(CoalescerState {
            in_flight: false,
            pending: None,
        })))
    }
}

pub(super) fn lock_recovering<'a, T>(mutex: &'a Mutex<T>, label: &str) -> MutexGuard<'a, T> {
    mutex
        .lock()
        .inspect_err(|_| warn!(label, "sync primitive mutex poisoned; recovering"))
        .unwrap_or_else(PoisonError::into_inner)
}

impl<T> RefreshCoalescer<T> {
    fn lock_state(&self) -> MutexGuard<'_, CoalescerState<T>> {
        lock_recovering(&self.0, "refresh coalescer")
    }

    /// Starts `params` immediately if idle, or replaces any queued trailing job and returns `None`.
    pub fn try_start_or_queue(&self, params: T) -> Option<T> {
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

    /// Takes the next queued trailing job if present, or marks the coalescer idle.
    #[must_use]
    pub fn take_pending_or_finish(&self) -> Option<T> {
        let mut guard = self.lock_state();
        let next = guard.pending.take();
        if next.is_none() {
            guard.in_flight = false;
        }
        next
    }

    /// Drops any queued trailing job without altering the in-flight flag.
    pub fn clear_pending(&self) {
        self.lock_state().pending = None;
    }

    fn clear_pending_and_finish(&self) {
        let mut guard = self.lock_state();
        guard.pending = None;
        guard.in_flight = false;
    }

    /// Spawns a coalesced worker for `initial`, draining at most one trailing pending job.
    ///
    /// Returning `true` from `run_once` cancels any queued pending job and stops draining
    /// (for example after an authentication failure).
    pub fn spawn_coalesced<F, Fut>(&self, initial: T, mut run_once: F)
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

#[derive(Debug)]
struct QueuedWrite {
    handle: JoinHandle<()>,
    finished: watch::Receiver<()>,
}

/// Snapshot of in-flight writes captured by [`SerializedWriteQueue`] for read-after-write ordering.
#[derive(Debug)]
pub struct WriteBarrier<M = ()>(Vec<(M, watch::Receiver<()>)>);

impl<M> Default for WriteBarrier<M> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl WriteBarrier<()> {
    /// Awaits completion of every write captured in this barrier (including failed writes).
    pub async fn wait(self) {
        for ((), mut done) in self.0 {
            // The sender closes when the HTTP write finishes, including on failure.
            drop(done.changed().await);
        }
    }
}

impl<M> WriteBarrier<M> {
    /// Awaits completion of every captured write whose metadata satisfies `predicate`.
    pub async fn wait_where(self, mut predicate: impl FnMut(&M) -> bool) {
        for (meta, mut done) in self.0 {
            if predicate(&meta) {
                // The sender closes when the HTTP write finishes, including on failure.
                drop(done.changed().await);
            }
        }
    }
}

/// Per-key serialized async write queue with barrier snapshots and bounded shutdown drain.
///
/// Each write for the same key waits for the preceding write's I/O phase to complete before
/// starting, while post-write completion callbacks (`on_complete`) run after releasing the barrier
/// so UI/channel forwarding never blocks subsequent writes.
#[derive(Debug)]
pub struct SerializedWriteQueue<K> {
    tasks: HashMap<K, QueuedWrite>,
}

impl<K> Default for SerializedWriteQueue<K> {
    fn default() -> Self {
        Self {
            tasks: HashMap::new(),
        }
    }
}

impl<K> SerializedWriteQueue<K> {
    /// Creates an empty [`SerializedWriteQueue`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Captures a barrier for all currently unfinished writes whose key satisfies `predicate`.
    #[must_use]
    pub fn barrier_matching(&self, mut predicate: impl FnMut(&K) -> bool) -> WriteBarrier<()> {
        WriteBarrier(
            self.tasks
                .iter()
                .filter(|(key, task)| !task.handle.is_finished() && predicate(key))
                .map(|(_, task)| ((), task.finished.clone()))
                .collect(),
        )
    }

    /// Captures a barrier for all currently unfinished writes, tagging each entry with `map_key`.
    #[must_use]
    pub fn barrier_with<M>(&self, mut map_key: impl FnMut(&K) -> M) -> WriteBarrier<M> {
        WriteBarrier(
            self.tasks
                .iter()
                .filter(|(_, task)| !task.handle.is_finished())
                .map(|(key, task)| (map_key(key), task.finished.clone()))
                .collect(),
        )
    }

    /// Drains all tracked tasks up to `timeout`, returning `true` if all tasks finished in time.
    pub async fn drain_with_timeout(&mut self, timeout: Duration) -> bool {
        let handles = std::mem::take(&mut self.tasks);
        if handles.is_empty() {
            return true;
        }
        let drain = async {
            for task in handles.into_values() {
                if let Err(err) = task.handle.await {
                    warn!(error = %err, "serialized write task failed during shutdown");
                }
            }
        };
        tokio::time::timeout(timeout, drain).await.is_ok()
    }
}

impl<K: Eq + Hash> SerializedWriteQueue<K> {
    /// Enqueues an async `write` serialized per `key`, running `on_complete` after releasing
    /// the write barrier for subsequent writes on `key`.
    pub fn spawn<T, WFut, C, CFut>(&mut self, key: K, write: WFut, on_complete: C)
    where
        T: Send + 'static,
        WFut: Future<Output = T> + Send + 'static,
        C: FnOnce(T) -> CFut + Send + 'static,
        CFut: Future<Output = ()> + Send,
    {
        self.tasks.retain(|_, task| !task.handle.is_finished());
        let previous = self.tasks.get(&key).map(|task| task.finished.clone());
        let (done_tx, finished) = watch::channel(());
        let handle = tokio::spawn(async move {
            if let Some(mut previous) = previous {
                drop(previous.changed().await);
            }
            let output = write.await;
            drop(done_tx);
            on_complete(output).await;
        });
        self.tasks.insert(key, QueuedWrite { handle, finished });
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };

    use tokio::{
        sync::{Notify, mpsc},
        time::timeout,
    };

    use super::{RefreshCoalescer, SerializedWriteQueue};

    #[test]
    fn refresh_coalescer_queues_latest_pending_and_releases_when_drained() {
        let coalescer = RefreshCoalescer::default();
        assert_eq!(coalescer.try_start_or_queue(1_u32), Some(1));
        assert_eq!(coalescer.try_start_or_queue(2), None);
        assert_eq!(coalescer.try_start_or_queue(3), None);
        assert_eq!(coalescer.take_pending_or_finish(), Some(3));
        assert_eq!(coalescer.take_pending_or_finish(), None);
        assert_eq!(coalescer.try_start_or_queue(4), Some(4));
    }

    #[tokio::test]
    async fn serialized_write_queue_preserves_order_and_barrier_waits()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut queue = SerializedWriteQueue::<&'static str>::new();
        let release_first = Arc::new(Notify::new());
        let order = Arc::new(Mutex::new(Vec::new()));
        let (started_tx, mut started_rx) = mpsc::channel(2);

        queue.spawn(
            "k1",
            {
                let release = Arc::clone(&release_first);
                let order = Arc::clone(&order);
                async move {
                    assert!(started_tx.send(()).await.is_ok());
                    release.notified().await;
                    if let Ok(mut log) = order.lock() {
                        log.push(1_u8);
                    }
                }
            },
            |()| async {},
        );
        queue.spawn(
            "k1",
            {
                let order = Arc::clone(&order);
                async move {
                    if let Ok(mut log) = order.lock() {
                        log.push(2_u8);
                    }
                }
            },
            |()| async {},
        );

        let barrier = queue.barrier_matching(|key| *key == "k1");
        assert_eq!(
            timeout(Duration::from_secs(2), started_rx.recv()).await?,
            Some(())
        );
        release_first.notify_one();
        timeout(Duration::from_secs(2), barrier.wait()).await?;

        assert!(queue.drain_with_timeout(Duration::from_secs(2)).await);
        assert_eq!(order.lock().map_or_default(|g| g.clone()), vec![1, 2]);
        Ok(())
    }
}
