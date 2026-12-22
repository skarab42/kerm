use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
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

#[tokio::test(start_paused = true)]
async fn refresh_coalescer_spawn_coalesced_early_stop_drops_pending_and_resets_idle()
-> Result<(), Box<dyn std::error::Error>> {
    let coalescer = RefreshCoalescer::<u32>::default();
    let release = Arc::new(Notify::new());
    let executed = Arc::new(Mutex::new(Vec::new()));
    let (started_tx, mut started_rx) = mpsc::channel::<u32>(4);

    coalescer.spawn_coalesced(1, {
        let release = Arc::clone(&release);
        let executed = Arc::clone(&executed);
        move |job| {
            let release = Arc::clone(&release);
            let executed = Arc::clone(&executed);
            let started_tx = started_tx.clone();
            async move {
                if let Ok(mut log) = executed.lock() {
                    log.push(job);
                }
                assert!(started_tx.send(job).await.is_ok());
                release.notified().await;
                true
            }
        }
    });

    assert_eq!(
        timeout(Duration::from_secs(2), started_rx.recv()).await?,
        Some(1)
    );
    // Queue a trailing job while job 1 is in flight.
    assert_eq!(coalescer.try_start_or_queue(2), None);

    release.notify_one();
    // `started_tx` is dropped only after the spawned worker exits `while` and clears state.
    assert_eq!(
        timeout(Duration::from_secs(2), started_rx.recv()).await?,
        None
    );

    assert_eq!(executed.lock().map_or_default(|g| g.clone()), vec![1]);
    assert_eq!(coalescer.try_start_or_queue(3), Some(3));
    assert_eq!(coalescer.take_pending_or_finish(), None);
    Ok(())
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

#[tokio::test(start_paused = true)]
async fn serialized_write_queue_releases_barrier_and_next_write_before_on_complete_finishes()
-> Result<(), Box<dyn std::error::Error>> {
    let mut queue = SerializedWriteQueue::<&'static str>::new();
    let release_callback = Arc::new(Notify::new());
    let (cb_event_tx, mut cb_event_rx) = mpsc::channel::<bool>(2);
    let (second_write_tx, mut second_write_rx) = mpsc::channel::<u8>(1);

    queue.spawn("k1", async { 1_u8 }, {
        let release_callback = Arc::clone(&release_callback);
        move |_output| async move {
            assert!(cb_event_tx.send(false).await.is_ok());
            release_callback.notified().await;
            assert!(cb_event_tx.send(true).await.is_ok());
        }
    });

    let barrier = queue.barrier_matching(|key| *key == "k1");

    queue.spawn(
        "k1",
        async move {
            assert!(second_write_tx.send(2).await.is_ok());
        },
        |()| async {},
    );

    assert_eq!(
        timeout(Duration::from_secs(2), cb_event_rx.recv()).await?,
        Some(false)
    );
    // Both the barrier and the second write on the same key must proceed while `on_complete` blocks.
    timeout(Duration::from_secs(2), barrier.wait()).await?;
    assert_eq!(
        timeout(Duration::from_secs(2), second_write_rx.recv()).await?,
        Some(2)
    );
    assert!(cb_event_rx.try_recv().is_err());

    release_callback.notify_one();
    assert_eq!(
        timeout(Duration::from_secs(2), cb_event_rx.recv()).await?,
        Some(true)
    );
    assert!(queue.drain_with_timeout(Duration::from_secs(2)).await);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn serialized_write_queue_drain_with_timeout_returns_false_when_write_stalls() {
    let mut queue = SerializedWriteQueue::<&'static str>::new();
    queue.spawn("stalled", std::future::pending::<()>(), |()| async {});

    assert!(!queue.drain_with_timeout(Duration::from_secs(5)).await);
    assert!(queue.drain_with_timeout(Duration::from_secs(1)).await);
}

fn spawn_gated_write(
    queue: &mut SerializedWriteQueue<&'static str>,
    key: &'static str,
) -> (Arc<Notify>, Arc<AtomicBool>) {
    let release = Arc::new(Notify::new());
    let done = Arc::new(AtomicBool::new(false));
    queue.spawn(
        key,
        {
            let release = Arc::clone(&release);
            let done = Arc::clone(&done);
            async move {
                release.notified().await;
                done.store(true, Ordering::SeqCst);
            }
        },
        |()| async {},
    );
    (release, done)
}

#[tokio::test(start_paused = true)]
async fn write_barrier_wait_where_waits_only_for_matching_pending_writes()
-> Result<(), Box<dyn std::error::Error>> {
    let mut queue = SerializedWriteQueue::<&'static str>::new();
    let (release_match, match_done) = spawn_gated_write(&mut queue, "match");
    let (release_other, other_done) = spawn_gated_write(&mut queue, "other");

    let barrier = queue.barrier_with(|key| *key);
    let (unblocked_tx, mut unblocked_rx) = mpsc::channel::<()>(1);
    tokio::spawn(async move {
        barrier.wait_where(|meta| *meta == "match").await;
        assert!(unblocked_tx.send(()).await.is_ok());
    });

    // Must remain blocked while the matching write is still pending.
    assert!(
        timeout(Duration::from_millis(50), unblocked_rx.recv())
            .await
            .is_err()
    );
    assert!(!match_done.load(Ordering::SeqCst));

    // Releasing only the matching write must unblock `wait_where` even while `"other"` is pending.
    release_match.notify_one();
    assert_eq!(
        timeout(Duration::from_secs(2), unblocked_rx.recv()).await?,
        Some(())
    );
    assert!(match_done.load(Ordering::SeqCst));
    assert!(!other_done.load(Ordering::SeqCst));

    release_other.notify_one();
    assert!(queue.drain_with_timeout(Duration::from_secs(2)).await);
    assert!(other_done.load(Ordering::SeqCst));
    Ok(())
}
