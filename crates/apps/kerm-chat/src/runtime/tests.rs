//! Unit and loopback tests for `kerm-chat` runtime guards, event mapping, and API task error routing.

use std::{
    collections::HashSet,
    net::TcpListener as StdTcpListener,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use kerm_chat_api::{BearerToken, ChatClient, HostResolver, Subdomain, Url};
use kerm_chat_core::{
    config::{ConfigStore, UserConfig},
    loader::UnreadThreadsTotals,
    sync::{DebouncedBatcher, RefreshCoalescer, SerializedWriteQueue},
};
use kerm_core::KermPaths;
use kerm_tui::{
    ThemePreset,
    event::{Event, KeyCode, KeyEvent, KeyEventKind, Modifiers},
};
use tempfile::TempDir;
use tokio::{net::TcpListener, sync::mpsc, time::timeout};
use uuid::Uuid;

use super::{
    LoopEvent, RuntimeContext,
    api_tasks::{
        RefreshChannelsParams, spawn_load_posts, spawn_mark_viewed, spawn_refresh_channels,
        spawn_refresh_statuses,
    },
    draft_tests::Request,
    map_terminal_event,
    thread_tasks::{spawn_mark_thread_read, spawn_thread_query},
};
use crate::{
    action::{
        Action, MediaAction, MediaEffect, PostAction, QueryEffect, SessionEffect, ThreadAction,
        WorkspaceAction,
        params::{
            DownloadAttachmentParams, MarkThreadReadParams, PostLoadParams, ThreadLoadParams,
            ThreadsListLoadParams,
        },
    },
    state::{AppState, ThreadsFilter},
};

fn spawn_counting_http_server(
    response: &str,
    delay: Duration,
) -> Result<(Url, Arc<AtomicUsize>), std::io::Error> {
    let std_listener = StdTcpListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let addr = std_listener.local_addr()?;
    let listener = TcpListener::from_std(std_listener)?;
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_bg = Arc::clone(&hits);
    let response = response.as_bytes().to_vec();

    tokio::spawn(async move {
        while let Ok(req) = Request::read(&listener).await {
            hits_bg.fetch_add(1, Ordering::SeqCst);
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            drop(req.write_raw_response(&response).await);
        }
    });

    let url = Url::parse(&format!("http://{addr}")).map_err(std::io::Error::other)?;
    Ok((url, hits))
}

pub(super) fn isolated_config_store() -> std::io::Result<(TempDir, ConfigStore)> {
    let dir = tempfile::tempdir()?;
    let store = ConfigStore::from_paths(KermPaths::from_dir(dir.path().to_path_buf(), false));
    Ok((dir, store))
}

pub(super) fn test_runtime_context(
    api: ChatClient,
    tx: mpsc::Sender<Action>,
) -> std::io::Result<(TempDir, RuntimeContext)> {
    let (dir, store) = isolated_config_store()?;
    let ctx = RuntimeContext {
        api: Some(api),
        endpoints: super::EndpointOverrides::default(),
        external_http: None,
        store,
        user_config: UserConfig::default(),
        tui_prefs: kerm_tui::TuiPreferences::default(),
        notify_caps: kerm_tui::NotifyCapabilities::detect_from_env(|_| None),
        progress: kerm_tui::ProgressTracker::disabled(),
        tx,
        realtime: None,
        channels_refresh: RefreshCoalescer::default(),
        statuses_refresh: RefreshCoalescer::default(),
        users_refresh: DebouncedBatcher::new(
            super::refresh_tasks::USER_REFRESH_DEBOUNCE,
            super::refresh_tasks::MAX_USER_REFRESH_BATCH,
        ),
        me_refresh: RefreshCoalescer::default(),
        custom_emojis_refresh: RefreshCoalescer::default(),
        drafts_refresh: RefreshCoalescer::default(),
        servers_refresh: RefreshCoalescer::default(),
        conferences_refresh: RefreshCoalescer::default(),
        posts_refresh: RefreshCoalescer::default(),
        thread_refresh: RefreshCoalescer::default(),
        threads_list_refresh: RefreshCoalescer::default(),
        draft_tasks: SerializedWriteQueue::new(),
        bookmark_tasks: SerializedWriteQueue::new(),
        pin_tasks: SerializedWriteQueue::new(),
        category_tasks: SerializedWriteQueue::new(),
        mention_search_task: None,
        browse_channels_task: None,
        switcher_channels_task: None,
        fake_io: true,
    };
    Ok((dir, ctx))
}

pub(super) fn make_api(url: Url) -> Result<ChatClient, kerm_chat_api::ApiError> {
    let token = BearerToken::parse("ik_runtime_test_token")?;
    let resolver = HostResolver::with_overrides(url.clone(), url);
    Ok(ChatClient::with_resolver(&token, resolver)?
        .with_retry_policy(kerm_chat_api::RetryPolicy::disabled()))
}

const SWITCH_SERVERS: &str = r#"[{"id":"550e8400-e29b-41d4-a716-446655440000","name":"acme","display_name":"Acme"},{"id":"550e8400-e29b-41d4-a716-446655440099","name":"beta","display_name":"Beta"}]"#;

#[tokio::test]
async fn declined_workspace_switch_keeps_active_session() -> Result<(), Box<dyn std::error::Error>>
{
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    assert_workspace_switch_failure(
        "503 Service Unavailable",
        "Could not load workspace 'beta'. Unable to complete request — see kerm-chat.log for details.",
    )
    .await?;
    assert_workspace_switch_failure("401 Unauthorized", "Access denied to workspace 'beta'.").await
}

#[tokio::test]
async fn forbidden_workspace_switch_names_the_target() -> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    assert_workspace_switch_failure("403 Forbidden", "Access denied to workspace 'beta'.").await
}

const SWITCH_CHANNEL: Uuid = Uuid::from_u128(55);
const SWITCH_TYPING_USER: Uuid = Uuid::from_u128(58);

struct WorkspaceFailureFixture {
    _dir: TempDir,
    ctx: RuntimeContext,
    state: AppState,
    rx: mpsc::Receiver<Action>,
    rt_rx: mpsc::Receiver<kerm_chat_rt::RealtimeCommand>,
    root_hits: Arc<AtomicUsize>,
    target_hits: Arc<AtomicUsize>,
}

impl WorkspaceFailureFixture {
    fn new(status: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let discovery = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{SWITCH_SERVERS}",
            SWITCH_SERVERS.len()
        );
        let denied = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let (root, root_hits) = spawn_counting_http_server(&discovery, Duration::ZERO)?;
        let (target, target_hits) = spawn_counting_http_server(&denied, Duration::ZERO)?;
        let token = BearerToken::parse("fixture-token")?;
        let api = ChatClient::with_resolver(&token, HostResolver::with_overrides(root, target))?
            .with_retry_policy(kerm_chat_api::RetryPolicy::disabled());
        let (tx, rx) = mpsc::channel(8);
        let (rt_tx, rt_rx) = mpsc::channel(4);
        let (dir, mut ctx) = test_runtime_context(api, tx)?;
        ctx.user_config.workspace = Some("acme".to_owned());
        ctx.store.save_service_config(&ctx.user_config)?;
        ctx.realtime = Some(super::context::RealtimeHandle::stub(rt_tx));
        let mut state = AppState::new(ThemePreset::Kerm);
        state.servers = serde_json::from_str(SWITCH_SERVERS)?;
        state.load_status = crate::state::LoadStatus::Ready;
        state.active_channel_id = Some(SWITCH_CHANNEL);
        state.connection_state = kerm_chat_rt::ConnectionState::Connected;
        state.stream.buffer.posts = serde_json::from_value(serde_json::json!([{
            "id": Uuid::from_u128(56), "channel_id": SWITCH_CHANNEL, "user_id": Uuid::from_u128(57),
            "message": "Acme history", "create_at": 100_u64
        }]))?;
        Ok(Self {
            _dir: dir,
            ctx,
            state,
            rx,
            rt_rx,
            root_hits,
            target_hits,
        })
    }

    fn dispatch(&mut self, action: Action) {
        let effects = crate::action::reduce(&mut self.state, action);
        super::effects::dispatch_effects(None, &mut self.ctx, &self.state, effects);
    }

    fn verify_active_workspace(&self, generation: u64) {
        assert_eq!(self.ctx.user_config.workspace.as_deref(), Some("acme"));
        assert_eq!(
            self.state
                .active_server()
                .map(|server| server.name.as_str()),
            Some("acme")
        );
        assert_eq!(self.state.active_channel_id, Some(SWITCH_CHANNEL));
        assert_eq!(self.state.workspace_generation, generation);
        assert_eq!(
            self.state
                .stream
                .buffer
                .posts
                .first()
                .map(|post| post.message.as_str()),
            Some("Acme history")
        );
        assert!(matches!(self.state.screen, crate::state::Screen::Chat));
        assert!(self.state.typing.contains(
            kerm_chat_core::typing::TypingScope::channel(SWITCH_CHANNEL),
            &SWITCH_TYPING_USER
        ));
        assert!(self.ctx.realtime.is_some());
    }

    fn verify_failure(&self, expected_banner: &str) -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(self.root_hits.load(Ordering::SeqCst), 1);
        assert!(self.target_hits.load(Ordering::SeqCst) > 0);
        let banner = self
            .state
            .banner
            .as_ref()
            .ok_or("workspace failure banner")?;
        assert_eq!(banner.kind, crate::state::BannerKind::Error);
        assert_eq!(banner.text, expected_banner);
        Ok(())
    }
}

async fn assert_workspace_switch_failure(
    status: &str,
    expected_banner: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = WorkspaceFailureFixture::new(status)?;
    let generation = fixture.state.workspace_generation;
    fixture.state.composer.insert_str("/ws beta");
    fixture.dispatch(Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)));
    let pending_preference = fixture.ctx.store.load_config().workspace;

    let typing = |user_id| Action::Realtime {
        generation,
        event: kerm_chat_rt::RealtimeEvent::Typing {
            channel_id: SWITCH_CHANNEL,
            parent_id: None,
            user_id,
        },
    };
    fixture.dispatch(typing(SWITCH_TYPING_USER));
    let failure = timeout(Duration::from_secs(2), fixture.rx.recv())
        .await?
        .ok_or("switch outcome")?;
    fixture.dispatch(failure);
    let later_user = Uuid::from_u128(59);
    fixture.dispatch(typing(later_user));
    assert!(fixture.state.typing.contains(
        kerm_chat_core::typing::TypingScope::channel(SWITCH_CHANNEL),
        &later_user
    ));
    let preference = fixture.ctx.store.load_config().workspace;
    super::session_effects::send_realtime_cmd(
        &fixture.ctx,
        kerm_chat_rt::RealtimeCommand::WatchChannel {
            subdomain: Subdomain::parse("acme")?,
            channel_id: SWITCH_CHANNEL,
        },
    );
    let watch = fixture.rt_rx.try_recv();

    assert_eq!(pending_preference.as_deref(), Some("acme"));
    assert_eq!(preference.as_deref(), Some("acme"));
    assert!(matches!(
        watch,
        Ok(kerm_chat_rt::RealtimeCommand::WatchChannel {
            channel_id: SWITCH_CHANNEL,
            ..
        })
    ));
    fixture.verify_active_workspace(generation);
    fixture.verify_failure(expected_banner)
}

#[tokio::test]
async fn workspace_switch_account_discovery_unauthorized_opens_onboarding()
-> Result<(), Box<dyn std::error::Error>> {
    let response = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (root, hits) = spawn_counting_http_server(response, Duration::ZERO)?;
    let (tx, mut rx) = mpsc::channel(4);
    let (_dir, ctx) = test_runtime_context(make_api(root)?, tx)?;
    let mut state = AppState::new(ThemePreset::Kerm);
    state.servers = serde_json::from_str(SWITCH_SERVERS)?;
    state.workspace_switch_request_id = 1;

    super::session_effects::handle_switch_workspace(&ctx, Subdomain::parse("beta")?, 1);
    let failure = timeout(Duration::from_secs(2), rx.recv())
        .await?
        .ok_or("switch outcome")?;
    let effects = crate::action::reduce(&mut state, failure);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert_eq!(
        effects,
        [crate::action::Effect::Session(SessionEffect::StopRealtime)]
    );
    assert!(matches!(state.screen, crate::state::Screen::Onboarding(_)));
    Ok(())
}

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
async fn spawn_coalesced_cancels_pending_work_when_run_once_reports_auth_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let coalescer = RefreshCoalescer::<u32>::default();
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let release = Arc::new(tokio::sync::Notify::new());
    let (done_tx, mut done_rx) = mpsc::channel(4);
    let started_tx = Arc::new(std::sync::Mutex::new(Some(started_tx)));

    coalescer.spawn_coalesced(1, {
        let release = Arc::clone(&release);
        let done_tx = done_tx.clone();
        move |job| {
            let started_tx = Arc::clone(&started_tx);
            let release = Arc::clone(&release);
            let done_tx = done_tx.clone();
            async move {
                if let Ok(mut slot) = started_tx.lock()
                    && let Some(tx) = slot.take()
                {
                    assert!(tx.send(()).is_ok());
                }
                release.notified().await;
                assert!(done_tx.send(job).await.is_ok());
                true
            }
        }
    });

    timeout(Duration::from_secs(2), started_rx).await??;

    // Queue a second job while job 1 is still in-flight.
    coalescer.spawn_coalesced(2, move |job| {
        let done_tx = done_tx.clone();
        async move {
            assert!(done_tx.send(job).await.is_ok());
            false
        }
    });

    // Release job 1, which reports auth failure (`true`) and must cancel queued job 2.
    release.notify_one();

    let first = timeout(Duration::from_secs(2), done_rx.recv()).await?;
    assert_eq!(first, Some(1));
    let second = timeout(Duration::from_secs(2), done_rx.recv()).await?;
    assert_eq!(second, None);
    assert_eq!(coalescer.try_start_or_queue(3), Some(3));
    Ok(())
}

#[test]
fn map_terminal_event_ignores_key_release_and_forwards_press_and_repeat() {
    let mut state = AppState::new(ThemePreset::Kerm);
    let mut release = KeyEvent::new(KeyCode::Char('a'), Modifiers::NONE);
    release.kind = KeyEventKind::Release;
    assert!(matches!(
        map_terminal_event(Some(Ok(Event::Key(release))), &mut state),
        LoopEvent::Ignore
    ));

    let mut repeat = KeyEvent::new(KeyCode::Char('a'), Modifiers::NONE);
    repeat.kind = KeyEventKind::Repeat;
    assert!(matches!(
        map_terminal_event(Some(Ok(Event::Key(repeat))), &mut state),
        LoopEvent::Action(Action::Key(_))
    ));

    let press = KeyEvent::new(KeyCode::Char('a'), Modifiers::NONE);
    assert!(matches!(
        map_terminal_event(Some(Ok(Event::Key(press))), &mut state),
        LoopEvent::Action(Action::Key(_))
    ));
}

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn spawn_401_test_context() -> TestResult<(TempDir, RuntimeContext, mpsc::Receiver<Action>)> {
    let body = r#"{"result":"error","error":{"code":"not_authorized","description":"Expired"}}"#;
    let resp: &'static str = Box::leak(
        format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_boxed_str(),
    );
    let (url, _) = spawn_counting_http_server(resp, Duration::ZERO)?;
    let api = make_api(url)?;
    let (tx, rx) = mpsc::channel(16);
    let (dir, ctx) = test_runtime_context(api, tx)?;
    Ok((dir, ctx, rx))
}

async fn recv_action(
    rx: &mut mpsc::Receiver<Action>,
) -> Result<Option<Action>, Box<dyn std::error::Error>> {
    Ok(timeout(Duration::from_secs(2), rx.recv()).await?)
}

#[tokio::test]
async fn background_tasks_route_401_unauthorized_to_auth_failed()
-> Result<(), Box<dyn std::error::Error>> {
    let (_dir, ctx, mut rx) = spawn_401_test_context()?;
    let sub = Subdomain::parse("acme")?;
    let (team_id, ch_id, post_id) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));

    spawn_refresh_channels(
        &ctx,
        RefreshChannelsParams {
            generation: 1,
            subdomain: sub.clone(),
            team_id,
            me_id: None,
        },
        &HashSet::new(),
    );
    assert!(matches!(
        recv_action(&mut rx).await?,
        Some(Action::Workspace(WorkspaceAction::AuthFailed { .. }))
    ));

    spawn_refresh_statuses(&ctx, 1, sub.clone(), vec![Uuid::from_u128(9)]);
    assert!(matches!(
        recv_action(&mut rx).await?,
        Some(Action::Workspace(WorkspaceAction::AuthFailed { .. }))
    ));

    spawn_mark_viewed(&ctx, 1, sub.clone(), ch_id, post_id);
    assert!(matches!(
        recv_action(&mut rx).await?,
        Some(Action::Workspace(WorkspaceAction::MarkViewedFailed { .. }))
    ));
    assert!(matches!(
        recv_action(&mut rx).await?,
        Some(Action::Workspace(WorkspaceAction::AuthFailed { .. }))
    ));

    spawn_mark_thread_read(
        &ctx,
        MarkThreadReadParams {
            generation: 1,
            subdomain: sub,
            team_id,
            thread_id: post_id,
            timestamp_ms: 1_700_000_000_000,
            surface_errors: false,
        },
    );
    assert!(matches!(
        recv_action(&mut rx).await?,
        Some(Action::Workspace(WorkspaceAction::AuthFailed {
            generation: 1,
            ..
        }))
    ));
    Ok(())
}

#[tokio::test]
async fn rapid_post_refresh_burst_coalesces_to_at_most_two_requests()
-> Result<(), Box<dyn std::error::Error>> {
    let body = r#"{"order":[],"posts":{},"next_post_id":"","prev_post_id":"","has_next":false}"#;
    let resp: &'static str = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_boxed_str(),
    );
    let (url, hits) = spawn_counting_http_server(resp, Duration::from_millis(40))?;
    let api = make_api(url)?;
    let (tx, mut rx) = mpsc::channel(32);
    let (_dir, ctx) = test_runtime_context(api, tx)?;
    let sub = Subdomain::parse("acme")?;
    let ch_id = Uuid::from_u128(42);
    let known = HashSet::new();

    for req_id in 1..=10_u64 {
        spawn_load_posts(
            &ctx,
            PostLoadParams {
                generation: 1,
                subdomain: sub.clone(),
                channel_id: ch_id,
                cursor: kerm_chat_api::PostPageCursor::Latest,
                request_id: req_id,
                reset_scroll: false,
            },
            &known,
        );
    }

    let mut received_ids = Vec::new();
    timeout(Duration::from_secs(2), async {
        while let Some(act) = rx.recv().await {
            if let Action::Post(PostAction::ChannelLoaded { request_id, .. }) = act {
                received_ids.push(request_id);
                if request_id == 10 {
                    break;
                }
            }
        }
    })
    .await?;

    assert!(received_ids.contains(&10));
    assert!(hits.load(Ordering::SeqCst) <= 2);
    Ok(())
}

#[tokio::test]
async fn overlapping_status_refreshes_run_trailing_second_request()
-> Result<(), Box<dyn std::error::Error>> {
    let body = "[]";
    let resp: &'static str = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .into_boxed_str(),
    );
    let (url, hits) = spawn_counting_http_server(resp, Duration::from_millis(50))?;
    let api = make_api(url)?;
    let (tx, mut rx) = mpsc::channel(16);
    let (_dir, ctx) = test_runtime_context(api, tx)?;
    let sub = Subdomain::parse("acme")?;
    let uid = Uuid::from_u128(77);

    spawn_refresh_statuses(&ctx, 1, sub.clone(), vec![uid]);
    spawn_refresh_statuses(&ctx, 1, sub.clone(), vec![uid]);
    spawn_refresh_statuses(&ctx, 1, sub, vec![uid]);

    let mut completed = 0_usize;
    timeout(Duration::from_secs(2), async {
        while let Some(act) = rx.recv().await {
            if matches!(
                act,
                Action::Workspace(WorkspaceAction::StatusesRefreshed { .. })
            ) {
                completed += 1;
                if completed >= 2 {
                    break;
                }
            }
        }
    })
    .await?;

    assert_eq!(completed, 2);
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    Ok(())
}

#[test]
fn collect_chat_line_tails_preserves_rendered_header_and_messages_inside_draw()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: kerm_chat_api::models::channel::Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    state.channels = vec![ch];
    state.active_channel_id = Some(state.channels[0].id);
    state.load_status = crate::state::LoadStatus::Ready;
    state.rebuild_sidebar();

    let backend = ratatui::backend::TestBackend::new(80, 24);
    let mut terminal = ratatui::Terminal::new(backend)?;
    let mut tails = Vec::new();
    terminal.draw(|frame| {
        crate::ui::draw(frame, &state);
        super::collect_chat_line_tails(frame.buffer_mut(), &state, &mut tails);
    })?;

    let rect = state.layout.get().messages;
    // Surface-painted Kerm header row emits BCE EL tail past `# General` with surface_input bg.
    let kerm_header_tail = tails.iter().find(|t| t.y == rect.y);
    assert!(
        kerm_header_tail
            .is_some_and(|t| t.x > rect.x + 8 && Some(t.bg) == state.theme.surface_input),
        "Kerm header tail must start past '# General' with surface_input bg, got {kerm_header_tail:?} (rect.x={})",
        rect.x
    );

    // Transparent / NO_COLOR mode emits EL tail past `# General` with Color::Reset bg.
    state.theme = kerm_tui::Theme::monochrome();
    tails.clear();
    terminal.draw(|frame| {
        crate::ui::draw(frame, &state);
        super::collect_chat_line_tails(frame.buffer_mut(), &state, &mut tails);
    })?;
    let header_tail = tails.iter().find(|t| t.y == rect.y).map(|t| t.x);
    assert!(
        header_tail.is_some_and(|x| x > rect.x + 8),
        "header tail must start past '# General', got {header_tail:?} (rect.x={})",
        rect.x
    );
    Ok(())
}

#[tokio::test]
async fn dispatch_effects_routes_thread_media_and_watch_channel()
-> Result<(), Box<dyn std::error::Error>> {
    let resp = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 18\r\nConnection: close\r\n\r\nhello preview text";
    let (url, _hits) = spawn_counting_http_server(resp, Duration::from_millis(0))?;
    let (tx, mut rx) = mpsc::channel(16);
    let (rt_cmd_tx, mut rt_cmd_rx) = mpsc::channel(4);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;
    ctx.realtime = Some(super::context::RealtimeHandle::stub(rt_cmd_tx));
    let (sub, ch_id) = (Subdomain::parse("acme")?, Uuid::from_u128(55));
    let effects = vec![
        crate::action::Effect::Session(SessionEffect::WatchChannel {
            subdomain: sub.clone(),
            channel_id: ch_id,
        }),
        crate::action::Effect::Media(MediaEffect::LoadPreview {
            generation: 1,
            request_id: 9,
            subdomain: sub,
            has_image_proxy: false,
            source: crate::state::PreviewSource::Attachment {
                file_id: "file-1".to_owned(),
                filename: "note.txt".to_owned(),
                declared_size: Some(18),
                is_text: true,
                is_markdown: false,
            },
        }),
    ];
    super::effects::dispatch_effects(None, &mut ctx, &AppState::new(ThemePreset::Kerm), effects);

    let cmd = timeout(Duration::from_secs(2), rt_cmd_rx.recv()).await?;
    assert!(matches!(
        cmd,
        Some(kerm_chat_rt::RealtimeCommand::WatchChannel { channel_id, .. }) if channel_id == ch_id
    ));
    let act = timeout(Duration::from_secs(2), rx.recv()).await?;
    assert!(matches!(
        act,
        Some(Action::Media(MediaAction::PreviewLoaded {
            request_id: 9,
            content: crate::state::MediaPreviewContent::Text {
                ref raw,
                truncated: false,
                ..
            }
        })) if raw == "hello preview text"
    ));
    Ok(())
}

async fn load_test_text_preview(
    body: &'static str,
    declared_size: Option<u64>,
) -> Result<Option<Action>, Box<dyn std::error::Error>> {
    let (url, _hits) = spawn_counting_http_server(body, Duration::from_millis(0))?;
    let (tx, mut rx) = mpsc::channel(4);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;
    let sub = Subdomain::parse("acme")?;
    super::effects::dispatch_effects(
        None,
        &mut ctx,
        &AppState::new(ThemePreset::Kerm),
        vec![crate::action::Effect::Media(MediaEffect::LoadPreview {
            generation: 1,
            request_id: 10,
            subdomain: sub,
            has_image_proxy: false,
            source: crate::state::PreviewSource::Attachment {
                file_id: "file-test".to_owned(),
                filename: "sample.txt".to_owned(),
                declared_size,
                is_text: true,
                is_markdown: false,
            },
        })],
    );
    Ok(timeout(Duration::from_secs(2), rx.recv()).await?)
}

#[tokio::test]
async fn text_preview_rejects_nul_binary_payload() -> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let resp = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 9\r\nConnection: close\r\n\r\nabc\0defgh";
    let act = load_test_text_preview(resp, Some(9)).await?;
    let expected = rust_i18n::t!("media.preview_binary").into_owned();
    assert!(matches!(
        act,
        Some(Action::Media(MediaAction::PreviewLoaded {
            request_id: 10,
            content: crate::state::MediaPreviewContent::Error(ref msg),
        })) if msg == &expected
    ));
    Ok(())
}

#[tokio::test]
async fn text_preview_flags_truncated_payload() -> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_core::attachments::MAX_TEXT_PREVIEW_BYTES;

    let resp = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 12\r\nConnection: close\r\n\r\nlarge prefix";
    let act = load_test_text_preview(resp, Some(MAX_TEXT_PREVIEW_BYTES as u64 + 1024)).await?;
    assert!(matches!(
        act,
        Some(Action::Media(MediaAction::PreviewLoaded {
            request_id: 10,
            content: crate::state::MediaPreviewContent::Text {
                ref raw,
                scroll: 0,
                scroll_x: 0,
                is_markdown: false,
                truncated: true,
            },
        })) if raw == "large prefix"
    ));
    Ok(())
}

#[test]
fn coalesce_wheel_burst_merges_same_direction_skips_ignored_and_preserves_next_event() {
    use std::collections::VecDeque;

    use kerm_tui::{
        TerminalEvent,
        event::{KeyCode, KeyEvent, Modifiers, MouseEvent, MouseEventKind},
    };
    use ratatui::layout::Rect;

    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = crate::state::LoadStatus::Ready;
    state.stream.last_max_scroll.set(100);
    let mut regions = state.layout.get();
    regions.messages = Rect::new(0, 0, 80, 20);
    regions.messages_stream = Rect::new(0, 0, 80, 20);
    state.layout.set(regions);

    let scroll_up = MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: 10,
        row: 5,
        modifiers: Modifiers::NONE,
    };
    let mut queue = VecDeque::from([
        TerminalEvent::Ignore,
        TerminalEvent::Mouse(scroll_up),
        TerminalEvent::Mouse(scroll_up),
        TerminalEvent::Key(KeyEvent::new(KeyCode::Char('x'), Modifiers::NONE)),
    ]);

    let mut effects = Vec::new();
    let pending = super::coalesce_wheel_burst(
        &mut state,
        &mut effects,
        Some(MouseEventKind::ScrollUp),
        || queue.pop_front(),
    );

    assert_eq!(state.stream.scroll_from_bottom.get(), 6);
    assert!(matches!(
        pending,
        Some(LoopEvent::Action(Action::Key(key))) if key.code == KeyCode::Char('x')
    ));
    assert_eq!(queue, VecDeque::new());
}

#[test]
fn coalesce_wheel_burst_caps_steps_per_frame() {
    use std::collections::VecDeque;

    use kerm_tui::{
        TerminalEvent,
        event::{Modifiers, MouseEvent, MouseEventKind},
    };
    use ratatui::layout::Rect;

    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = crate::state::LoadStatus::Ready;
    state.stream.last_max_scroll.set(100);
    let mut regions = state.layout.get();
    regions.messages = Rect::new(0, 0, 80, 20);
    regions.messages_stream = Rect::new(0, 0, 80, 20);
    state.layout.set(regions);

    let scroll_up = MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: 10,
        row: 5,
        modifiers: Modifiers::NONE,
    };
    let mut queue = VecDeque::from(vec![TerminalEvent::Mouse(scroll_up); 10]);

    let mut effects = Vec::new();
    let pending = super::coalesce_wheel_burst(
        &mut state,
        &mut effects,
        Some(MouseEventKind::ScrollUp),
        || queue.pop_front(),
    );

    assert!(pending.is_none());
    assert_eq!(queue.len(), 10 - kerm_tui::MAX_WHEEL_STEPS_PER_FRAME);
}

#[tokio::test(start_paused = true)]
async fn ui_tick_timer_resets_after_idle_and_waits_full_interval_without_burst() {
    let period = Duration::from_millis(60);
    let mut timer = super::context::UiTickTimer::with_period(period);
    // Simulate idle time spanning multiple periods while needs_tick == false
    let _ = timer.sync(false);
    tokio::time::advance(period * 3).await;

    // Transitioning idle -> active must reset the interval (no 0ms burst)
    let interval = timer.sync(true);
    let start = tokio::time::Instant::now();
    assert!(
        timeout(Duration::from_millis(20), interval.tick())
            .await
            .is_err(),
        "tick must not burst immediately after an idle period"
    );

    // First and second ticks each wait a full period (no accumulated burst)
    let _ = interval.tick().await;
    assert_eq!(start.elapsed(), period, "first tick must wait one period");
    let _ = interval.tick().await;
    assert_eq!(
        start.elapsed(),
        period * 2,
        "second tick must wait a second full period"
    );
}

#[test]
fn collect_frame_fixes_clears_search_modal_interior_without_touching_right_border() {
    use ratatui::{buffer::Buffer, layout::Rect};

    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = crate::state::LoadStatus::Ready;
    state.overlay = crate::state::Overlay::Search(Box::new(
        crate::state::SearchModalState::open_search("release", &state.theme, &state.keymap.common),
    ));
    let modal = Rect::new(3, 2, 74, 20);
    let mut regions = state.layout.get();
    regions.overlay_modal = modal;
    state.layout.set(regions);

    let buf = Buffer::empty(Rect::new(0, 0, 80, 24));
    let fixes = super::collect_frame_fixes(&buf, &state);
    assert_eq!(fixes.line_tails, Vec::new());
    assert!(fixes.split_reanchors.is_empty());
    assert_eq!(fixes.interior_clears.len(), 18);
    assert!(
        fixes
            .interior_clears
            .iter()
            .all(|c| c.x + c.count == modal.right() - 1)
    );
    assert_eq!(fixes.modal_borders.len(), 18);
    assert!(fixes.modal_borders.iter().all(|b| b.x == modal.right() - 1));
}

fn spawn_routed_http_server(
    handler: impl Fn(&str) -> String + Send + Sync + 'static,
) -> Result<Url, std::io::Error> {
    let std_listener = StdTcpListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let addr = std_listener.local_addr()?;
    let listener = TcpListener::from_std(std_listener)?;
    tokio::spawn(async move {
        while let Ok(req) = Request::read(&listener).await {
            let response = handler(req.line.trim_end());
            drop(req.write_raw_response(response.as_bytes()).await);
        }
    });
    Url::parse(&format!("http://{addr}")).map_err(std::io::Error::other)
}

struct Operation403Fixture {
    _dir: TempDir,
    ctx: RuntimeContext,
    state: AppState,
    rx: mpsc::Receiver<Action>,
    rt_rx: mpsc::Receiver<kerm_chat_rt::RealtimeCommand>,
    ch_id: Uuid,
}

fn spawn_operation_403_server(ch_id: Uuid, author_id: Uuid) -> Result<Url, std::io::Error> {
    let post_id = Uuid::from_u128(102);
    let posts_body = serde_json::json!({
        "order": [post_id],
        "posts": {
            post_id.to_string(): {
                "id": post_id, "channel_id": ch_id, "user_id": author_id,
                "message": "Still working after 403", "create_at": 200_u64
            }
        },
        "next_post_id": "", "prev_post_id": "", "has_next": false
    })
    .to_string();
    let forbidden_body = r#"{"id":"api.post.create_post.permissions.app_error","message":"You do not have the appropriate permissions."}"#;
    spawn_routed_http_server(move |request_line| {
        if request_line.starts_with("POST ") || request_line.contains("/files/") {
            format!(
                "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{forbidden_body}",
                forbidden_body.len()
            )
        } else {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{posts_body}",
                posts_body.len()
            )
        }
    })
}

fn setup_operation_403_fixture() -> Result<Operation403Fixture, Box<dyn std::error::Error>> {
    let (ch_id, author_id) = (Uuid::from_u128(101), Uuid::from_u128(103));
    let url = spawn_operation_403_server(ch_id, author_id)?;
    let (tx, rx) = mpsc::channel(16);
    let (rt_tx, rt_rx) = mpsc::channel(4);
    let (dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;
    ctx.realtime = Some(super::context::RealtimeHandle::stub(rt_tx));
    let mut state = AppState::new(ThemePreset::Kerm);
    state.servers = serde_json::from_str(SWITCH_SERVERS)?;
    state.load_status = crate::state::LoadStatus::Ready;
    state.active_channel_id = Some(ch_id);
    state.posts_request_id = 1;
    state.connection_state = kerm_chat_rt::ConnectionState::Connected;
    state.users.insert(
        author_id,
        serde_json::from_value(serde_json::json!({"id": author_id, "username": "alice"}))?,
    );
    Ok(Operation403Fixture {
        _dir: dir,
        ctx,
        state,
        rx,
        rt_rx,
        ch_id,
    })
}

fn assert_403_banner(state: &AppState) -> Result<(), Box<dyn std::error::Error>> {
    let banner = state.banner.as_ref().ok_or("expected 403 banner")?;
    assert_eq!(banner.kind, crate::state::BannerKind::Error);
    assert!(banner.text.contains("HTTP 403"));
    assert!(
        banner
            .text
            .contains("You do not have the appropriate permissions.")
    );
    assert!(!banner.text.contains("scope"));
    Ok(())
}

async fn assert_403_effect_keeps_session(
    fixture: &mut Operation403Fixture,
    effect: crate::action::Effect,
) -> Result<(), Box<dyn std::error::Error>> {
    let generation = fixture.state.workspace_generation;
    fixture.state.banner = None;
    super::effects::dispatch_effects(None, &mut fixture.ctx, &fixture.state, vec![effect]);
    let action = recv_action(&mut fixture.rx)
        .await?
        .ok_or("expected action for 403 operation")?;
    assert!(!matches!(
        action,
        Action::Workspace(WorkspaceAction::AuthFailed { .. })
    ));
    let effects = crate::action::reduce(&mut fixture.state, action);
    assert!(!effects.contains(&crate::action::Effect::Session(SessionEffect::StopRealtime)));
    super::effects::dispatch_effects(None, &mut fixture.ctx, &fixture.state, effects);
    assert!(matches!(fixture.state.screen, crate::state::Screen::Chat));
    assert_eq!(fixture.state.workspace_generation, generation);
    assert!(fixture.ctx.realtime.is_some());
    assert_403_banner(&fixture.state)
}

async fn assert_session_still_works(
    fixture: &mut Operation403Fixture,
    subdomain: Subdomain,
) -> Result<(), Box<dyn std::error::Error>> {
    let (generation, ch_id, typing_user) = (
        fixture.state.workspace_generation,
        fixture.ch_id,
        Uuid::from_u128(104),
    );
    let rt_action = Action::Realtime {
        generation,
        event: kerm_chat_rt::RealtimeEvent::Typing {
            channel_id: ch_id,
            parent_id: None,
            user_id: typing_user,
        },
    };
    let rt_effects = crate::action::reduce(&mut fixture.state, rt_action);
    super::effects::dispatch_effects(None, &mut fixture.ctx, &fixture.state, rt_effects);
    assert!(fixture.state.typing.contains(
        kerm_chat_core::typing::TypingScope::channel(ch_id),
        &typing_user
    ));
    assert!(fixture.rt_rx.try_recv().is_err());

    let load = crate::action::Effect::Query(QueryEffect::LoadChannelPosts(PostLoadParams {
        generation,
        subdomain,
        channel_id: ch_id,
        cursor: kerm_chat_api::PostPageCursor::Latest,
        request_id: 1,
        reset_scroll: true,
    }));
    super::effects::dispatch_effects(None, &mut fixture.ctx, &fixture.state, vec![load]);
    let load_action = recv_action(&mut fixture.rx)
        .await?
        .ok_or("expected ChannelLoaded")?;
    let load_effects = crate::action::reduce(&mut fixture.state, load_action);
    super::effects::dispatch_effects(None, &mut fixture.ctx, &fixture.state, load_effects);
    let first_msg = fixture
        .state
        .stream
        .buffer
        .posts
        .first()
        .map(|p| p.message.as_str());
    assert_eq!(first_msg, Some("Still working after 403"));
    Ok(())
}

#[tokio::test]
async fn operation_403_keeps_chat_session_and_realtime_active()
-> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = setup_operation_403_fixture()?;
    let (generation, ch_id) = (fixture.state.workspace_generation, fixture.ch_id);
    let subdomain = Subdomain::parse("acme")?;

    let send_effect = crate::action::Effect::Post(crate::action::PostEffect::SendMessage {
        generation,
        subdomain: subdomain.clone(),
        channel_id: ch_id,
        message: "hello".to_owned(),
        priority: None,
        draft_policy: crate::action::DraftClearPolicy::Keep,
    });
    assert_403_effect_keeps_session(&mut fixture, send_effect).await?;
    let file_effect =
        crate::action::Effect::Media(MediaEffect::DownloadAttachment(DownloadAttachmentParams {
            generation,
            subdomain: subdomain.clone(),
            file_id: "file-403".to_owned(),
            filename: "secret.pdf".to_owned(),
            open_after: false,
        }));
    assert_403_effect_keeps_session(&mut fixture, file_effect).await?;
    assert_session_still_works(&mut fixture, subdomain).await
}

#[tokio::test]
async fn active_session_401_routes_to_onboarding_and_stops_realtime()
-> Result<(), Box<dyn std::error::Error>> {
    let (_dir, mut ctx, mut rx) = spawn_401_test_context()?;
    let (rt_tx, _rt_rx) = mpsc::channel(4);
    ctx.realtime = Some(super::context::RealtimeHandle::stub(rt_tx));
    let mut state = AppState::new(ThemePreset::Kerm);
    let generation = state.workspace_generation;

    super::effects::dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![crate::action::Effect::Post(
            crate::action::PostEffect::SendMessage {
                generation,
                subdomain: Subdomain::parse("acme")?,
                channel_id: Uuid::from_u128(101),
                message: "hello".to_owned(),
                priority: None,
                draft_policy: crate::action::DraftClearPolicy::Keep,
            },
        )],
    );
    let action = recv_action(&mut rx)
        .await?
        .ok_or("expected AuthFailed action for 401")?;
    assert!(matches!(
        action,
        Action::Workspace(WorkspaceAction::AuthFailed { .. })
    ));
    let effects = crate::action::reduce(&mut state, action);
    assert_eq!(
        effects,
        [crate::action::Effect::Session(SessionEffect::StopRealtime)]
    );
    assert!(matches!(state.screen, crate::state::Screen::Onboarding(_)));
    Ok(())
}

#[tokio::test]
async fn initial_workspace_load_401_and_403_route_to_onboarding_with_token_diagnostics()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let cases = [
        (
            "401 Unauthorized",
            r#"{"result":"error","error":{"code":"not_authorized","description":"Invalid token"}}"#,
            "Token rejected (HTTP 401)",
        ),
        (
            "403 Forbidden",
            r#"{"result":"error","error":{"code":"not_authorized","description":"Missing kchat scope"}}"#,
            "missing required kChat scope",
        ),
    ];

    for (status, body, expected_snippet) in cases {
        let resp = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (url, _) = spawn_counting_http_server(&resp, Duration::ZERO)?;
        let (tx, mut rx) = mpsc::channel(4);
        let mut state = AppState::new(ThemePreset::Kerm);
        let generation = state.workspace_generation;

        super::session_effects::spawn_workspace_load(
            make_api(url)?,
            None,
            "/tmp/.env".to_owned(),
            generation,
            tx,
        );
        let action = recv_action(&mut rx)
            .await?
            .ok_or("expected startup auth outcome")?;
        assert!(
            matches!(
                &action,
                Action::Workspace(WorkspaceAction::AuthFailed { reason, .. })
                    if reason.contains(expected_snippet)
            ),
            "expected AuthFailed containing {expected_snippet:?}, got {action:?}"
        );
        let _effects = crate::action::reduce(&mut state, action);
        assert!(matches!(state.screen, crate::state::Screen::Onboarding(_)));
    }
    Ok(())
}

#[tokio::test]
async fn background_tasks_do_not_emit_auth_failed_on_403_forbidden()
-> Result<(), Box<dyn std::error::Error>> {
    let body = r#"{"id":"api.context.permissions.app_error","message":"Permission denied"}"#;
    let resp = format!(
        "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let (url, _) = spawn_counting_http_server(&resp, Duration::ZERO)?;
    let (tx, mut rx) = mpsc::channel(16);
    let (_dir, ctx) = test_runtime_context(make_api(url)?, tx)?;
    let sub = Subdomain::parse("acme")?;
    let (team_id, ch_id, post_id) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));

    spawn_refresh_channels(
        &ctx,
        RefreshChannelsParams {
            generation: 1,
            subdomain: sub.clone(),
            team_id,
            me_id: None,
        },
        &HashSet::new(),
    );
    spawn_refresh_statuses(&ctx, 1, sub.clone(), vec![Uuid::from_u128(9)]);
    spawn_mark_viewed(&ctx, 1, sub.clone(), ch_id, post_id);
    spawn_mark_thread_read(
        &ctx,
        MarkThreadReadParams {
            generation: 1,
            subdomain: sub,
            team_id,
            thread_id: post_id,
            timestamp_ms: 1_700_000_000_000,
            surface_errors: false,
        },
    );

    // `spawn_mark_viewed` emits `MarkViewedFailed`, while none of the tasks may emit `AuthFailed`.
    let action = recv_action(&mut rx)
        .await?
        .ok_or("expected MarkViewedFailed")?;
    assert!(matches!(
        action,
        Action::Workspace(WorkspaceAction::MarkViewedFailed { .. })
    ));
    assert!(
        timeout(Duration::from_millis(150), rx.recv())
            .await
            .is_err(),
        "background tasks must not emit AuthFailed on HTTP 403"
    );
    Ok(())
}

fn minimal_account_b_snapshot() -> Result<crate::action::WorkspaceSnapshot, serde_json::Error> {
    let me: kerm_chat_api::models::user::CurrentUser = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440099","user_id":42,"username":"account_b"}"#,
    )?;
    let server: kerm_chat_api::models::server::Server = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440000","name":"acme","display_name":"Acme","team_id":"550e8400-e29b-41d4-a716-446655440000"}"#,
    )?;
    Ok(crate::action::WorkspaceSnapshot {
        servers: vec![server],
        active_server_idx: 0,
        me,
        channels: Vec::new(),
        members: Vec::new(),
        categories: Vec::new(),
        category_order: Vec::new(),
        users: Vec::new(),
        statuses: std::collections::HashMap::new(),
        unread_threads_totals: UnreadThreadsTotals::default(),
        drafts: Vec::new(),
        scheduled_posts: Vec::new(),
        flagged_post_ids: HashSet::new(),
        custom_emojis: Vec::new(),
        server_commands: Vec::new(),
        reminder_custom_date: true,
        sidebar_categories_limit: None,
        show_unread_section: false,
        hidden_conversations: kerm_chat_core::sidebar::HiddenConversations::default(),
        collapse_previews: false,
        max_post_size: kerm_chat_core::DEFAULT_MAX_POST_SIZE,
        has_image_proxy: false,
        active_conferences: Vec::new(),
    })
}

#[test]
fn restart_excludes_message_bearing_commands_from_existing_history_file()
-> Result<(), Box<dyn std::error::Error>> {
    let (dir, store) = isolated_config_store()?;
    std::fs::write(
        dir.path().join("chat-history"),
        "/theme tokyo\n/me account-a secret action\n/status away\n/msg @alice account-a private dm\n/join #general\n",
    )?;

    let (mut state, _ctx, _rx) = super::init_runtime_session(
        store,
        (UserConfig::default(), kerm_tui::TuiPreferences::default()),
        (
            kerm_tui::ThemeRegistry::builtin(),
            kerm_tui::KeymapRegistry::built_in(),
        ),
        None,
        super::EndpointOverrides::default(),
    );

    let generation = state.workspace_generation;
    let _ = crate::action::reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation,
            snapshot: Box::new(minimal_account_b_snapshot()?),
        }),
    );

    let mut recalled = Vec::new();
    while let Some(entry) = state.input_history.older("") {
        recalled.push(entry);
    }
    assert_eq!(
        recalled,
        vec![
            "/join #general".to_owned(),
            "/status away".to_owned(),
            "/theme tokyo".to_owned(),
        ]
    );
    Ok(())
}

fn format_posts_list_json(posts: &[serde_json::Value]) -> String {
    let mut order = Vec::with_capacity(posts.len());
    let mut map = serde_json::Map::new();
    for post in posts.iter().rev() {
        if let Some(id) = post.get("id").and_then(serde_json::Value::as_str) {
            order.push(serde_json::Value::String(id.to_owned()));
            map.insert(id.to_owned(), post.clone());
        }
    }
    serde_json::json!({
        "order": order,
        "posts": map,
        "next_post_id": "",
        "prev_post_id": "",
        "has_next": false
    })
    .to_string()
}

fn spawn_startup_catchup_server(
    ch_id: Uuid,
    posts: Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
    requests: Arc<std::sync::Mutex<Vec<String>>>,
) -> Result<Url, std::io::Error> {
    let posts_prefix = format!("/api/v4/channels/{ch_id}/posts");
    spawn_routed_http_server(move |request_line| {
        if let Ok(mut log) = requests.lock() {
            log.push(request_line.to_owned());
        }
        let body = if request_line.contains(&posts_prefix) {
            let snapshot = posts.lock().map_or_default(|guard| guard.clone());
            format_posts_list_json(&snapshot)
        } else {
            "{}".to_owned()
        };
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    })
}

fn startup_catchup_snapshot(
    team_id: Uuid,
    ch_id: Uuid,
    me_id: Uuid,
    author_id: Uuid,
) -> Result<crate::action::WorkspaceSnapshot, serde_json::Error> {
    let server: kerm_chat_api::models::server::Server = serde_json::from_value(
        serde_json::json!({"id": team_id, "name": "acme", "display_name": "Acme", "team_id": team_id}),
    )?;
    let me: kerm_chat_api::models::user::CurrentUser = serde_json::from_value(
        serde_json::json!({"id": me_id, "user_id": 42_u64, "username": "me"}),
    )?;
    let author: kerm_chat_api::models::user::User =
        serde_json::from_value(serde_json::json!({"id": author_id, "username": "alice"}))?;
    let channel: kerm_chat_api::models::channel::Channel = serde_json::from_value(
        serde_json::json!({"id": ch_id, "team_id": team_id, "type": "O", "display_name": "General", "name": "general"}),
    )?;
    let statuses = std::collections::HashMap::from([(
        author_id,
        kerm_chat_api::models::user::PresenceState::Online,
    )]);
    Ok(crate::action::WorkspaceSnapshot {
        servers: vec![server],
        active_server_idx: 0,
        me,
        channels: vec![channel],
        members: Vec::new(),
        categories: Vec::new(),
        category_order: Vec::new(),
        unread_threads_totals: UnreadThreadsTotals::default(),
        drafts: Vec::new(),
        scheduled_posts: Vec::new(),
        flagged_post_ids: HashSet::new(),
        custom_emojis: Vec::new(),
        server_commands: Vec::new(),
        reminder_custom_date: true,
        sidebar_categories_limit: None,
        show_unread_section: false,
        hidden_conversations: kerm_chat_core::sidebar::HiddenConversations::default(),
        collapse_previews: false,
        max_post_size: kerm_chat_core::DEFAULT_MAX_POST_SIZE,
        has_image_proxy: false,
        active_conferences: Vec::new(),
        users: vec![author],
        statuses,
    })
}

fn dispatch_without_real_ws(
    ctx: &mut RuntimeContext,
    state: &AppState,
    effects: Vec<crate::action::Effect>,
) {
    let filtered = effects
        .into_iter()
        .filter(|e| {
            !matches!(
                e,
                crate::action::Effect::Session(SessionEffect::StartRealtime { .. })
            )
        })
        .collect();
    super::effects::dispatch_effects(None, ctx, state, filtered);
}

fn startup_post_json(
    id: Uuid,
    ch_id: Uuid,
    author_id: Uuid,
    msg: &str,
    ts: u64,
) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "channel_id": ch_id,
        "user_id": author_id,
        "message": msg,
        "create_at": ts
    })
}

async fn drain_until_post_visible(
    ctx: &mut RuntimeContext,
    state: &mut AppState,
    rx: &mut mpsc::Receiver<Action>,
    expected_post_id: Uuid,
) {
    while let Ok(Some(action)) = timeout(Duration::from_millis(300), rx.recv()).await {
        let effects = crate::action::reduce(state, action);
        dispatch_without_real_ws(ctx, state, effects);
        if state
            .stream
            .buffer
            .posts
            .iter()
            .any(|p| p.id == expected_post_id)
        {
            break;
        }
    }
}

fn assert_no_unrelated_startup_traffic(requests: &std::sync::Mutex<Vec<String>>, ch_id: Uuid) {
    let recorded = requests.lock().map_or_default(|g| g.clone());
    let posts_path = format!("/api/v4/channels/{ch_id}/posts");
    let stats_path = format!("/api/v4/channels/{ch_id}/stats");
    let unrelated: Vec<&String> = recorded
        .iter()
        .filter(|req| {
            !req.contains(&posts_path)
                && !req.contains(&stats_path)
                && !req.contains("/channels/members/me/view")
        })
        .collect();
    assert!(
        unrelated.is_empty(),
        "unrelated HTTP traffic: {unrelated:?}"
    );
}

fn deliver_initial_subscription(
    ctx: &mut RuntimeContext,
    state: &mut AppState,
    generation: u64,
    team_id: Uuid,
) {
    use kerm_chat_rt::{ConnectionState, RealtimeEvent};
    for event in [
        RealtimeEvent::Connection(ConnectionState::Connecting),
        RealtimeEvent::Connection(ConnectionState::Connected),
        RealtimeEvent::Subscribed {
            channel: format!("private-team.{team_id}"),
        },
    ] {
        let effects = crate::action::reduce(state, Action::Realtime { generation, event });
        dispatch_without_real_ws(ctx, state, effects);
    }
}

#[tokio::test]
async fn first_realtime_subscription_catches_up_posts_created_after_initial_history_without_unrelated_traffic()
-> Result<(), Box<dyn std::error::Error>> {
    let (team_id, ch_id, me_id, author_id) = (
        Uuid::from_u128(200),
        Uuid::from_u128(201),
        Uuid::from_u128(202),
        Uuid::from_u128(203),
    );
    let (post1_id, post2_id) = (Uuid::from_u128(210), Uuid::from_u128(211));
    let posts = Arc::new(std::sync::Mutex::new(vec![startup_post_json(
        post1_id, ch_id, author_id, "Initial", 1_000,
    )]));
    let requests = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));

    let url = spawn_startup_catchup_server(ch_id, Arc::clone(&posts), Arc::clone(&requests))?;
    let (tx, mut rx) = mpsc::channel(16);
    let (rt_tx, _rt_rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;
    ctx.realtime = Some(super::context::RealtimeHandle::stub(rt_tx));

    let mut state = AppState::new(ThemePreset::Kerm);
    let generation = state.workspace_generation;
    let init_effects = crate::action::reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation,
            snapshot: Box::new(startup_catchup_snapshot(team_id, ch_id, me_id, author_id)?),
        }),
    );
    dispatch_without_real_ws(&mut ctx, &state, init_effects);

    let loaded = recv_action(&mut rx)
        .await?
        .ok_or("expected ChannelLoaded")?;
    let loaded_effects = crate::action::reduce(&mut state, loaded);
    dispatch_without_real_ws(&mut ctx, &state, loaded_effects);
    assert_eq!(state.stream.buffer.posts.len(), 1);

    if let Ok(mut guard) = posts.lock() {
        guard.push(startup_post_json(post2_id, ch_id, author_id, "Gap", 2_000));
    }
    deliver_initial_subscription(&mut ctx, &mut state, generation, team_id);
    drain_until_post_visible(&mut ctx, &mut state, &mut rx, post2_id).await;

    let post_ids: Vec<Uuid> = state.stream.buffer.posts.iter().map(|p| p.id).collect();
    assert_eq!(post_ids, vec![post1_id, post2_id]);
    assert_no_unrelated_startup_traffic(&requests, ch_id);
    Ok(())
}

#[tokio::test]
async fn first_realtime_subscription_before_initial_channel_loaded_still_catches_up_gap_post()
-> Result<(), Box<dyn std::error::Error>> {
    let (team_id, ch_id, me_id, author_id) = (
        Uuid::from_u128(300),
        Uuid::from_u128(301),
        Uuid::from_u128(302),
        Uuid::from_u128(303),
    );
    let (post1_id, post2_id) = (Uuid::from_u128(310), Uuid::from_u128(311));
    let posts = Arc::new(std::sync::Mutex::new(vec![startup_post_json(
        post1_id, ch_id, author_id, "Initial", 1_000,
    )]));
    let requests = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));

    let url = spawn_startup_catchup_server(ch_id, Arc::clone(&posts), Arc::clone(&requests))?;
    let (tx, mut rx) = mpsc::channel(16);
    let (rt_tx, _rt_rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;
    ctx.realtime = Some(super::context::RealtimeHandle::stub(rt_tx));

    let mut state = AppState::new(ThemePreset::Kerm);
    let generation = state.workspace_generation;
    let init_effects = crate::action::reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation,
            snapshot: Box::new(startup_catchup_snapshot(team_id, ch_id, me_id, author_id)?),
        }),
    );
    dispatch_without_real_ws(&mut ctx, &state, init_effects);

    // Wait for the initial HTTP GET /posts to snapshot [post1], but do NOT reduce it yet.
    let stale_loaded = recv_action(&mut rx)
        .await?
        .ok_or("expected ChannelLoaded")?;
    assert_eq!(state.load_status, crate::state::LoadStatus::LoadingMessages);

    // Insert post2, then establish the first subscription while state is still LoadingMessages.
    if let Ok(mut guard) = posts.lock() {
        guard.push(startup_post_json(post2_id, ch_id, author_id, "Gap", 2_000));
    }
    deliver_initial_subscription(&mut ctx, &mut state, generation, team_id);

    // Reducing the earlier pre-subscription ChannelLoaded must be fenced by the bumped request_id.
    let stale_effects = crate::action::reduce(&mut state, stale_loaded);
    dispatch_without_real_ws(&mut ctx, &state, stale_effects);
    assert!(state.stream.buffer.posts.is_empty());

    drain_until_post_visible(&mut ctx, &mut state, &mut rx, post2_id).await;
    let post_ids: Vec<Uuid> = state.stream.buffer.posts.iter().map(|p| p.id).collect();
    assert_eq!(post_ids, vec![post1_id, post2_id]);
    assert_eq!(state.load_status, crate::state::LoadStatus::Ready);
    assert_no_unrelated_startup_traffic(&requests, ch_id);
    Ok(())
}

fn spawn_graceful_close_handle() -> (
    super::context::RealtimeHandle,
    Arc<std::sync::atomic::AtomicBool>,
    tokio::sync::oneshot::Receiver<()>,
) {
    let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let closed_flag = Arc::clone(&closed);
    let (event_tx, mut event_rx) = mpsc::channel::<kerm_chat_rt::RealtimeEvent>(4);
    let (cmd_tx, _cmd_rx) = mpsc::channel::<kerm_chat_rt::RealtimeCommand>(4);
    let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel::<()>();
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();

    let session = tokio::spawn(async move {
        event_tx.closed().await;
        // Simulate sending `ws.close(None)` after `event_rx` drops.
        tokio::time::sleep(Duration::from_millis(20)).await;
        closed_flag.store(true, Ordering::SeqCst);
        if done_tx.send(()).is_err() {
            // Caller dropped `done_rx` (e.g. `shutdown()` test path).
        }
    });
    let forwarder = tokio::spawn(async move {
        tokio::select! {
            biased;
            _ = &mut stop_rx => {}
            _ = event_rx.recv() => {}
        }
    });
    (
        super::context::RealtimeHandle::new(session, forwarder, stop_tx, cmd_tx),
        closed,
        done_rx,
    )
}

#[tokio::test]
async fn realtime_handle_drop_and_shutdown_signal_forwarder_and_let_session_close_gracefully()
-> Result<(), Box<dyn std::error::Error>> {
    let (handle, closed, _done_rx) = spawn_graceful_close_handle();
    handle.shutdown().await;
    assert!(
        closed.load(Ordering::SeqCst),
        "graceful shutdown must wait for session close instead of aborting"
    );

    // Dropping the handle (workspace switch / logout path) must also allow graceful close.
    let (drop_handle, drop_closed, done_rx) = spawn_graceful_close_handle();
    drop(drop_handle);
    timeout(Duration::from_secs(1), done_rx).await??;
    assert!(drop_closed.load(Ordering::SeqCst));
    Ok(())
}

#[tokio::test]
async fn focus_gained_while_connected_dispatches_wake_command()
-> Result<(), Box<dyn std::error::Error>> {
    let resp = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (url, _hits) = spawn_counting_http_server(resp, Duration::ZERO)?;
    let (tx, _rx) = mpsc::channel(8);
    let (cmd_tx, mut cmd_rx) = mpsc::channel(4);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;
    ctx.realtime = Some(super::context::RealtimeHandle::stub(cmd_tx));

    let mut state = AppState::new(ThemePreset::Kerm);
    state.terminal_focused = false;
    state.connection_state = kerm_chat_rt::ConnectionState::Connected;

    let effects = crate::action::reduce(&mut state, Action::FocusChanged(true));
    assert!(effects.contains(&crate::action::Effect::Session(SessionEffect::WakeRealtime)));
    super::effects::dispatch_effects(None, &mut ctx, &state, effects);
    assert_eq!(cmd_rx.try_recv(), Ok(kerm_chat_rt::RealtimeCommand::Wake));
    Ok(())
}

async fn run_notify_props_effect(
    ctx: &mut RuntimeContext,
    rx: &mut mpsc::Receiver<Action>,
    generation: u64,
    request: kerm_chat_api::UpdateChannelNotifyPropsRequest,
) -> Result<Action, Box<dyn std::error::Error>> {
    use crate::action::{
        Effect, PostEffect,
        params::{ChannelNotifyOrigin, ChannelNotifyPropsParams},
    };
    let state = AppState::new(ThemePreset::Kerm);
    let fx = Effect::Post(PostEffect::UpdateChannelNotifyProps(
        ChannelNotifyPropsParams {
            generation,
            subdomain: Subdomain::parse("acme")?,
            request,
            origin: ChannelNotifyOrigin::PreferencesModal,
        },
    ));
    super::effects::dispatch_effects(None, ctx, &state, vec![fx]);
    Ok(recv_action(rx)
        .await?
        .ok_or("expected notify_props action")?)
}

#[tokio::test]
async fn update_channel_notify_props_effect_emits_updated_and_failed_actions()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::{ChannelNotifyProps, UpdateChannelNotifyPropsRequest};

    use crate::action::params::ChannelNotifyOrigin;

    let (ch_id, user_id, fail_ch) = (
        Uuid::from_u128(501),
        Uuid::from_u128(502),
        Uuid::from_u128(999),
    );
    let ok_path = format!("/api/v4/channels/{ch_id}/members/{user_id}/notify_props");
    let url = spawn_routed_http_server(move |request_line| {
        if request_line.starts_with("PUT ") && request_line.contains(&ok_path) {
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"status\":\"OK\"}".to_owned()
        } else {
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 4\r\nConnection: close\r\n\r\nboom".to_owned()
        }
    })?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;

    let ok_req =
        UpdateChannelNotifyPropsRequest::from_props(ch_id, user_id, ChannelNotifyProps::default());
    let ok_action = run_notify_props_effect(&mut ctx, &mut rx, 1, ok_req).await?;
    assert!(matches!(
        ok_action,
        Action::Workspace(WorkspaceAction::ChannelNotifyPropsUpdated {
            generation: 1, request, origin: ChannelNotifyOrigin::PreferencesModal
        }) if request == ok_req
    ));

    let fail_req = UpdateChannelNotifyPropsRequest::for_mute(fail_ch, user_id, true);
    let fail_action = run_notify_props_effect(&mut ctx, &mut rx, 2, fail_req).await?;
    assert!(matches!(
        fail_action,
        Action::Workspace(WorkspaceAction::ChannelNotifyPropsFailed { generation: 2, channel_id, .. })
            if channel_id == fail_ch
    ));
    Ok(())
}

#[tokio::test]
async fn execute_command_effect_forwards_root_id_to_request_and_action()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use crate::action::{Effect, PostEffect, params::ExecuteCommandParams};

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = Url::parse(&format!("http://{}", listener.local_addr()?))?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;
    let state = AppState::new(ThemePreset::Kerm);
    let (team_id, ch_id, root_id) = (
        Uuid::from_u128(601),
        Uuid::from_u128(602),
        Uuid::from_u128(603),
    );

    for maybe_root in [Some(root_id), None] {
        let fx = Effect::Post(PostEffect::ExecuteCommand(ExecuteCommandParams {
            generation: 7,
            subdomain: Subdomain::parse("acme")?,
            team_id,
            channel_id: ch_id,
            root_id: maybe_root,
            command: "/shrug hi".to_owned(),
            command_name: "/shrug".to_owned(),
        }));
        super::effects::dispatch_effects(None, &mut ctx, &state, vec![fx]);

        let req = super::draft_tests::request(&listener).await?;
        assert!(req.line.starts_with("POST /api/v4/commands/execute "));
        let payload: serde_json::Value = serde_json::from_slice(&req.body)?;
        assert_eq!(payload["channel_id"], ch_id.to_string());
        assert_eq!(
            payload.get("root_id").and_then(serde_json::Value::as_str),
            maybe_root.map(|id| id.to_string()).as_deref()
        );
        req.respond(
            "200 OK",
            serde_json::json!({"response_type": "ephemeral", "text": "ok"}),
        )
        .await?;

        let action = timeout(Duration::from_secs(2), rx.recv())
            .await?
            .ok_or("expected CommandExecuted action")?;
        assert!(matches!(
            action,
            Action::Workspace(WorkspaceAction::CommandExecuted {
                generation: 7,
                channel_id,
                root_id: got_root,
                command_name,
                ..
            }) if channel_id == ch_id && got_root == maybe_root && command_name == "/shrug"
        ));
    }
    Ok(())
}

struct GatedHttpServer {
    url: Url,
    hits: Arc<AtomicUsize>,
    first_arrived: Arc<tokio::sync::Notify>,
    release_first: Arc<tokio::sync::Notify>,
}

fn spawn_gated_first_response_server(body: &str) -> Result<GatedHttpServer, std::io::Error> {
    let std_listener = StdTcpListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let addr = std_listener.local_addr()?;
    let listener = TcpListener::from_std(std_listener)?;
    let hits = Arc::new(AtomicUsize::new(0));
    let first_arrived = Arc::new(tokio::sync::Notify::new());
    let release_first = Arc::new(tokio::sync::Notify::new());
    let (hits_bg, arrived_bg, release_bg) = (
        Arc::clone(&hits),
        Arc::clone(&first_arrived),
        Arc::clone(&release_first),
    );
    let body = body.to_owned();
    tokio::spawn(async move {
        while let Ok(req) = Request::read(&listener).await {
            if hits_bg.fetch_add(1, Ordering::SeqCst) == 0 {
                arrived_bg.notify_one();
                release_bg.notified().await;
            }
            drop(req.respond_raw("200 OK", &body).await);
        }
    });

    let url = Url::parse(&format!("http://{addr}")).map_err(std::io::Error::other)?;
    Ok(GatedHttpServer {
        url,
        hits,
        first_arrived,
        release_first,
    })
}

#[tokio::test]
async fn realtime_thread_refresh_burst_coalesces_to_at_most_two_requests()
-> Result<(), Box<dyn std::error::Error>> {
    let srv = spawn_gated_first_response_server(r#"{"order":[],"posts":{},"has_next":false}"#)?;
    let (tx, mut rx) = mpsc::channel(16);
    let (_dir, ctx) = test_runtime_context(make_api(srv.url)?, tx)?;
    let subdomain = Subdomain::parse("acme")?;
    let (channel_id, root_post_id, known) =
        (Uuid::from_u128(701), Uuid::from_u128(702), HashSet::new());
    let make_params = |request_id| ThreadLoadParams {
        generation: 1,
        subdomain: subdomain.clone(),
        channel_id,
        root_post_id,
        from_post: None,
        request_id,
        coalesce: true,
    };

    spawn_thread_query(&ctx, QueryEffect::LoadPostThread(make_params(1)), &known);
    timeout(Duration::from_secs(2), srv.first_arrived.notified()).await?;
    for req_id in 2..=5 {
        spawn_thread_query(
            &ctx,
            QueryEffect::LoadPostThread(make_params(req_id)),
            &known,
        );
    }
    srv.release_first.notify_one();

    let first = timeout(Duration::from_secs(2), rx.recv())
        .await?
        .ok_or("expected first ThreadAction::Loaded")?;
    let second = timeout(Duration::from_secs(2), rx.recv())
        .await?
        .ok_or("expected trailing ThreadAction::Loaded")?;
    assert!(matches!(first, Action::Thread(ThreadAction::Loaded(ref p)) if p.request_id == 1));
    assert!(matches!(second, Action::Thread(ThreadAction::Loaded(ref p)) if p.request_id == 5));
    assert_eq!(srv.hits.load(Ordering::SeqCst), 2);
    Ok(())
}

#[tokio::test]
async fn realtime_threads_list_refresh_burst_coalesces_to_at_most_two_requests()
-> Result<(), Box<dyn std::error::Error>> {
    let body = r#"{"total":0,"total_unread_threads":0,"total_unread_mentions":0,"threads":[]}"#;
    let srv = spawn_gated_first_response_server(body)?;
    let (tx, mut rx) = mpsc::channel(16);
    let (_dir, ctx) = test_runtime_context(make_api(srv.url)?, tx)?;
    let (subdomain, team_id, known) = (
        Subdomain::parse("acme")?,
        Uuid::from_u128(801),
        HashSet::new(),
    );
    let make_params = |request_id| ThreadsListLoadParams {
        generation: 1,
        subdomain: subdomain.clone(),
        team_id,
        filter: ThreadsFilter::All,
        before: None,
        request_id,
        coalesce: true,
    };

    spawn_thread_query(&ctx, QueryEffect::LoadThreadsList(make_params(1)), &known);
    timeout(Duration::from_secs(2), srv.first_arrived.notified()).await?;
    for req_id in 2..=5 {
        spawn_thread_query(
            &ctx,
            QueryEffect::LoadThreadsList(make_params(req_id)),
            &known,
        );
    }
    srv.release_first.notify_one();

    let first = timeout(Duration::from_secs(2), rx.recv())
        .await?
        .ok_or("expected first ThreadAction::ListLoaded")?;
    let second = timeout(Duration::from_secs(2), rx.recv())
        .await?
        .ok_or("expected trailing ThreadAction::ListLoaded")?;
    assert!(matches!(
        first,
        Action::Thread(ThreadAction::ListLoaded { request_id: 1, .. })
    ));
    assert!(matches!(
        second,
        Action::Thread(ThreadAction::ListLoaded { request_id: 5, .. })
    ));
    assert_eq!(srv.hits.load(Ordering::SeqCst), 2);
    Ok(())
}

#[tokio::test]
async fn refresh_servers_and_conferences_dispatch_happy_path_actions()
-> Result<(), Box<dyn std::error::Error>> {
    let team_id = Uuid::from_u128(901);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    tokio::spawn(async move {
        for _ in 0..2 {
            let Ok(req) = Request::read(&listener).await else {
                break;
            };
            let body = if req.line.contains("/api/v4/conferences") {
                r#"[{"id":"call-1","channel_id":"chan-1","url":"https://kmeet.infomaniak.com/room-1","participants":["u1"]}]"#.to_owned()
            } else {
                format!(r#"[{{"id":"{team_id}","name":"acme","display_name":"Acme"}}]"#)
            };
            drop(req.respond_raw("200 OK", &body).await);
        }
    });

    let url = Url::parse(&format!("http://{addr}"))?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;
    let state = AppState::new(ThemePreset::Kerm);
    let subdomain = Subdomain::parse("acme")?;
    super::effects::dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![
            crate::action::Effect::Query(QueryEffect::RefreshServers { generation: 1 }),
            crate::action::Effect::Query(QueryEffect::RefreshConferences {
                generation: 1,
                subdomain,
            }),
        ],
    );

    let actions = [recv_action(&mut rx).await?, recv_action(&mut rx).await?];
    assert!(actions.iter().any(|a| matches!(
        a,
        Some(Action::Workspace(WorkspaceAction::ServersRefreshed { generation: 1, servers }))
            if servers.len() == 1 && servers[0].id == team_id
    )));
    assert!(actions.iter().any(|a| matches!(
        a,
        Some(Action::Workspace(WorkspaceAction::ConferencesRefreshed { generation: 1, conferences }))
            if conferences.len() == 1 && conferences[0].id == "call-1"
    )));
    Ok(())
}

#[test]
fn endpoint_overrides_skip_startup_whats_new_modal() -> Result<(), Box<dyn std::error::Error>> {
    for endpoints in [
        super::EndpointOverrides::parse(Some("http://127.0.0.1:8080"), None)?,
        super::EndpointOverrides::parse(None, Some("ws://127.0.0.1:8080/ws"))?,
    ] {
        let (_dir, store) = isolated_config_store()?;
        let state_path = kerm_tui::UiConfigStore::kerm_paths(&store).update_state_path();
        let seeded = kerm_core::UpdateState {
            pending_changelog: Some(kerm_core::PendingChangelog {
                version: env!("CARGO_PKG_VERSION").to_owned(),
                body: "Offline demo must never show What's New".to_owned(),
            }),
            ..kerm_core::UpdateState::default()
        };
        std::fs::write(&state_path, serde_json::to_string(&seeded)?)?;

        let (state, _ctx, _rx) = super::init_runtime_session(
            store,
            (UserConfig::default(), kerm_tui::TuiPreferences::default()),
            (
                kerm_tui::ThemeRegistry::builtin(),
                kerm_tui::KeymapRegistry::built_in(),
            ),
            None,
            endpoints,
        );
        assert!(
            !matches!(state.overlay, crate::state::Overlay::WhatsNew(_)),
            "startup What's New modal must be skipped when endpoint overrides are active"
        );
    }
    Ok(())
}

#[tokio::test]
async fn refresh_drafts_servers_and_conferences_route_401_to_auth_failed()
-> Result<(), Box<dyn std::error::Error>> {
    let (_dir, mut ctx, mut rx) = spawn_401_test_context()?;
    let state = AppState::new(ThemePreset::Kerm);
    let sub = Subdomain::parse("acme")?;
    let effects = [
        crate::action::Effect::Query(QueryEffect::RefreshDrafts {
            generation: 1,
            subdomain: sub.clone(),
            team_id: Uuid::from_u128(902),
        }),
        crate::action::Effect::Query(QueryEffect::RefreshServers { generation: 1 }),
        crate::action::Effect::Query(QueryEffect::RefreshConferences {
            generation: 1,
            subdomain: sub,
        }),
    ];
    for effect in effects {
        super::effects::dispatch_effects(None, &mut ctx, &state, vec![effect]);
        assert!(matches!(
            recv_action(&mut rx).await?,
            Some(Action::Workspace(WorkspaceAction::AuthFailed {
                generation: 1,
                ..
            }))
        ));
    }
    Ok(())
}

type RecordedBatches = Arc<std::sync::Mutex<Vec<Vec<Uuid>>>>;

fn spawn_users_batch_server() -> TestResult<(Url, RecordedBatches)> {
    let std_listener = StdTcpListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let addr = std_listener.local_addr()?;
    let listener = TcpListener::from_std(std_listener)?;
    let seen_batches: RecordedBatches = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen_bg = Arc::clone(&seen_batches);
    tokio::spawn(async move {
        while let Ok(req) = Request::read(&listener).await {
            let ids: Vec<Uuid> = serde_json::from_slice(&req.body).unwrap_or_default();
            if let Ok(mut batches) = seen_bg.lock() {
                batches.push(ids.clone());
            }
            let users_json: Vec<serde_json::Value> = ids
                .iter()
                .enumerate()
                .map(|(i, id)| serde_json::json!({ "id": id, "username": format!("user{i}") }))
                .collect();
            let body = serde_json::to_string(&users_json).unwrap_or_else(|_| "[]".to_owned());
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            drop(req.write_raw_response(resp.as_bytes()).await);
        }
    });
    Ok((Url::parse(&format!("http://{addr}"))?, seen_batches))
}

#[tokio::test(start_paused = true)]
async fn user_updated_burst_batches_into_single_users_ids_request()
-> Result<(), Box<dyn std::error::Error>> {
    let (url, seen_batches) = spawn_users_batch_server()?;
    let (tx, mut rx) = mpsc::channel(16);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;

    let mut state = AppState::new(ThemePreset::Kerm);
    state.servers = serde_json::from_str(SWITCH_SERVERS)?;
    state.load_status = crate::state::LoadStatus::Ready;
    state.me = Some(serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(9_999),
        "user_id": 1,
        "username": "me",
    }))?);
    let generation = state.workspace_generation;

    let expected_ids: Vec<Uuid> = (1..=20_u128).map(Uuid::from_u128).collect();
    for &uid in expected_ids.iter().chain(expected_ids.iter().take(3)) {
        let action = Action::Realtime {
            generation,
            event: kerm_chat_rt::RealtimeEvent::Domain {
                scope: kerm_chat_rt::EventScope::Status,
                event_name: kerm_chat_rt::EVENT_USER_UPDATED.to_owned(),
                channel: None,
                data: Some(serde_json::json!({ "user": { "id": uid } })),
            },
        };
        let effects = crate::action::reduce(&mut state, action);
        super::effects::dispatch_effects(None, &mut ctx, &state, effects);
    }

    tokio::time::advance(super::refresh_tasks::USER_REFRESH_DEBOUNCE).await;
    tokio::task::yield_now().await;
    tokio::time::resume();
    let action = timeout(Duration::from_secs(5), rx.recv()).await?;
    assert!(matches!(
        action,
        Some(Action::Workspace(WorkspaceAction::UsersRefreshed {
            generation: g,
            ref users,
        })) if g == generation && users.len() == 20
    ));
    let batches = seen_batches.lock().map_or_default(|g| g.clone());
    assert_eq!(batches.len(), 1, "expected 1 batched /users/ids request");
    assert_eq!(batches[0], expected_ids);
    Ok(())
}

#[tokio::test]
async fn start_realtime_session_skips_pusher_when_api_override_lacks_ws_url()
-> Result<(), Box<dyn std::error::Error>> {
    let url = Url::parse("http://127.0.0.1:8080")?;
    let (tx, _rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;
    ctx.endpoints = super::EndpointOverrides::parse(Some("http://127.0.0.1:8080"), None)?;

    let sub = kerm_chat_rt::WorkspaceSubscription {
        subdomain: Subdomain::parse("demo")?,
        team_id: Uuid::nil(),
        team_user_id: Uuid::nil(),
        ik_user_id: 1,
    };
    super::session_effects::start_realtime_session(&mut ctx, 1, sub);
    assert!(
        ctx.realtime.is_none(),
        "realtime session must not dial production Pusher when --api-url is set without --ws-url"
    );
    Ok(())
}

fn spawn_gated_http_server(
    response: &'static str,
) -> std::io::Result<(Url, tokio::sync::oneshot::Sender<()>)> {
    let std_listener = StdTcpListener::bind("127.0.0.1:0")?;
    std_listener.set_nonblocking(true)?;
    let addr = std_listener.local_addr()?;
    let listener = TcpListener::from_std(std_listener)?;
    let (release_tx, release_rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        if let Ok(req) = Request::read(&listener).await {
            drop(release_rx.await);
            drop(req.write_raw_response(response.as_bytes()).await);
        }
    });
    let url = Url::parse(&format!("http://{addr}")).map_err(std::io::Error::other)?;
    Ok((url, release_tx))
}

fn sample_upload_params() -> Result<crate::action::SendAttachmentsParams, Box<dyn std::error::Error>>
{
    Ok(crate::action::SendAttachmentsParams {
        generation: 1,
        subdomain: Subdomain::parse("demo")?,
        sender_user_id: None,
        channel_id: Uuid::from_u128(10),
        root_post_id: None,
        message: "hello".to_owned(),
        attachments: vec![kerm_chat_core::attachments::PendingAttachment {
            filename: "clip.png".to_owned(),
            source: kerm_chat_core::attachments::AttachmentSource::Bytes(vec![1, 2, 3]),
            size: 3,
        }],
        priority: None,
        draft_policy: crate::action::DraftClearPolicy::Keep,
    })
}

fn sample_download_params() -> Result<DownloadAttachmentParams, Box<dyn std::error::Error>> {
    Ok(DownloadAttachmentParams {
        generation: 1,
        subdomain: Subdomain::parse("demo")?,
        file_id: "file-1".to_owned(),
        filename: "report.pdf".to_owned(),
        open_after: false,
    })
}

fn sample_invalid_release() -> Box<kerm_core::update::ReleaseInfo> {
    Box::new(kerm_core::update::ReleaseInfo {
        version: "9.9.9".to_owned(),
        tag_name: "v9.9.9".to_owned(),
        html_url: "https://github.com/skarab42/kerm/releases/tag/v9.9.9".to_owned(),
        body: String::new(),
        asset_name: "kerm-chat.zip".to_owned(),
        asset_url: "http://invalid.test/kerm-chat.zip".to_owned(),
        checksum_url: "http://invalid.test/kerm-chat.zip.sha256".to_owned(),
    })
}

#[tokio::test]
async fn upload_and_download_progress_tracks_overlapping_transfers()
-> Result<(), Box<dyn std::error::Error>> {
    let err_resp =
        "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (upload_url, release_upload) = spawn_gated_http_server(err_resp)?;
    let (download_url, release_download) = spawn_gated_http_server(err_resp)?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_runtime_context(make_api(upload_url)?, tx)?;

    assert_eq!(ctx.progress.active_count(), 0);
    super::transfer_tasks::spawn_send_message_with_attachments(&ctx, sample_upload_params()?);
    assert_eq!(ctx.progress.active_count(), 1);

    ctx.api = Some(make_api(download_url)?);
    super::transfer_tasks::spawn_download_attachment(&ctx, sample_download_params()?);
    assert_eq!(ctx.progress.active_count(), 2);

    assert!(release_upload.send(()).is_ok());
    assert!(timeout(Duration::from_secs(3), rx.recv()).await?.is_some());
    assert_eq!(ctx.progress.active_count(), 1);

    assert!(release_download.send(()).is_ok());
    assert!(timeout(Duration::from_secs(3), rx.recv()).await?.is_some());
    assert_eq!(ctx.progress.active_count(), 0);
    Ok(())
}

#[tokio::test]
async fn install_update_activates_and_clears_progress() -> Result<(), Box<dyn std::error::Error>> {
    let url = Url::parse("http://127.0.0.1:8080")?;
    let (tx, mut rx) = mpsc::channel(8);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;

    assert_eq!(ctx.progress.active_count(), 0);
    super::config_effects::dispatch_update_or_notify_effect(
        &mut ctx,
        SessionEffect::InstallUpdate(sample_invalid_release()),
    );
    assert_eq!(ctx.progress.active_count(), 1);

    let action = timeout(Duration::from_secs(3), rx.recv()).await?;
    assert!(matches!(
        action,
        Some(Action::Workspace(WorkspaceAction::Update(
            kerm_core::UpdateEvent::InstallCompleted(Err(_))
        )))
    ));
    assert_eq!(ctx.progress.active_count(), 0);
    Ok(())
}

#[tokio::test]
async fn dispatch_effects_external_image_preview_uses_proxy_when_enabled()
-> Result<(), Box<dyn std::error::Error>> {
    // Minimal 1x1 GIF89a returned by the mock image proxy endpoint.
    let gif_1x1 = "GIF89a\x01\x00\x01\x00\x00\x00\x00;";
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: image/gif\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{gif_1x1}",
        gif_1x1.len()
    );
    let (url, hits) = spawn_counting_http_server(Box::leak(resp.into_boxed_str()), Duration::ZERO)?;
    let (tx, mut rx) = mpsc::channel(4);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;
    ctx.external_http = None;
    let sub = Subdomain::parse("acme")?;
    super::effects::dispatch_effects(
        None,
        &mut ctx,
        &AppState::new(ThemePreset::Kerm),
        vec![crate::action::Effect::Media(MediaEffect::LoadPreview {
            generation: 1,
            request_id: 77,
            subdomain: sub,
            has_image_proxy: true,
            source: crate::state::PreviewSource::ExternalImage {
                url: "http://legacy.example.com/pixel.gif".to_owned(),
            },
        })],
    );
    let act = timeout(Duration::from_secs(2), rx.recv()).await?;
    assert!(matches!(
        act,
        Some(Action::Media(MediaAction::PreviewLoaded {
            request_id: 77,
            ..
        }))
    ));
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    Ok(())
}

#[tokio::test]
async fn dispatch_effects_set_collapse_previews_emits_rollback_on_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let resp =
        "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 4\r\nConnection: close\r\n\r\nboom";
    let (url, _hits) = spawn_counting_http_server(resp, Duration::ZERO)?;
    let (tx, mut rx) = mpsc::channel(4);
    let (_dir, mut ctx) = test_runtime_context(make_api(url)?, tx)?;
    let sub = Subdomain::parse("acme")?;
    super::effects::dispatch_effects(
        None,
        &mut ctx,
        &AppState::new(ThemePreset::Kerm),
        vec![crate::action::Effect::Post(
            crate::action::PostEffect::SetCollapsePreviews(
                crate::action::params::SetCollapsePreviewsParams {
                    generation: 3,
                    subdomain: sub,
                    user_id: Uuid::from_u128(10),
                    collapsed: true,
                    previous: false,
                },
            ),
        )],
    );
    let act = timeout(Duration::from_secs(2), rx.recv()).await?;
    assert!(matches!(
        act,
        Some(Action::Workspace(
            WorkspaceAction::CollapsePreviewsUpdateFailed {
                generation: 3,
                previous: false,
                ..
            }
        ))
    ));
    Ok(())
}
