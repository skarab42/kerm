//! End-to-end integration tests for `kerm-chat-mock` using real `kerm-chat-api`,
//! `kerm-chat-core`, and `kerm-chat-rt` clients over loopback TCP.

use std::{collections::BTreeMap, time::Duration};

use kerm_chat_api::{
    BearerToken, ChannelPostsQuery, ChatClient, HostResolver, PostPageCursor, SearchOptions,
    Subdomain, ThreadListQuery, ThreadPostsQuery, UpsertDraftRequest,
    models::{
        channel::{UpdateChannelNotifyPropsRequest, compute_channel_unread},
        post::{
            AddReactionRequest, CreatePostRequest, PatchPostRequest, PostPriority,
            PostPriorityLevel,
        },
        user::{CustomStatus, PresenceState, UpdateUserStatusRequest},
    },
};
use kerm_chat_core::{
    loader::{
        WorkspaceTarget, cancel_or_decline_conference, load_workspace, start_or_answer_conference,
    },
    model::WorkspaceSnapshot,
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

async fn load_acme(client: &ChatClient) -> Result<WorkspaceSnapshot, DynErr> {
    Ok(load_workspace(
        client,
        WorkspaceTarget::Preferred(Some("acme")),
        async |_, _| {},
    )
    .await?)
}

fn channel_id_by_name(snap: &WorkspaceSnapshot, name: &str) -> Result<Uuid, DynErr> {
    snap.channels
        .iter()
        .find(|c| c.name == name)
        .map(|c| c.id)
        .ok_or_else(|| format!("missing #{name}").into())
}

#[tokio::test]
async fn loads_full_curated_workspace_via_kerm_chat_core() -> TestResult {
    let (server, client, sub) = start_mock_client().await?;
    let snap = load_acme(&client).await?;

    assert_eq!(snap.servers.len(), 1);
    assert_eq!(snap.servers[0].display_name, "Acme Engineering");
    assert_eq!(snap.me.username, "alex");
    assert!(snap.me.custom_status()?.is_some());
    assert_eq!(snap.categories.len(), 4);
    assert_eq!(snap.drafts.len(), 1);
    assert_eq!(snap.flagged_post_ids.len(), 1);
    assert_eq!(snap.custom_emojis.len(), 2);

    verify_sidebar_unreads_and_mutes(&snap)?;
    verify_curated_posts(&client, &sub, &snap).await?;
    server.shutdown().await;
    Ok(())
}

fn verify_sidebar_unreads_and_mutes(snap: &WorkspaceSnapshot) -> TestResult {
    let dev_id = channel_id_by_name(snap, "dev")?;
    let dev = snap.channels.iter().find(|c| c.id == dev_id).ok_or("dev")?;
    let dev_m = snap
        .members
        .iter()
        .find(|m| m.channel_id == dev_id)
        .ok_or("dev m")?;
    assert!(compute_channel_unread(dev, dev_m).has_unread);

    let ops_id = channel_id_by_name(snap, "ops")?;
    let ops = snap.channels.iter().find(|c| c.id == ops_id).ok_or("ops")?;
    let ops_m = snap
        .members
        .iter()
        .find(|m| m.channel_id == ops_id)
        .ok_or("ops m")?;
    assert_eq!(compute_channel_unread(ops, ops_m).mention_root_count, 1);

    let design_id = channel_id_by_name(snap, "design")?;
    let design_m = snap
        .members
        .iter()
        .find(|m| m.channel_id == design_id)
        .ok_or("design m")?;
    assert!(design_m.is_muted());
    Ok(())
}

async fn verify_curated_posts(
    client: &ChatClient,
    sub: &Subdomain,
    snap: &WorkspaceSnapshot,
) -> TestResult {
    let q = ChannelPostsQuery::default();
    let general = client
        .list_channel_posts(sub, channel_id_by_name(snap, "general")?, &q)
        .await?;
    assert!(
        general
            .posts
            .values()
            .any(|p| !p.permalink_embeds().is_empty())
    );
    assert!(
        general
            .posts
            .values()
            .any(|p| p.metadata.as_ref().is_some_and(|m| !m.reactions.is_empty()))
    );

    let ops = client
        .list_channel_posts(sub, channel_id_by_name(snap, "ops")?, &q)
        .await?;
    assert!(
        ops.posts
            .values()
            .any(|p| p.is_from_webhook() && !p.message_attachments().is_empty())
    );

    let dev = client
        .list_channel_posts(sub, channel_id_by_name(snap, "dev")?, &q)
        .await?;
    let root = dev
        .posts
        .values()
        .find(|p| p.reply_count == 3)
        .ok_or("missing 3-reply thread root")?;
    let thread = client
        .get_post_thread(sub, root.id, &ThreadPostsQuery::default())
        .await?;
    assert_eq!(thread.order.len(), 4);
    Ok(())
}

#[tokio::test]
async fn realtime_pusher_session_receives_live_posted_event() -> TestResult {
    let (server, client, sub) = start_mock_client().await?;
    let snap = load_acme(&client).await?;
    let team_id = snap.servers[0].effective_team_id();
    let general_id = channel_id_by_name(&snap, "general")?;

    let mut cfg = PusherConfig::new(vec![WorkspaceSubscription {
        subdomain: sub.clone(),
        team_id,
        team_user_id: snap.me.id,
        ik_user_id: snap.me.user_id,
    }]);
    cfg.ws_url_override = Some(server.endpoints().ws_url.clone());

    let (ev_tx, mut ev_rx) = mpsc::channel(64);
    let (_cmd_tx, mut cmd_rx) = mpsc::channel(16);
    let api_bg = client.clone();
    let rt_task = tokio::spawn(async move {
        run_session(&api_bg, &cfg, &ev_tx, &mut cmd_rx).await;
    });

    wait_for_connected_and_subscribed(&mut ev_rx, team_id).await?;
    let created = client
        .create_post(
            &sub,
            &CreatePostRequest {
                channel_id: general_id,
                message: "Live Pusher round-trip message!".to_owned(),
                root_id: None,
                file_ids: Vec::new(),
                metadata: None,
            },
        )
        .await?;

    let live_post = wait_for_posted_event(&mut ev_rx).await?;
    assert_eq!(live_post.id, created.id);
    assert_eq!(live_post.message, "Live Pusher round-trip message!");

    drop(ev_rx);
    rt_task.await?;
    server.shutdown().await;
    Ok(())
}

async fn wait_for_connected_and_subscribed(
    ev_rx: &mut mpsc::Receiver<RealtimeEvent>,
    team_id: Uuid,
) -> TestResult {
    let expected_channel = format!("private-team.{team_id}");
    let mut connected = false;
    let mut subscribed = false;
    tokio::time::timeout(Duration::from_secs(5), async {
        while !(connected && subscribed) {
            let Some(ev) = ev_rx.recv().await else {
                break;
            };
            match ev {
                RealtimeEvent::Connection(ConnectionState::Connected) => connected = true,
                RealtimeEvent::Subscribed { channel } if channel == expected_channel => {
                    subscribed = true;
                }
                _ => {}
            }
        }
    })
    .await?;
    assert!(
        connected && subscribed,
        "Pusher session did not connect and subscribe"
    );
    Ok(())
}

async fn wait_for_posted_event(
    ev_rx: &mut mpsc::Receiver<RealtimeEvent>,
) -> Result<kerm_chat_api::models::post::Post, DynErr> {
    let found = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(ev) = ev_rx.recv().await {
            if let RealtimeEvent::Domain {
                scope: EventScope::Posts,
                event_name,
                data: Some(payload),
                ..
            } = ev
                && event_name == "posted"
                && let Some(post) = extract_event_post(&payload)
            {
                return Some(post);
            }
        }
        None
    })
    .await?;
    found.ok_or_else(|| "did not receive live posted event".into())
}

#[tokio::test]
async fn interactive_post_reaction_thread_and_search_mutations_round_trip() -> TestResult {
    let (server, client, sub) = start_mock_client().await?;
    let snap = load_acme(&client).await?;
    let team_id = snap.servers[0].effective_team_id();
    let general_id = channel_id_by_name(&snap, "general")?;

    let created = client
        .create_post(
            &sub,
            &CreatePostRequest {
                channel_id: general_id,
                message: "Initial demo post".to_owned(),
                root_id: None,
                file_ids: Vec::new(),
                metadata: None,
            },
        )
        .await?;
    let edited = client
        .patch_post(
            &sub,
            created.id,
            &PatchPostRequest {
                message: "Edited unique_needle_42 post".to_owned(),
            },
        )
        .await?;
    assert_eq!(edited.message, "Edited unique_needle_42 post");

    verify_reactions(&client, &sub, snap.me.id, created.id).await?;
    verify_thread_and_search(&client, &sub, team_id, general_id, created.id).await?;
    verify_delete_post(&client, &sub, general_id, created.id).await?;
    server.shutdown().await;
    Ok(())
}

async fn verify_reactions(
    client: &ChatClient,
    sub: &Subdomain,
    user_id: Uuid,
    post_id: Uuid,
) -> TestResult {
    let reaction = client
        .add_reaction(
            sub,
            &AddReactionRequest {
                user_id,
                post_id,
                emoji_name: "tada".to_owned(),
            },
        )
        .await?;
    assert_eq!(reaction.emoji_name, "tada");
    client.remove_reaction(sub, post_id, "tada").await?;
    Ok(())
}

async fn verify_thread_and_search(
    client: &ChatClient,
    sub: &Subdomain,
    team_id: Uuid,
    channel_id: Uuid,
    post_id: Uuid,
) -> TestResult {
    let reply = client
        .create_post(
            sub,
            &CreatePostRequest {
                channel_id,
                message: "Thread reply".to_owned(),
                root_id: Some(post_id),
                file_ids: Vec::new(),
                metadata: None,
            },
        )
        .await?;
    assert_eq!(reply.root_id, Some(post_id));

    let threads = client
        .list_threads(sub, team_id, &ThreadListQuery::all())
        .await?;
    assert!(threads.threads.iter().any(|t| t.id == post_id));
    client.mark_all_threads_read(sub, team_id).await?;

    let found = client
        .search_posts(sub, team_id, "unique_needle_42", SearchOptions::new(0, 20))
        .await?;
    assert!(found.order.contains(&post_id));
    Ok(())
}

async fn verify_delete_post(
    client: &ChatClient,
    sub: &Subdomain,
    channel_id: Uuid,
    post_id: Uuid,
) -> TestResult {
    client.delete_post(sub, post_id).await?;
    let q = ChannelPostsQuery {
        cursor: PostPageCursor::Latest,
        per_page: Some(50),
    };
    assert!(
        !client
            .list_channel_posts(sub, channel_id, &q)
            .await?
            .order
            .contains(&post_id)
    );
    Ok(())
}

#[tokio::test]
async fn draft_status_channel_view_mute_and_dm_mutations_round_trip() -> TestResult {
    let (server, client, sub) = start_mock_client().await?;
    let snap = load_acme(&client).await?;
    let team_id = snap.servers[0].effective_team_id();
    let dev_id = channel_id_by_name(&snap, "dev")?;

    verify_drafts(&client, &sub, team_id, dev_id, snap.me.id).await?;
    verify_status(&client, &sub, snap.me.id).await?;
    verify_view_mute_and_dm(&client, &sub, team_id, dev_id, snap.me.id).await?;
    server.shutdown().await;
    Ok(())
}

struct DraftCtx<'a> {
    client: &'a ChatClient,
    sub: &'a Subdomain,
    team_id: Uuid,
    channel_id: Uuid,
    user_id: Uuid,
}

async fn verify_drafts(
    client: &ChatClient,
    sub: &Subdomain,
    team_id: Uuid,
    channel_id: Uuid,
    user_id: Uuid,
) -> TestResult {
    let ctx = DraftCtx {
        client,
        sub,
        team_id,
        channel_id,
        user_id,
    };
    let urgent = PostPriority {
        priority: PostPriorityLevel::Urgent,
        requested_ack: true,
        persistent_notifications: true,
    };
    assert_draft_round_trip(
        &ctx,
        "Drafting RFC notes",
        Some(urgent.clone()),
        Some(urgent),
    )
    .await?;

    let important_normalized = PostPriority {
        priority: PostPriorityLevel::Important,
        requested_ack: true,
        persistent_notifications: false,
    };
    let important_raw = PostPriority {
        persistent_notifications: true,
        ..important_normalized.clone()
    };
    assert_draft_round_trip(
        &ctx,
        "Drafting RFC notes (important)",
        Some(important_raw),
        Some(important_normalized),
    )
    .await?;

    assert_draft_round_trip(&ctx, "Drafting RFC notes (standard)", None, None).await?;

    client.delete_draft(sub, channel_id, None).await?;
    assert_eq!(client.list_drafts(sub, team_id).await?.len(), 1);
    Ok(())
}

async fn assert_draft_round_trip(
    ctx: &DraftCtx<'_>,
    message: &str,
    sent: Option<PostPriority>,
    expected: Option<PostPriority>,
) -> TestResult {
    let upserted = ctx
        .client
        .upsert_draft(
            ctx.sub,
            &UpsertDraftRequest {
                user_id: ctx.user_id,
                channel_id: ctx.channel_id,
                root_id: String::new(),
                message: message.to_owned(),
                file_ids: Vec::new(),
                props: BTreeMap::new(),
                priority: sent,
            },
        )
        .await?;
    assert_eq!(upserted.message, message);
    assert_eq!(upserted.priority, expected);

    let drafts = ctx.client.list_drafts(ctx.sub, ctx.team_id).await?;
    let listed = drafts
        .into_iter()
        .find(|d| d.channel_id == ctx.channel_id && d.root_id.is_none())
        .ok_or("missing upserted channel draft")?;
    assert_eq!(listed.message, message);
    assert_eq!(listed.priority, expected);
    Ok(())
}

async fn verify_status(client: &ChatClient, sub: &Subdomain, user_id: Uuid) -> TestResult {
    let updated = client
        .update_my_status(
            sub,
            &UpdateUserStatusRequest {
                user_id,
                status: PresenceState::Away,
            },
        )
        .await?;
    assert_eq!(updated.status, PresenceState::Away);

    client
        .set_custom_status(
            sub,
            &CustomStatus {
                emoji: "coffee".to_owned(),
                text: "Espresso break".to_owned(),
            },
        )
        .await?;
    assert_eq!(
        client.get_me(sub).await?.custom_status()?.map(|s| s.text),
        Some("Espresso break".to_owned())
    );
    client.clear_custom_status(sub).await?;
    assert!(client.get_me(sub).await?.custom_status()?.is_none());
    Ok(())
}

async fn verify_view_mute_and_dm(
    client: &ChatClient,
    sub: &Subdomain,
    team_id: Uuid,
    channel_id: Uuid,
    user_id: Uuid,
) -> TestResult {
    client.view_channel(sub, channel_id, None).await?;
    client
        .update_channel_notify_props(
            sub,
            &UpdateChannelNotifyPropsRequest::for_mute(channel_id, user_id, true),
        )
        .await?;
    let members = client.list_channel_members(sub, team_id).await?;
    let dev_m = members
        .iter()
        .find(|m| m.channel_id == channel_id)
        .ok_or("missing #dev member")?;
    assert!(dev_m.is_muted());

    let dana = client.search_users(sub, team_id, "dana").await?;
    assert_eq!(dana.len(), 1);
    let dm = client
        .create_direct_channel(sub, user_id, dana[0].id)
        .await?;
    let dm_again = client
        .create_direct_channel(sub, user_id, dana[0].id)
        .await?;
    assert_eq!(dm.id, dm_again.id);
    Ok(())
}

#[tokio::test]
async fn conference_start_answer_cancel_and_decline_round_trip() -> TestResult {
    let (server, client, sub) = start_mock_client().await?;
    let snap = load_acme(&client).await?;
    let general_id = channel_id_by_name(&snap, "general")?.to_string();

    assert_eq!(client.list_conferences(&sub).await?, Vec::new());

    // First call starts a new conference in #general.
    let started = start_or_answer_conference(&client, &sub, &general_id).await?;
    assert_eq!(started.channel_id, general_id);
    assert_eq!(started.url, "https://kmeet.infomaniak.com/acme-general");
    assert_eq!(started.jwt.expose_secret(), "kerm-demo-meet-jwt");
    assert_eq!(started.name, "general");

    // Second call answers the already active conference rather than creating a duplicate.
    let answered = start_or_answer_conference(&client, &sub, &general_id).await?;
    assert_eq!(answered.id, started.id);
    assert_eq!(answered.url, started.url);
    assert_eq!(client.list_conferences(&sub).await?.len(), 1);

    // Cancelling removes the active conference.
    assert!(cancel_or_decline_conference(&client, &sub, &general_id, true).await?);
    assert_eq!(client.list_conferences(&sub).await?, Vec::new());
    assert!(!cancel_or_decline_conference(&client, &sub, &general_id, true).await?);

    // Starting again and declining also clears the conference cleanly.
    let restarted = start_or_answer_conference(&client, &sub, &general_id).await?;
    assert_ne!(restarted.id, started.id);
    assert!(cancel_or_decline_conference(&client, &sub, &general_id, false).await?);
    assert_eq!(client.list_conferences(&sub).await?, Vec::new());

    server.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn dm_conference_derives_readable_peer_slug() -> TestResult {
    let (server, client, sub) = start_mock_client().await?;
    let snap = load_acme(&client).await?;
    let alice_id = snap
        .users
        .iter()
        .find(|u| u.username == "alice")
        .map(|u| u.id)
        .ok_or("missing alice")?;
    let alice_id_str = alice_id.to_string();
    let dm_id = snap
        .channels
        .iter()
        .find(|c| c.name.contains(&alice_id_str))
        .map(|c| c.id.to_string())
        .ok_or("missing DM channel with alice")?;

    let started = start_or_answer_conference(&client, &sub, &dm_id).await?;
    assert_eq!(started.url, "https://kmeet.infomaniak.com/acme-alice");
    assert_eq!(started.name, "@alice");

    server.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn channel_info_and_files_search_round_trip() -> TestResult {
    use kerm_chat_api::models::channel::ChannelMember;

    let (server, client, sub) = start_mock_client().await?;
    let snap = load_acme(&client).await?;
    let team_id = snap.servers[0].effective_team_id();
    let general_id = channel_id_by_name(&snap, "general")?;

    let stats = client.get_channel_stats(&sub, general_id).await?;
    assert_eq!(stats.member_count, 6);
    assert_eq!(stats.pinnedpost_count, 1);
    assert_eq!(stats.files_count, 2);
    let members = client.get_channel_members(&sub, general_id, 0, 50).await?;
    assert_eq!(members.len(), 6);
    assert!(members.iter().any(ChannelMember::is_channel_admin));
    assert_eq!(client.list_channel_groups(&sub, general_id).await?.len(), 1);
    assert!(
        client
            .list_channel_guests(&sub, general_id)
            .await?
            .is_empty()
    );
    assert_eq!(
        client
            .list_channel_pending_guests(&sub, general_id)
            .await?
            .len(),
        1
    );

    let general_files = client
        .search_files(&sub, team_id, "in:general", SearchOptions::new(0, 20))
        .await?;
    assert_eq!(general_files.order.len(), 2);
    let pdf_files = client
        .search_files(&sub, team_id, "ext:pdf", SearchOptions::new(0, 20))
        .await?;
    assert_eq!(pdf_files.order.len(), 1);

    server.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn browse_channels_pins_and_reminders_round_trip() -> TestResult {
    use kerm_chat_api::{ReminderPreset, ReminderTarget};

    let (server, client, sub) = start_mock_client().await?;
    let snap = load_acme(&client).await?;
    let team_id = snap.servers[0].effective_team_id();
    let general_id = channel_id_by_name(&snap, "general")?;

    let public = client
        .list_public_team_channels(&sub, team_id, 0, 50)
        .await?;
    let announcements = public
        .iter()
        .find(|c| c.name == "announcements")
        .ok_or("missing #announcements")?;
    verify_join_and_leave_channel(&client, &sub, announcements.id, snap.me.id).await?;
    let archived = client
        .list_deleted_team_channels(&sub, team_id, 0, 50)
        .await?;
    assert!(
        archived
            .iter()
            .any(|c| c.name == "legacy-v1" && c.is_archived())
    );

    let pinned = client.list_pinned_posts(&sub, general_id).await?;
    assert_eq!(pinned.order.len(), 1);

    let limits = client.get_cloud_limits(&sub).await?;
    assert_eq!(limits.reminder_custom_date, Some(true));
    let reminders = client.list_reminders(&sub).await?;
    assert_eq!(reminders.len(), 2);
    let post_id = pinned.order[0];
    client
        .set_post_reminder(
            &sub,
            post_id,
            ReminderTarget::Preset(ReminderPreset::Hours1),
        )
        .await?;
    client.delete_reminder(&sub, reminders[1].id).await?;
    assert_eq!(client.list_reminders(&sub).await?.len(), 1);

    server.shutdown().await;
    Ok(())
}

async fn verify_join_and_leave_channel(
    client: &ChatClient,
    sub: &Subdomain,
    channel_id: Uuid,
    user_id: Uuid,
) -> TestResult {
    client.join_channel(sub, channel_id, user_id).await?;
    let joined = load_acme(client).await?;
    assert!(joined.members.iter().any(|m| m.channel_id == channel_id));
    assert!(
        joined
            .categories
            .iter()
            .any(|c| c.channel_ids.contains(&channel_id))
    );

    client
        .remove_channel_member(sub, channel_id, user_id)
        .await?;
    let left = load_acme(client).await?;
    assert!(!left.members.iter().any(|m| m.channel_id == channel_id));
    assert!(
        !left
            .categories
            .iter()
            .any(|c| c.channel_ids.contains(&channel_id))
    );
    Ok(())
}

#[tokio::test]
async fn channel_search_respects_single_sided_public_and_private_filters() -> TestResult {
    use kerm_chat_api::models::channel::{ChannelType, SearchChannelsRequest};

    let (server, client, sub) = start_mock_client().await?;

    let public_only = client
        .search_channels(
            &sub,
            &SearchChannelsRequest {
                term: "o".to_owned(),
                public: Some(true),
                ..SearchChannelsRequest::default()
            },
        )
        .await?;
    assert_ne!(public_only.len(), 0);
    assert!(public_only.iter().all(|c| c.kind == ChannelType::Public));

    let private_only = client
        .search_channels(
            &sub,
            &SearchChannelsRequest {
                term: "o".to_owned(),
                private: Some(true),
                ..SearchChannelsRequest::default()
            },
        )
        .await?;
    assert_ne!(private_only.len(), 0);
    assert!(private_only.iter().all(|c| c.kind == ChannelType::Private));

    let neither = client
        .search_channels(
            &sub,
            &SearchChannelsRequest {
                term: "o".to_owned(),
                public: Some(false),
                private: Some(false),
                ..SearchChannelsRequest::default()
            },
        )
        .await?;
    assert_eq!(neither, Vec::new());

    server.shutdown().await;
    Ok(())
}

async fn send_raw_http(
    api_url: &url::Url,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<String, DynErr> {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
    };

    let host = api_url.host_str().ok_or("missing host in api_url")?;
    let port = api_url
        .port_or_known_default()
        .ok_or("missing port in api_url")?;
    let addr = format!("{host}:{port}");
    let mut stream = TcpStream::connect(&addr).await?;
    let raw_req = body.map_or_else(
        || {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
            )
        },
        |payload| {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            )
        },
    );
    stream.write_all(raw_req.as_bytes()).await?;
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await?;
    Ok(String::from_utf8(buf)?)
}

#[tokio::test]
async fn remove_channel_member_rejects_invalid_user_uuid_with_400_and_missing_member_with_404()
-> TestResult {
    let (server, client, _sub) = start_mock_client().await?;
    let snap = load_acme(&client).await?;
    let general_id = channel_id_by_name(&snap, "general")?;
    let ep = server.endpoints();

    let bad_uuid_resp = send_raw_http(
        &ep.api_url,
        &ep.token,
        "DELETE",
        &format!("/api/v4/channels/{general_id}/members/not-a-uuid"),
        None,
    )
    .await?;
    assert!(
        bad_uuid_resp.starts_with("HTTP/1.1 400 "),
        "expected 400 Bad Request, got: {bad_uuid_resp}"
    );

    let missing_uid = Uuid::new_v4();
    let missing_resp = send_raw_http(
        &ep.api_url,
        &ep.token,
        "DELETE",
        &format!("/api/v4/channels/{general_id}/members/{missing_uid}"),
        None,
    )
    .await?;
    assert!(
        missing_resp.starts_with("HTTP/1.1 404 "),
        "expected 404 Not Found, got: {missing_resp}"
    );

    server.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn channel_search_rejects_blank_term_with_422() -> TestResult {
    let (server, _client, _sub) = start_mock_client().await?;
    let ep = server.endpoints();

    let resp = send_raw_http(
        &ep.api_url,
        &ep.token,
        "POST",
        "/api/v4/channels/search",
        Some(r#"{"term":"   "}"#),
    )
    .await?;
    assert!(
        resp.starts_with("HTTP/1.1 422 Unprocessable Entity"),
        "expected 422 Unprocessable Entity, got: {resp}"
    );
    assert!(
        resp.contains("Le champ term est obligatoire."),
        "expected French validation message, got: {resp}"
    );

    server.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn move_thread_moves_posts_emits_wrangler_notices_and_validates_errors() -> TestResult {
    use kerm_chat_api::models::channel::ChannelType;

    let (server, client, sub) = start_mock_client().await?;
    let snap = load_acme(&client).await?;
    let dev_id = channel_id_by_name(&snap, "dev")?;
    let ops_id = channel_id_by_name(&snap, "ops")?;
    let dm_id = snap
        .channels
        .iter()
        .find(|c| c.kind == ChannelType::Direct)
        .map(|c| c.id)
        .ok_or("missing DM channel")?;

    let q = ChannelPostsQuery::default();
    let dev_before = client.list_channel_posts(&sub, dev_id, &q).await?;
    let root_id = dev_before
        .posts
        .values()
        .find(|p| p.reply_count == 3)
        .map(|p| p.id)
        .ok_or("missing 3-reply thread root in #dev")?;
    let reply_id = client
        .get_post_thread(&sub, root_id, &ThreadPostsQuery::default())
        .await?
        .posts
        .values()
        .find(|p| p.root_id == Some(root_id))
        .map(|p| p.id)
        .ok_or("missing reply in #dev thread")?;

    let error_cases = [
        (Uuid::new_v4(), ops_id, 404),
        (root_id, Uuid::new_v4(), 404),
        (root_id, dev_id, 400),
        (root_id, dm_id, 400),
    ];
    verify_move_thread_errors(&client, &sub, &error_cases).await?;
    client.move_thread(&sub, reply_id, ops_id).await?;
    verify_source_wrangler_post(&client, &sub, root_id, dev_id).await?;
    verify_target_wrangler_post(&client, &sub, root_id, ops_id).await?;
    verify_single_message_move(&client, &sub, ops_id, dev_id).await?;

    server.shutdown().await;
    Ok(())
}

async fn verify_move_thread_errors(
    client: &ChatClient,
    sub: &Subdomain,
    cases: &[(Uuid, Uuid, u16)],
) -> TestResult {
    use kerm_chat_api::ApiError;

    for &(post_id, channel_id, expected_status) in cases {
        let res = client.move_thread(sub, post_id, channel_id).await;
        assert!(
            matches!(res, Err(ApiError::HttpStatus { status, .. }) if status == expected_status),
            "expected HTTP {expected_status}, got {res:?}"
        );
    }
    Ok(())
}

async fn verify_source_wrangler_post(
    client: &ChatClient,
    sub: &Subdomain,
    root_id: Uuid,
    source_id: Uuid,
) -> TestResult {
    use kerm_chat_api::{WranglerTranslation, models::post::Post};

    let dev_after = client
        .list_channel_posts(sub, source_id, &ChannelPostsQuery::default())
        .await?;
    assert!(!dev_after.posts.contains_key(&root_id));
    let source_info = dev_after
        .posts
        .values()
        .find_map(Post::wrangler_info)
        .ok_or("missing source system_wrangler post in #dev")?;
    assert_eq!(
        source_info.translation,
        WranglerTranslation::ChannelMultipleMessages
    );
    assert_eq!(source_info.num_messages, Some(4));
    assert!(
        source_info
            .moved_thread_permalink
            .as_deref()
            .is_some_and(|link| link.contains(&root_id.to_string()))
    );
    Ok(())
}

async fn verify_target_wrangler_post(
    client: &ChatClient,
    sub: &Subdomain,
    root_id: Uuid,
    target_id: Uuid,
) -> TestResult {
    use kerm_chat_api::WranglerTranslation;

    let ops_after = client
        .list_channel_posts(sub, target_id, &ChannelPostsQuery::default())
        .await?;
    assert!(ops_after.posts.contains_key(&root_id));
    let moved_thread = client
        .get_post_thread(sub, root_id, &ThreadPostsQuery::default())
        .await?;
    assert!(
        moved_thread
            .posts
            .values()
            .all(|p| p.channel_id == target_id)
    );
    let target_wrangler = moved_thread
        .posts
        .values()
        .find(|p| p.is_wrangler())
        .ok_or("missing target system_wrangler post in #ops thread")?;
    assert_eq!(target_wrangler.root_id, Some(root_id));
    assert_eq!(
        target_wrangler.wrangler_info().map(|i| i.translation),
        Some(WranglerTranslation::FromAnotherChannel)
    );
    Ok(())
}

async fn verify_single_message_move(
    client: &ChatClient,
    sub: &Subdomain,
    from_id: Uuid,
    to_id: Uuid,
) -> TestResult {
    use kerm_chat_api::WranglerTranslation;

    let solo = client
        .create_post(
            sub,
            &CreatePostRequest {
                channel_id: from_id,
                message: "Solo message to move".to_owned(),
                root_id: None,
                file_ids: Vec::new(),
                metadata: None,
            },
        )
        .await?;
    client.move_thread(sub, solo.id, to_id).await?;
    let from_after = client
        .list_channel_posts(sub, from_id, &ChannelPostsQuery::default())
        .await?;
    assert!(from_after.posts.values().any(|p| {
        p.wrangler_info().is_some_and(|info| {
            info.translation == WranglerTranslation::ChannelOneMessage
                && info.num_messages == Some(1)
        })
    }));
    Ok(())
}
