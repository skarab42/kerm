//! Loopback tests for scheduled-post runtime tasks and `kerm-chat-core::loader::scheduled`.

use std::{
    net::TcpListener as StdTcpListener,
    sync::{Arc, Mutex},
    time::Duration,
};

use kerm_chat_api::{BearerToken, ChatClient, HostResolver, RetryPolicy, Subdomain, Url};
use kerm_chat_core::attachments::PendingAttachment;
use tokio::{net::TcpListener, sync::mpsc, time::timeout};
use uuid::Uuid;

use super::{
    RuntimeContext,
    draft_tests::Request,
    effects::dispatch_effects,
    scheduled_tasks::{LoadScheduledPostsTask, load_scheduled_posts_action},
};
use crate::{
    action::{
        Action, Effect, PostEffect, ScheduledAction, WorkspaceAction,
        params::{CreateScheduledPostParams, SendScheduledNowParams},
    },
    state::{AppState, ScheduleSource},
};

type ScriptedResponse = (&'static str, String);
type SeenRequests = Arc<Mutex<Vec<(String, String)>>>;

fn spawn_scripted_http_server(
    responses: Vec<ScriptedResponse>,
) -> std::io::Result<(Url, SeenRequests)> {
    let std_listener = StdTcpListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let addr = std_listener.local_addr()?;
    let listener = TcpListener::from_std(std_listener)?;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_bg = Arc::clone(&seen);

    tokio::spawn(async move {
        for (status, body) in responses {
            let Ok(req) = Request::read(&listener).await else {
                break;
            };
            if let Ok(mut guard) = seen_bg.lock() {
                guard.push((
                    req.line.trim_end().to_owned(),
                    String::from_utf8_lossy(&req.body).into_owned(),
                ));
            }
            if req.respond_raw(status, &body).await.is_err() {
                break;
            }
        }
    });

    let url = Url::parse(&format!("http://{addr}")).map_err(std::io::Error::other)?;
    Ok((url, seen))
}

fn test_client(url: Url) -> Result<ChatClient, Box<dyn std::error::Error>> {
    let token = BearerToken::parse("test-token")?;
    Ok(
        ChatClient::with_resolver(&token, HostResolver::with_overrides(url.clone(), url))?
            .with_retry_policy(RetryPolicy::disabled()),
    )
}

fn test_ctx(
    api: ChatClient,
    tx: mpsc::Sender<Action>,
) -> std::io::Result<(tempfile::TempDir, RuntimeContext)> {
    super::tests::test_runtime_context(api, tx)
}

fn create_effect(
    sub: Subdomain,
    ch_id: Uuid,
    user_id: Uuid,
    attachments: Vec<PendingAttachment>,
) -> Effect {
    Effect::Post(PostEffect::CreateScheduledPost(Box::new(
        CreateScheduledPostParams {
            generation: 2,
            subdomain: sub,
            user_id,
            channel_id: ch_id,
            root_id: None,
            message: "Scheduled".into(),
            attachments,
            priority: None,
            scheduled_at: 1_800_000_000_000,
            source: Some(ScheduleSource::ChannelComposer),
        },
    )))
}

#[tokio::test]
async fn load_scheduled_posts_routes_200_500_and_401_correctly()
-> Result<(), Box<dyn std::error::Error>> {
    let (team_id, ch_id, user_id, sched_id) = (
        Uuid::from_u128(10),
        Uuid::from_u128(20),
        Uuid::from_u128(30),
        Uuid::from_u128(40),
    );
    let sub = Subdomain::parse("acme")?;
    let ok_body = serde_json::json!({
        ch_id.to_string(): [{
            "id": sched_id, "user_id": user_id, "channel_id": ch_id,
            "message": "Hello", "scheduled_at": 1_800_000_000_000_u64
        }]
    })
    .to_string();
    let (url, _) = spawn_scripted_http_server(vec![
        ("200 OK", ok_body),
        ("500 Internal Server Error", r#"{"message":"boom"}"#.into()),
        ("401 Unauthorized", r#"{"message":"expired"}"#.into()),
    ])?;
    let api = test_client(url)?;
    let run = |req_id| {
        load_scheduled_posts_action(
            &api,
            ".env",
            LoadScheduledPostsTask {
                generation: 1,
                request_id: req_id,
                subdomain: sub.clone(),
                team_id,
            },
        )
    };

    assert!(matches!(
        run(7).await,
        Some(Action::Scheduled(ScheduledAction::ListLoaded { generation: 1, request_id: 7, ref posts }))
            if posts.len() == 1 && posts[0].id == sched_id
    ));
    assert!(run(8).await.is_none());
    assert!(matches!(
        run(9).await,
        Some(Action::Workspace(WorkspaceAction::AuthFailed {
            generation: 1,
            ..
        }))
    ));
    Ok(())
}

#[tokio::test]
async fn create_scheduled_uploads_attachments_before_scheduling()
-> Result<(), Box<dyn std::error::Error>> {
    let (ch_id, user_id, sched_id, file_id) = (
        Uuid::from_u128(20),
        Uuid::from_u128(30),
        Uuid::from_u128(41),
        Uuid::from_u128(51),
    );
    let upload_body = serde_json::json!({
        "file_infos": [{ "id": file_id, "name": "note.txt", "size": 4, "mime_type": "text/plain" }]
    })
    .to_string();
    let created_body = serde_json::json!({
        "id": sched_id, "user_id": user_id, "channel_id": ch_id,
        "message": "Scheduled", "file_ids": [file_id], "scheduled_at": 1_800_000_000_000_u64
    })
    .to_string();
    let (url, seen) = spawn_scripted_http_server(vec![
        ("201 Created", upload_body),
        ("201 Created", created_body),
    ])?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_ctx(test_client(url)?, tx)?;
    let state = AppState::new(kerm_tui::ThemePreset::Charm);
    let file = PendingAttachment::from_bytes("note.txt".into(), b"data".to_vec());

    dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![create_effect(
            Subdomain::parse("acme")?,
            ch_id,
            user_id,
            vec![file],
        )],
    );
    let act = timeout(Duration::from_secs(2), rx.recv())
        .await?
        .ok_or("missing created action")?;
    assert!(matches!(
        act,
        Action::Scheduled(ScheduledAction::Created { generation: 2, ref post, .. })
            if post.id == sched_id && post.file_ids == vec![file_id.to_string()]
    ));
    let lines = seen.lock().map_or_else(|_| Vec::new(), |g| g.clone());
    assert!(lines.len() >= 2 && lines[0].0.contains("/api/v4/files"));
    assert!(lines[1].0.contains("/api/v4/posts/schedule"));
    Ok(())
}

#[tokio::test]
async fn create_scheduled_maps_403_to_forbidden_and_401_to_auth_failed()
-> Result<(), Box<dyn std::error::Error>> {
    let (ch_id, user_id) = (Uuid::from_u128(20), Uuid::from_u128(30));
    let sub = Subdomain::parse("acme")?;
    let (url, _) = spawn_scripted_http_server(vec![
        ("403 Forbidden", r#"{"message":"plan limit"}"#.into()),
        ("401 Unauthorized", r#"{"message":"expired"}"#.into()),
    ])?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_ctx(test_client(url)?, tx)?;
    let state = AppState::new(kerm_tui::ThemePreset::Charm);

    dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![create_effect(sub.clone(), ch_id, user_id, Vec::new())],
    );
    let act403 = timeout(Duration::from_secs(2), rx.recv())
        .await?
        .ok_or("missing 403 action")?;
    assert!(matches!(
        act403,
        Action::Scheduled(ScheduledAction::Failed { generation: 2, ref message, .. })
            if message.contains("403")
    ));

    dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![create_effect(sub, ch_id, user_id, Vec::new())],
    );
    let act401 = timeout(Duration::from_secs(2), rx.recv())
        .await?
        .ok_or("missing 401 action")?;
    assert!(matches!(
        act401,
        Action::Workspace(WorkspaceAction::AuthFailed { generation: 2, .. })
    ));
    Ok(())
}

fn send_now_effect(
    subdomain: Subdomain,
    sched_id: Uuid,
    ch_id: Uuid,
    priority: Option<kerm_chat_api::models::post::PostPriority>,
) -> Effect {
    Effect::Post(PostEffect::SendScheduledNow(Box::new(
        SendScheduledNowParams {
            generation: 3,
            subdomain,
            scheduled_id: sched_id,
            channel_id: ch_id,
            root_id: None,
            message: "Now!".into(),
            file_ids: Vec::new(),
            priority,
        },
    )))
}

#[tokio::test]
async fn send_scheduled_now_reports_clean_and_partial_delete_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let (ch_id, user_id, sched_id, post_id) = (
        Uuid::from_u128(20),
        Uuid::from_u128(30),
        Uuid::from_u128(42),
        Uuid::from_u128(52),
    );
    let sub = Subdomain::parse("acme")?;
    let post_body = serde_json::json!({
        "id": post_id, "channel_id": ch_id, "user_id": user_id, "message": "Now!", "create_at": 500
    })
    .to_string();
    let (url, _) = spawn_scripted_http_server(vec![
        ("201 Created", post_body.clone()),
        ("200 OK", r#"{"status":"OK"}"#.into()),
        ("201 Created", post_body),
        ("500 Internal Server Error", r#"{"message":"boom"}"#.into()),
    ])?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_ctx(test_client(url)?, tx)?;
    let state = AppState::new(kerm_tui::ThemePreset::Charm);

    for expected_delete_failed in [false, true] {
        dispatch_effects(
            None,
            &mut ctx,
            &state,
            vec![send_now_effect(sub.clone(), sched_id, ch_id, None)],
        );
        assert!(matches!(
            timeout(Duration::from_secs(2), rx.recv()).await?,
            Some(Action::Scheduled(ScheduledAction::SentNow {
                generation: 3,
                scheduled_id,
                delete_failed,
                ..
            })) if scheduled_id == sched_id && delete_failed == expected_delete_failed
        ));
    }
    Ok(())
}

#[tokio::test]
async fn send_scheduled_now_forwards_normalized_priority_in_create_post_metadata()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::models::post::{PostPriority, PostPriorityLevel};

    let (ch_id, user_id, sched_id, post_id) = (
        Uuid::from_u128(20),
        Uuid::from_u128(30),
        Uuid::from_u128(43),
        Uuid::from_u128(53),
    );
    let post_body = serde_json::json!({
        "id": post_id, "channel_id": ch_id, "user_id": user_id, "message": "Now!", "create_at": 500
    })
    .to_string();
    let (url, seen) = spawn_scripted_http_server(vec![
        ("201 Created", post_body),
        ("200 OK", r#"{"status":"OK"}"#.to_owned()),
    ])?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_ctx(test_client(url)?, tx)?;
    let state = AppState::new(kerm_tui::ThemePreset::Charm);
    let priority = Some(PostPriority {
        priority: PostPriorityLevel::Important,
        requested_ack: true,
        persistent_notifications: true,
    });
    let fx = send_now_effect(Subdomain::parse("acme")?, sched_id, ch_id, priority);
    dispatch_effects(None, &mut ctx, &state, vec![fx]);
    assert!(matches!(
        timeout(Duration::from_secs(2), rx.recv()).await?,
        Some(Action::Scheduled(ScheduledAction::SentNow {
            delete_failed: false,
            ..
        }))
    ));
    let recorded = seen.lock().map_or_else(|_| Vec::new(), |g| g.clone());
    let (_, body) = recorded.first().ok_or("missing POST /api/v4/posts body")?;
    let json: serde_json::Value = serde_json::from_str(body)?;
    assert_eq!(json["metadata"]["priority"]["priority"], "important");
    assert_eq!(json["metadata"]["priority"]["requested_ack"], true);
    assert_eq!(
        json["metadata"]["priority"]["persistent_notifications"],
        false
    );
    Ok(())
}
