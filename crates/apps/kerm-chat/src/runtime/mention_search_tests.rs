//! Async loopback tests for debounced `@mention` user search runtime tasks.

use std::{
    net::TcpListener as StdTcpListener,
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
    dm_tasks::MENTION_SEARCH_DEBOUNCE,
    draft_tests::Request,
    effects::dispatch_effects,
    tests::{make_api, test_runtime_context},
};
use crate::{
    action::{
        Action, Effect, MentionSearchAction, QueryEffect, params::SearchMentionUsersParams, reduce,
    },
    state::AppState,
};

fn spawn_response_server(
    raw_response: &'static str,
) -> Result<(Url, Arc<AtomicUsize>), std::io::Error> {
    let std_listener = StdTcpListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let addr = std_listener.local_addr()?;
    let listener = TcpListener::from_std(std_listener)?;
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_bg = Arc::clone(&hits);

    tokio::spawn(async move {
        while let Ok(req) = Request::read(&listener).await {
            hits_bg.fetch_add(1, Ordering::SeqCst);
            drop(req.write_raw_response(raw_response.as_bytes()).await);
        }
    });

    let url = Url::parse(&format!("http://{addr}")).map_err(std::io::Error::other)?;
    Ok((url, hits))
}

fn search_effect(generation: u64, query: &str) -> Effect {
    Effect::Query(QueryEffect::SearchMentionUsers(SearchMentionUsersParams {
        generation,
        subdomain: Subdomain::parse("acme")
            .unwrap_or_else(|e| unreachable!("valid subdomain: {e}")),
        team_id: Uuid::from_u128(1),
        query: query.to_owned(),
    }))
}

#[tokio::test(start_paused = true)]
async fn mention_search_debounces_rapid_queries_and_returns_loaded_users()
-> Result<(), Box<dyn std::error::Error>> {
    let body = r#"[{"id":"00000000-0000-0000-0000-000000000042","username":"rdupont","first_name":"René","last_name":"Côté"}]"#;
    let raw = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_boxed_str(),
    );
    let (url, hits) = spawn_response_server(raw)?;
    let api = make_api(url)?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_runtime_context(api, tx)?;
    let (state, _) = crate::test_helpers::ready_general_state();

    // Rapidly supersede "re" -> "ren" -> "rené" before the 250ms debounce fires
    dispatch_effects(None, &mut ctx, &state, vec![search_effect(1, "re")]);
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(30)).await;
    dispatch_effects(None, &mut ctx, &state, vec![search_effect(1, "ren")]);
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(30)).await;
    dispatch_effects(None, &mut ctx, &state, vec![search_effect(1, "rené")]);
    tokio::task::yield_now().await;

    tokio::time::advance(MENTION_SEARCH_DEBOUNCE.saturating_sub(Duration::from_millis(1))).await;
    tokio::task::yield_now().await;
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    tokio::time::advance(Duration::from_millis(1)).await;
    tokio::task::yield_now().await;
    tokio::time::resume();

    let action = timeout(Duration::from_secs(2), rx.recv())
        .await?
        .ok_or("expected MentionUsersLoaded action")?;

    assert_eq!(hits.load(Ordering::SeqCst), 1);
    match action {
        Action::MentionSearch(MentionSearchAction::Loaded {
            generation,
            query,
            users,
        }) => {
            assert_eq!(generation, 1);
            assert_eq!(query, "rené");
            assert_eq!(users.len(), 1);
            assert_eq!(users[0].username, "rdupont");
        }
        other => return Err(format!("unexpected action: {other:?}").into()),
    }
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn cancel_mention_search_aborts_pending_debounce_without_network_call()
-> Result<(), Box<dyn std::error::Error>> {
    let raw = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n[]";
    let (url, hits) = spawn_response_server(raw)?;
    let api = make_api(url)?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_runtime_context(api, tx)?;
    let (state, _) = crate::test_helpers::ready_general_state();

    dispatch_effects(None, &mut ctx, &state, vec![search_effect(1, "al")]);
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(30)).await;
    dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![Effect::Query(QueryEffect::CancelMentionSearch)],
    );

    tokio::time::advance(MENTION_SEARCH_DEBOUNCE + Duration::from_millis(80)).await;
    tokio::task::yield_now().await;
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    assert!(rx.try_recv().is_err());
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn mention_search_server_error_emits_silent_failure_without_banner()
-> Result<(), Box<dyn std::error::Error>> {
    let raw =
        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (url, hits) = spawn_response_server(raw)?;
    let api = make_api(url)?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_runtime_context(api, tx)?;
    let (mut state, _): (AppState, Uuid) = crate::test_helpers::ready_general_state();
    state.mention_search.pending_query = Some("al".to_owned());

    dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![search_effect(state.workspace_generation, "al")],
    );

    tokio::task::yield_now().await;
    tokio::time::advance(MENTION_SEARCH_DEBOUNCE).await;
    tokio::task::yield_now().await;
    tokio::time::resume();

    let action = timeout(Duration::from_secs(2), rx.recv())
        .await?
        .ok_or("expected MentionSearchFailed action")?;

    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert!(matches!(
        &action,
        Action::MentionSearch(MentionSearchAction::Failed { query, .. }) if query == "al"
    ));

    let _ = reduce(&mut state, action);
    assert!(state.banner.is_none());
    assert!(state.mention_search.pending_query.is_none());
    assert!(!state.mention_search.searched_queries.contains("al"));
    Ok(())
}
