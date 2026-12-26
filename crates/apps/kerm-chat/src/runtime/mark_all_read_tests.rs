//! Loopback runtime tests for `PostEffect::MarkAllRead` concurrency and error counting.

use std::{
    net::TcpListener as StdListener,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use kerm_chat_api::{Subdomain, Url};
use tokio::{net::TcpListener, sync::mpsc, time::timeout};
use uuid::Uuid;

use super::{
    draft_tests::Request,
    mark_all_read_task::spawn_mark_all_read,
    tests::{make_api, test_runtime_context},
};
use crate::action::{Action, PostAction, params::MarkAllReadParams};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const OK_VIEW_RESPONSE: &str = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"status\":\"OK\"}";
const ERR_500_RESPONSE: &str = "HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: 27\r\nConnection: close\r\n\r\n{\"message\":\"server failed\"}";

struct MockServer {
    url: Url,
    total_hits: Arc<AtomicUsize>,
    max_in_flight: Arc<AtomicUsize>,
}

fn spawn_mark_all_server(
    fail_on_request: Option<usize>,
    delay: Duration,
) -> std::io::Result<MockServer> {
    let std_listener = StdListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let addr = std_listener.local_addr()?;
    let listener = TcpListener::from_std(std_listener)?;
    let total_hits = Arc::new(AtomicUsize::new(0));
    let in_flight = Arc::new(AtomicUsize::new(0));
    let max_in_flight = Arc::new(AtomicUsize::new(0));

    let hits_bg = Arc::clone(&total_hits);
    let in_flight_bg = Arc::clone(&in_flight);
    let max_bg = Arc::clone(&max_in_flight);

    tokio::spawn(async move {
        while let Ok(req) = Request::read(&listener).await {
            let hit_idx = hits_bg.fetch_add(1, Ordering::SeqCst);
            let cur = in_flight_bg.fetch_add(1, Ordering::SeqCst) + 1;
            max_bg.fetch_max(cur, Ordering::SeqCst);

            let in_flight_task = Arc::clone(&in_flight_bg);
            tokio::spawn(async move {
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
                let raw = if fail_on_request == Some(hit_idx) {
                    ERR_500_RESPONSE
                } else {
                    OK_VIEW_RESPONSE
                };
                in_flight_task.fetch_sub(1, Ordering::SeqCst);
                drop(req.write_raw_response(raw.as_bytes()).await);
            });
        }
    });

    let url = Url::parse(&format!("http://{addr}")).map_err(std::io::Error::other)?;
    Ok(MockServer {
        url,
        total_hits,
        max_in_flight,
    })
}

async fn run_mark_all_case(
    fail_on_request: Option<usize>,
    delay: Duration,
    generation: u64,
    channel_ids: Vec<Uuid>,
) -> TestResult<(usize, usize, usize)> {
    let server = spawn_mark_all_server(fail_on_request, delay)?;
    let api = make_api(server.url)?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, ctx) = test_runtime_context(api, tx)?;

    spawn_mark_all_read(
        &ctx,
        MarkAllReadParams {
            generation,
            subdomain: Subdomain::parse("acme")?,
            team_id: Uuid::from_u128(1),
            channel_ids,
            include_threads: true,
        },
    );

    let action = timeout(Duration::from_secs(5), rx.recv())
        .await?
        .ok_or("missing MarkAllReadCompleted action")?;
    let Action::Post(PostAction::MarkAllReadCompleted {
        generation: got_gen,
        failed_count,
    }) = action
    else {
        return Err(format!("unexpected action: {action:?}").into());
    };
    assert_eq!(got_gen, generation);
    Ok((
        failed_count,
        server.total_hits.load(Ordering::SeqCst),
        server.max_in_flight.load(Ordering::SeqCst),
    ))
}

#[tokio::test]
async fn mark_all_read_bounds_concurrency_to_four_and_marks_threads() -> TestResult {
    let channel_ids: Vec<Uuid> = (10..18).map(Uuid::from_u128).collect();
    let (failed, hits, max_in_flight) =
        run_mark_all_case(None, Duration::from_millis(25), 7, channel_ids).await?;
    assert_eq!(failed, 0);
    assert_eq!(hits, 9);
    assert!(
        max_in_flight <= 4,
        "expected concurrency <= 4, got {max_in_flight}"
    );
    Ok(())
}

#[tokio::test]
async fn mark_all_read_counts_partial_failures() -> TestResult {
    let channel_ids = vec![
        Uuid::from_u128(10),
        Uuid::from_u128(11),
        Uuid::from_u128(12),
    ];
    let (failed, hits, _) = run_mark_all_case(Some(1), Duration::ZERO, 9, channel_ids).await?;
    assert_eq!(failed, 1);
    assert_eq!(hits, 4);
    Ok(())
}
