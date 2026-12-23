//! Debounced, deduplicating item-batch coalescer for bulk API lookups (e.g. `POST /api/v4/users/ids`).

use std::{
    collections::{HashSet, VecDeque},
    hash::Hash,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use super::lock_recovering;

#[derive(Debug)]
struct BatcherState<M, I> {
    in_flight: bool,
    meta: Option<M>,
    pending_order: VecDeque<I>,
    pending_set: HashSet<I>,
}

impl<M, I> BatcherState<M, I> {
    fn clear_pending(&mut self) {
        self.meta = None;
        self.pending_order.clear();
        self.pending_set.clear();
    }
}

#[derive(Debug)]
struct BatcherInner<M, I> {
    state: Mutex<BatcherState<M, I>>,
    debounce: Duration,
    max_batch_size: usize,
}

/// Coalesces rapid item-list refresh requests into deduplicated, debounced batches.
///
/// At most one worker task runs at a time:
/// - When idle, the first non-empty enqueue starts a worker that waits `debounce` before draining
///   up to `max_batch_size` unique items in insertion order and invoking `run_batch`.
/// - Additional items enqueued during the debounce window merge and deduplicate into the pending
///   batch.
/// - Items enqueued while `run_batch` is in flight (or overflow beyond `max_batch_size`) are
///   drained immediately once the in-flight batch completes.
/// - Returning `true` from `run_batch` cancels any queued items and stops draining (for example
///   after an authentication failure).
#[derive(Debug)]
pub struct DebouncedBatcher<M, I>(Arc<BatcherInner<M, I>>);

impl<M, I> Clone for DebouncedBatcher<M, I> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<M, I> DebouncedBatcher<M, I> {
    /// Creates a new [`DebouncedBatcher`] with the given debounce window and per-batch cap.
    ///
    /// `max_batch_size` is clamped to at least `1`.
    #[must_use]
    pub fn new(debounce: Duration, max_batch_size: usize) -> Self {
        Self(Arc::new(BatcherInner {
            state: Mutex::new(BatcherState {
                in_flight: false,
                meta: None,
                pending_order: VecDeque::new(),
                pending_set: HashSet::new(),
            }),
            debounce,
            max_batch_size: max_batch_size.max(1),
        }))
    }

    fn lock_state(&self) -> MutexGuard<'_, BatcherState<M, I>> {
        lock_recovering(&self.0.state, "debounced batcher")
    }

    /// Returns the configured debounce window before draining the first batch.
    #[must_use]
    pub fn debounce(&self) -> Duration {
        self.0.debounce
    }

    /// Drops any queued pending items without altering the in-flight flag.
    pub fn clear_pending(&self) {
        self.lock_state().clear_pending();
    }

    /// Drops any queued pending items and marks the batcher idle.
    pub fn clear_pending_and_finish(&self) {
        let mut guard = self.lock_state();
        guard.clear_pending();
        guard.in_flight = false;
    }
}

impl<M, I> DebouncedBatcher<M, I>
where
    M: PartialEq + Clone + Send + 'static,
    I: Eq + Hash + Clone + Send + 'static,
{
    /// Enqueues `items` for `meta`, deduplicating in insertion order.
    ///
    /// Returns `true` when the caller transitioned the batcher from idle to in-flight and is now
    /// responsible for waiting [`Self::debounce`] and draining via
    /// [`Self::take_next_batch_or_finish`].
    pub fn enqueue(&self, meta: M, items: impl IntoIterator<Item = I>) -> bool {
        let mut iter = items.into_iter().peekable();
        if iter.peek().is_none() {
            return false;
        }
        let mut guard = self.lock_state();
        if guard.meta.as_ref() != Some(&meta) {
            guard.clear_pending();
            guard.meta = Some(meta);
        }
        for item in iter {
            if guard.pending_set.insert(item.clone()) {
                guard.pending_order.push_back(item);
            }
        }
        if guard.in_flight {
            false
        } else {
            guard.in_flight = true;
            true
        }
    }

    /// Drains up to `max_batch_size` pending items, or marks the batcher idle and returns `None`.
    #[must_use]
    pub fn take_next_batch_or_finish(&self) -> Option<(M, Vec<I>)> {
        let mut guard = self.lock_state();
        if guard.pending_order.is_empty() {
            guard.meta = None;
            guard.in_flight = false;
            return None;
        }
        let Some(meta) = guard.meta.clone() else {
            guard.clear_pending();
            guard.in_flight = false;
            return None;
        };
        let count = guard.pending_order.len().min(self.0.max_batch_size);
        let batch: Vec<I> = guard.pending_order.drain(..count).collect();
        for item in &batch {
            guard.pending_set.remove(item);
        }
        if guard.pending_order.is_empty() {
            guard.meta = None;
        }
        drop(guard);
        Some((meta, batch))
    }

    /// Enqueues `items` for `meta` and spawns a debounced batch worker if idle.
    ///
    /// If `meta` differs from currently queued pending items, stale pending items from the old
    /// metadata are replaced so batches never mix contexts (e.g. across workspace generations).
    /// Returning `true` from `run_batch` cancels any queued items and stops draining.
    pub fn enqueue_and_spawn<F, Fut>(
        &self,
        meta: M,
        items: impl IntoIterator<Item = I>,
        mut run_batch: F,
    ) where
        F: FnMut(M, Vec<I>) -> Fut + Send + 'static,
        Fut: Future<Output = bool> + Send,
    {
        if !self.enqueue(meta, items) {
            return;
        }
        let batcher = self.clone();
        tokio::spawn(async move {
            if !batcher.0.debounce.is_zero() {
                tokio::time::sleep(batcher.0.debounce).await;
            }
            while let Some((next_meta, batch)) = batcher.take_next_batch_or_finish() {
                if run_batch(next_meta, batch).await {
                    batcher.clear_pending_and_finish();
                    break;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use tokio::sync::{Notify, mpsc};
    use uuid::Uuid;

    use super::DebouncedBatcher;

    #[tokio::test(start_paused = true)]
    async fn debounces_and_deduplicates_burst_into_single_batch()
    -> Result<(), Box<dyn std::error::Error>> {
        let debounce = Duration::from_millis(50);
        let batcher = DebouncedBatcher::<u64, Uuid>::new(debounce, 100);
        let (tx, mut rx) = mpsc::channel(4);

        let ids: Vec<Uuid> = (1..=20_u128).map(Uuid::from_u128).collect();
        for &id in ids.iter().chain(ids.iter().take(5)) {
            let tx = tx.clone();
            batcher.enqueue_and_spawn(1, [id], move |meta, batch| {
                let tx = tx.clone();
                async move {
                    assert!(tx.send((meta, batch)).await.is_ok());
                    false
                }
            });
        }

        // Before debounce expires, no batch should have been dispatched.
        tokio::time::advance(Duration::from_millis(40)).await;
        tokio::task::yield_now().await;
        assert!(rx.try_recv().is_err());

        // Advancing past debounce flushes all 20 unique UUIDs in one batch.
        tokio::time::advance(Duration::from_millis(10)).await;
        let (meta, batch) = rx.recv().await.ok_or("expected batch")?;
        assert_eq!(meta, 1);
        assert_eq!(batch, ids);
        assert!(rx.try_recv().is_err());
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn drains_in_flight_additions_immediately_and_chunks_by_max_batch_size()
    -> Result<(), Box<dyn std::error::Error>> {
        let debounce = Duration::from_millis(50);
        let batcher = DebouncedBatcher::<u64, u32>::new(debounce, 3);
        let (started_tx, mut started_rx) = mpsc::channel(4);
        let release = Arc::new(Notify::new());
        let (done_tx, mut done_rx) = mpsc::channel(8);

        let enqueue = |items: Vec<u32>| {
            let started_tx = started_tx.clone();
            let release = Arc::clone(&release);
            let done_tx = done_tx.clone();
            batcher.enqueue_and_spawn(7, items, move |meta, batch| {
                let started_tx = started_tx.clone();
                let release = Arc::clone(&release);
                let done_tx = done_tx.clone();
                async move {
                    assert!(started_tx.send(batch.len()).await.is_ok());
                    release.notified().await;
                    assert!(done_tx.send((meta, batch)).await.is_ok());
                    false
                }
            });
        };

        enqueue(vec![1, 2, 3, 4, 5]);
        tokio::time::advance(debounce).await;
        assert_eq!(started_rx.recv().await, Some(3));

        // Enqueue duplicates + new item while batch 1 is in flight.
        enqueue(vec![4, 6]);
        release.notify_one();
        assert_eq!(done_rx.recv().await, Some((7, vec![1, 2, 3])));

        // Batch 2 drains immediately without advancing time again.
        assert_eq!(started_rx.recv().await, Some(3));
        release.notify_one();
        assert_eq!(done_rx.recv().await, Some((7, vec![4, 5, 6])));
        assert!(done_rx.try_recv().is_err());
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn auth_failure_cancels_queued_batches_and_meta_change_replaces_stale_items()
    -> Result<(), Box<dyn std::error::Error>> {
        let debounce = Duration::from_millis(25);
        let batcher = DebouncedBatcher::<u64, u32>::new(debounce, 2);
        let (tx, mut rx) = mpsc::channel(4);

        // Stale meta 1 items replaced by meta 2 before debounce fires.
        batcher.enqueue_and_spawn(1, [10, 11], {
            let tx = tx.clone();
            move |meta, batch| {
                let tx = tx.clone();
                async move {
                    assert!(tx.send((meta, batch)).await.is_ok());
                    true
                }
            }
        });
        batcher.enqueue_and_spawn(2, [20, 21, 22, 23], {
            let tx = tx.clone();
            move |meta, batch| {
                let tx = tx.clone();
                async move {
                    assert!(tx.send((meta, batch)).await.is_ok());
                    true
                }
            }
        });

        tokio::time::advance(debounce).await;
        // First chunk of meta 2 returns `true` (stop), cancelling `[22, 23]`.
        assert_eq!(rx.recv().await, Some((2, vec![20, 21])));
        tokio::task::yield_now().await;
        assert!(rx.try_recv().is_err());
        Ok(())
    }

    #[test]
    fn manual_enqueue_drain_debounce_and_clear_lifecycle() {
        let debounce = Duration::from_millis(75);
        let batcher = DebouncedBatcher::<u64, u32>::new(debounce, 2);
        assert_eq!(batcher.debounce(), debounce);

        // Empty enqueue does not transition to in-flight.
        assert!(!batcher.enqueue(1, std::iter::empty()));
        assert_eq!(batcher.take_next_batch_or_finish(), None);

        // First non-empty enqueue transitions to in-flight; subsequent enqueues return false.
        assert!(batcher.enqueue(1, [10, 20, 10, 30]));
        assert!(!batcher.enqueue(1, [30, 40]));

        assert_eq!(batcher.take_next_batch_or_finish(), Some((1, vec![10, 20])));
        batcher.clear_pending_and_finish();
        assert_eq!(batcher.take_next_batch_or_finish(), None);

        // After finishing, the next enqueue transitions to in-flight again.
        assert!(batcher.enqueue(2, [99]));
        assert_eq!(batcher.take_next_batch_or_finish(), Some((2, vec![99])));
        assert_eq!(batcher.take_next_batch_or_finish(), None);
    }
}
