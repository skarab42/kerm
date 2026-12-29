//! Integration tests for post edit history, version restore, and post info in `kerm-chat-mock`.

use std::time::Duration;

use kerm_chat_api::{
    ApiError, BearerToken, ChannelPostsQuery, ChatClient, HostResolver, Subdomain,
    models::post::{CreatePostRequest, PatchPostRequest, Post},
};
use kerm_chat_core::{
    loader::{WorkspaceTarget, load_workspace},
    realtime::extract_event_post,
};
use kerm_chat_mock::{ChatMockConfig, ChatMockServer};
use kerm_chat_rt::{
    ConnectionState, EventScope, PusherConfig, RealtimeEvent, WorkspaceSubscription, run_session,
};
use tokio::sync::mpsc;
use uuid::Uuid;

type DynErr = Box<dyn std::error::Error + Send + Sync>;
type TestResult = Result<(), DynErr>;

async fn start_mock_client() -> Result<(ChatMockServer, ChatClient, Subdomain), DynErr> {
    let server = ChatMockServer::start(ChatMockConfig::default()).await?;
    let ep = server.endpoints();
    let token = BearerToken::parse(&ep.token)?;
    let resolver = HostResolver::with_overrides(ep.api_url.clone(), ep.api_url.clone());
    let client = ChatClient::with_resolver(&token, resolver)?;
    let sub = Subdomain::parse("acme")?;
    Ok((server, client, sub))
}

#[tokio::test]
async fn seeded_workspace_exposes_edited_post_with_multiple_revisions() -> TestResult {
    let (server, client, sub) = start_mock_client().await?;
    let snap = load_workspace(
        &client,
        WorkspaceTarget::Preferred(Some("acme")),
        async |_, _| {},
    )
    .await?;
    let general_id = snap
        .channels
        .iter()
        .find(|c| c.name == "general")
        .map(|c| c.id)
        .ok_or("missing #general")?;

    let posts = client
        .list_channel_posts(&sub, general_id, &ChannelPostsQuery::default())
        .await?;
    let edited = posts
        .posts
        .values()
        .find(|p| p.edit_at.unwrap_or(0) > 0)
        .ok_or("expected at least one seeded edited post in #general")?;

    let history = client.get_post_edit_history(&sub, edited.id).await?;
    assert!(
        history.len() >= 3,
        "expected live post + 2+ historical revisions, got {}",
        history.len()
    );
    assert_eq!(history[0].id, edited.id);
    assert_eq!(history[0].original_id, None);
    for rev in &history[1..] {
        assert_eq!(rev.original_id, Some(edited.id));
        assert_ne!(rev.id, edited.id);
    }

    let info = client.get_post_info(&sub, edited.id).await?;
    assert_eq!(info.id, edited.id);
    assert_eq!(info.message, edited.message);

    server.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn patch_history_restore_broadcasts_post_edited_and_updates_post_info() -> TestResult {
    let (server, client, sub) = start_mock_client().await?;
    let snap = load_workspace(
        &client,
        WorkspaceTarget::Preferred(Some("acme")),
        async |_, _| {},
    )
    .await?;
    let team_id = snap.servers[0].effective_team_id();
    let general_id = snap
        .channels
        .iter()
        .find(|c| c.name == "general")
        .map(|c| c.id)
        .ok_or("missing #general")?;

    let (ev_tx, mut ev_rx) = mpsc::channel(64);
    let (_cmd_tx, mut cmd_rx) = mpsc::channel(16);
    let mut cfg = PusherConfig::new(vec![WorkspaceSubscription {
        subdomain: sub.clone(),
        team_id,
        team_user_id: snap.me.id,
        ik_user_id: snap.me.user_id,
    }]);
    cfg.ws_url_override = Some(server.endpoints().ws_url.clone());
    let api_bg = client.clone();
    let rt_task = tokio::spawn(async move {
        run_session(&api_bg, &cfg, &ev_tx, &mut cmd_rx).await;
    });
    wait_for_subscribed(&mut ev_rx, team_id).await?;

    let (post_id, v3_edit_at, v1_id) = create_and_edit_twice(&client, &sub, general_id).await?;
    let restored = client.restore_post_version(&sub, post_id, v1_id).await?;
    assert_eq!(restored.id, post_id);
    assert_eq!(restored.message, "version 1");
    assert!(restored.edit_at > v3_edit_at);

    let live_edited = wait_for_post_edited(&mut ev_rx, post_id, "version 1").await?;
    assert_eq!(live_edited.id, post_id);
    assert_eq!(live_edited.message, "version 1");

    verify_post_after_restore(&client, &sub, post_id, restored.edit_at).await?;
    verify_not_found_cases(&client, &sub, post_id).await?;

    drop(ev_rx);
    rt_task.await?;
    server.shutdown().await;
    Ok(())
}

async fn create_and_edit_twice(
    client: &ChatClient,
    sub: &Subdomain,
    channel_id: Uuid,
) -> Result<(Uuid, Option<u64>, Uuid), DynErr> {
    let created = client
        .create_post(
            sub,
            &CreatePostRequest {
                channel_id,
                message: "version 1".to_owned(),
                root_id: None,
                file_ids: Vec::new(),
                metadata: None,
            },
        )
        .await?;
    let edited_v2 = client
        .patch_post(
            sub,
            created.id,
            &PatchPostRequest {
                message: "version 2".to_owned(),
            },
        )
        .await?;
    let edited_v3 = client
        .patch_post(
            sub,
            created.id,
            &PatchPostRequest {
                message: "version 3".to_owned(),
            },
        )
        .await?;
    assert_eq!(edited_v3.message, "version 3");
    assert!(edited_v3.edit_at > edited_v2.edit_at);

    let history = client.get_post_edit_history(sub, created.id).await?;
    let summary: Vec<(&str, Option<Uuid>)> = history
        .iter()
        .map(|p| (p.message.as_str(), p.original_id))
        .collect();
    assert_eq!(
        summary,
        [
            ("version 3", None),
            ("version 2", Some(created.id)),
            ("version 1", Some(created.id)),
        ]
    );
    Ok((created.id, edited_v3.edit_at, history[2].id))
}

async fn verify_post_after_restore(
    client: &ChatClient,
    sub: &Subdomain,
    post_id: Uuid,
    expected_edit_at: Option<u64>,
) -> TestResult {
    let after_restore = client.get_post_edit_history(sub, post_id).await?;
    assert_eq!(after_restore.len(), 4);
    assert_eq!(after_restore[0].message, "version 1");
    assert_eq!(after_restore[1].message, "version 3");

    let info = client.get_post_info(sub, post_id).await?;
    assert_eq!(info.id, post_id);
    assert_eq!(info.message, "version 1");
    assert_eq!(info.edit_at, expected_edit_at);
    Ok(())
}

fn assert_not_found<T>(res: &Result<T, ApiError>) {
    assert!(matches!(res, Err(ApiError::HttpStatus { status: 404, .. })));
}

async fn verify_not_found_cases(client: &ChatClient, sub: &Subdomain, post_id: Uuid) -> TestResult {
    let unknown_post = Uuid::from_u128(0xdead_beef_0001);
    let unknown_ver = Uuid::from_u128(0xdead_beef_0002);
    assert_not_found(&client.get_post_edit_history(sub, unknown_post).await);
    assert_not_found(&client.get_post_info(sub, unknown_post).await);
    assert_not_found(
        &client
            .restore_post_version(sub, unknown_post, unknown_ver)
            .await,
    );
    assert_not_found(&client.restore_post_version(sub, post_id, unknown_ver).await);
    Ok(())
}

async fn wait_for_subscribed(
    ev_rx: &mut mpsc::Receiver<RealtimeEvent>,
    team_id: Uuid,
) -> TestResult {
    let expected = format!("private-team.{team_id}");
    let mut connected = false;
    let mut subscribed = false;
    tokio::time::timeout(Duration::from_secs(5), async {
        while !(connected && subscribed) {
            let Some(ev) = ev_rx.recv().await else {
                break;
            };
            match ev {
                RealtimeEvent::Connection(ConnectionState::Connected) => connected = true,
                RealtimeEvent::Subscribed { channel } if channel == expected => subscribed = true,
                _ => {}
            }
        }
    })
    .await?;
    assert!(connected && subscribed, "Pusher session did not subscribe");
    Ok(())
}

async fn wait_for_post_edited(
    ev_rx: &mut mpsc::Receiver<RealtimeEvent>,
    post_id: Uuid,
    expected_message: &str,
) -> Result<Post, DynErr> {
    let found = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(ev) = ev_rx.recv().await {
            if let RealtimeEvent::Domain {
                scope: EventScope::Posts,
                event_name,
                data: Some(payload),
                ..
            } = ev
                && event_name == "post_edited"
                && let Some(post) = extract_event_post(&payload)
                && post.id == post_id
                && post.message == expected_message
            {
                return Some(post);
            }
        }
        None
    })
    .await?;
    found.ok_or_else(|| "did not receive matching post_edited event".into())
}
