//! HTTP checks for ordered draft writes through the runtime.

use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::{Subdomain, Url};
use kerm_chat_core::config::UserConfig;
use kerm_tui::ThemePreset;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::timeout,
};
use uuid::Uuid;

use super::{
    RuntimeContext,
    draft_tasks::flush_and_drain_drafts,
    effects::dispatch_effects,
    tests::{isolated_config_store, make_api},
};
use crate::{
    action::{
        Action, Effect, PostEffect, QueryEffect, SessionEffect, WorkspaceAction,
        params::{DeleteDraftParams, UpsertDraftParams},
        reduce,
    },
    state::{AppState, LoadStatus},
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const WAIT: Duration = Duration::from_secs(3);
const ACME: Uuid = Uuid::from_u128(504);
const BETA: Uuid = Uuid::from_u128(510);
const CHANNEL: Uuid = Uuid::from_u128(501);
const ROOT: Uuid = Uuid::from_u128(502);
const USER: Uuid = Uuid::from_u128(503);

pub(super) struct Request {
    pub(super) line: String,
    pub(super) body: Vec<u8>,
    stream: TcpStream,
}

impl Request {
    pub(super) async fn read(listener: &TcpListener) -> TestResult<Self> {
        let (stream, _) = listener.accept().await?;
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        let mut content_length = 0;
        loop {
            let mut head = String::new();
            if reader.read_line(&mut head).await? == 0 {
                return Err("request ended before headers".into());
            }
            if head == "\r\n" {
                break;
            }
            if let Some((name, length)) = head.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                content_length = length.trim().parse()?;
            }
        }
        let mut body = vec![0; content_length];
        reader.read_exact(&mut body).await?;
        Ok(Self {
            line,
            body,
            stream: reader.into_inner(),
        })
    }

    pub(super) async fn respond(self, status: &str, body: Value) -> TestResult {
        self.respond_raw(status, &body.to_string()).await
    }

    pub(super) async fn respond_raw(self, status: &str, body: &str) -> TestResult {
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len(),
        );
        self.write_raw_response(response.as_bytes()).await
    }

    pub(super) async fn write_raw_response(mut self, response: &[u8]) -> TestResult {
        self.stream.write_all(response).await?;
        self.stream.flush().await?;
        drop(self.stream.shutdown().await);
        Ok(())
    }
}

pub(super) async fn request(listener: &TcpListener) -> TestResult<Request> {
    timeout(WAIT, Request::read(listener)).await?
}

#[derive(Default)]
struct DraftStore {
    draft: Option<Value>,
}

impl DraftStore {
    async fn apply(&mut self, request: Request) -> TestResult {
        if request.line.starts_with("DELETE ") {
            assert!(
                request
                    .line
                    .contains(&format!("channels/{CHANNEL}/drafts?root_id={ROOT}"))
            );
            self.draft = None;
            return request.respond("200 OK", json!({})).await;
        }
        assert!(request.line.starts_with("POST /api/v4/drafts "));
        let input: Value = serde_json::from_slice(&request.body)?;
        let text = input["message"].as_str().ok_or("missing draft message")?;
        assert_eq!(input["channel_id"], CHANNEL.to_string());
        assert_eq!(input["root_id"], ROOT.to_string());
        assert_eq!(input["user_id"], USER.to_string());
        let draft = draft_payload(text);
        self.draft = Some(draft.clone());
        request.respond("201 Created", draft).await
    }

    async fn serve_drafts(&self, request: Request, team: Uuid) -> TestResult {
        assert!(
            request
                .line
                .starts_with(&format!("GET /api/v4/users/me/teams/{team}/drafts "))
        );
        request
            .respond("200 OK", json!(self.draft.as_slice()))
            .await
    }
}

fn draft_payload(text: &str) -> Value {
    json!({"channel_id": CHANNEL, "root_id": ROOT, "user_id": USER, "message": text})
}

async fn context() -> TestResult<(TempDir, TcpListener, RuntimeContext, mpsc::Receiver<Action>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = Url::parse(&format!("http://{}", listener.local_addr()?))?;
    let (tx, rx) = mpsc::channel(8);
    let (dir, store) = isolated_config_store()?;
    let ctx = RuntimeContext::new(
        (Some(make_api(url)?), super::EndpointOverrides::default()),
        store,
        (UserConfig::default(), kerm_tui::TuiPreferences::default()),
        tx,
        kerm_tui::NotifyCapabilities::detect_from_env(|_| None),
    );
    Ok((dir, listener, ctx, rx))
}

fn draft_save(subdomain: Subdomain, text: &str) -> Effect {
    Effect::Post(PostEffect::UpsertDraft(UpsertDraftParams {
        generation: 0,
        subdomain,
        user_id: USER,
        channel_id: CHANNEL,
        root_id: Some(ROOT),
        message: text.to_owned(),
        priority: None,
    }))
}

fn draft_delete(subdomain: Subdomain) -> Effect {
    Effect::Post(PostEffect::DeleteDraft(DeleteDraftParams {
        generation: 0,
        subdomain,
        user_id: USER,
        channel_id: CHANNEL,
        root_id: Some(ROOT),
        message: "old".to_owned(),
        priority: None,
        update_at: 1,
    }))
}

pub(super) async fn assert_no_next_request(listener: &TcpListener, message: &str) {
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err(),
        "{message}"
    );
}

#[tokio::test]
async fn same_draft_writes_persist_latest_intent() -> TestResult {
    let subdomain = Subdomain::parse("acme")?;
    assert_latest_write(draft_save(subdomain.clone(), "new"), Some("new")).await?;
    assert_latest_write(draft_delete(subdomain), None).await
}

async fn assert_latest_write(next: Effect, expected: Option<&str>) -> TestResult {
    let (_dir, listener, mut ctx, _rx) = context().await?;
    let state = AppState::new(ThemePreset::Charm);
    let mut store = DraftStore::default();
    let subdomain = Subdomain::parse("acme")?;
    dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![draft_save(subdomain.clone(), "old")],
    );
    let old = request(&listener).await?;
    dispatch_effects(None, &mut ctx, &state, vec![next]);
    assert_no_next_request(
        &listener,
        "later write reached HTTP before the first completed",
    )
    .await;

    store.apply(old).await?;
    let latest = request(&listener).await?;
    store.apply(latest).await?;
    let api = ctx.api.as_ref().ok_or("missing client")?;
    let ((), drafts) = tokio::try_join!(
        async {
            let read = request(&listener).await?;
            store.serve_drafts(read, ACME).await
        },
        async {
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(
                api.list_drafts(&subdomain, ACME).await?,
            )
        },
    )?;
    assert_eq!(drafts.first().map(|draft| draft.message.as_str()), expected);
    assert_eq!(drafts.len(), usize::from(expected.is_some()));
    Ok(())
}

#[tokio::test]
async fn unrelated_draft_can_write_during_a_held_request() -> TestResult {
    let (_dir, listener, mut ctx, _rx) = context().await?;
    let state = AppState::new(ThemePreset::Charm);
    let acme = Subdomain::parse("acme")?;
    dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![draft_save(acme.clone(), "held")],
    );
    let first = request(&listener).await?;
    let Effect::Post(PostEffect::UpsertDraft(mut other)) = draft_save(acme, "unrelated") else {
        return Err("expected another save".into());
    };
    other.root_id = None;
    dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![Effect::Post(PostEffect::UpsertDraft(other))],
    );
    let independent = request(&listener).await?;
    let body: Value = serde_json::from_slice(&independent.body)?;
    assert_eq!(body["root_id"], "");
    independent
        .respond(
            "201 Created",
            json!({
                "channel_id": CHANNEL, "user_id": USER, "message": "unrelated",
            }),
        )
        .await?;
    first.respond("201 Created", draft_payload("held")).await
}

#[tokio::test]
async fn quitting_with_saturated_ui_queue_finishes_latest_write() -> TestResult {
    let (_dir, listener, mut ctx, rx) = context().await?;
    let mut state = AppState::new(ThemePreset::Charm);
    let acme = Subdomain::parse("acme")?;
    dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![draft_save(acme.clone(), "held")],
    );
    let first = request(&listener).await?;
    for _ in 0..rx.max_capacity() {
        ctx.tx.try_send(Action::Tick)?;
    }
    dispatch_effects(None, &mut ctx, &state, vec![draft_save(acme, "latest")]);
    assert_no_next_request(
        &listener,
        "a newer save bypassed the held write before exit",
    )
    .await;
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
    );
    dispatch_effects(None, &mut ctx, &state, effects);
    assert!(state.should_quit);
    let shutdown = flush_and_drain_drafts(&mut ctx, &mut state, rx);
    let saved = finish_writes_after_quit(&listener, first, shutdown).await?;
    assert_eq!(saved, Some(draft_payload("latest")));
    Ok(())
}

async fn finish_writes_after_quit(
    listener: &TcpListener,
    first: Request,
    shutdown: impl Future<Output = ()> + Send,
) -> TestResult<Option<Value>> {
    tokio::pin!(shutdown);
    let latest = tokio::select! {
        biased;
        () = &mut shutdown => return Err("shutdown finished before the latest write reached HTTP".into()),
        latest = async {
            first.respond("401 Unauthorized", json!({})).await?;
            request(listener).await
        } => latest?,
    };
    assert!(
        futures_util::poll!(&mut shutdown).is_pending(),
        "shutdown finished while the latest draft response was still held"
    );

    let mut drafts = DraftStore::default();
    drafts.apply(latest).await?;
    timeout(WAIT, shutdown).await?;
    Ok(drafts.draft)
}

fn switch_workspace(ctx: &mut RuntimeContext, state: &mut AppState, name: &str) {
    state.focus = crate::state::FocusPane::Composer;
    state.composer.insert_str(format!("/ws {name}"));
    let generation = state.workspace_generation;
    let effects = reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Session(SessionEffect::SwitchWorkspace { subdomain, .. })
            if subdomain.as_str() == name
    )));
    assert_eq!(state.workspace_generation, generation);
    dispatch_effects(None, ctx, state, effects);
}

fn workspace_servers() -> Value {
    json!([
        {"id":ACME, "name":"acme", "display_name":"Acme"},
        {"id":BETA, "name":"beta", "display_name":"Beta"}
    ])
}

fn workspace_metadata(request: &Request) -> TestResult<Value> {
    let path = request
        .line
        .split_whitespace()
        .nth(1)
        .ok_or("missing request path")?;
    if path.starts_with("/api/v4/users/me/servers?") {
        return Ok(workspace_servers());
    }
    if path == "/api/v4/users/me" {
        return Ok(json!({"id":USER, "user_id":55, "username":"me"}));
    }
    if path.ends_with("/channels") {
        return Ok(json!([{"id":CHANNEL,"type":"O","name":"general","display_name":"General"}]));
    }
    if path.ends_with("/channels/categories")
        || path.contains("/threads?")
        || path.contains("/posts/flagged?")
        || path.contains("/posts/scheduled/team/")
        || path == "/api/v4/cloud/limits"
        || path == "/api/v4/config/client?format=old"
    {
        return Ok(json!({}));
    }
    if path.ends_with("/channels/members")
        || path.contains("/emoji?")
        || path.contains("/commands/autocomplete_suggestions?")
        || path == "/api/v4/users/status/ids"
        || path == "/api/v4/users/me/preferences"
        || path == "/api/v4/conferences"
    {
        return Ok(json!([]));
    }
    Err(format!("unexpected workspace request {path}").into())
}

async fn serve_workspace(
    listener: &TcpListener,
    drafts: Option<(&DraftStore, Uuid)>,
) -> TestResult {
    for _ in 0..(15 + usize::from(drafts.is_some())) {
        let req = request(listener).await?;
        if req.line.contains("/drafts ") {
            let (store, team) = drafts.ok_or("workspace read drafts before its write finished")?;
            store.serve_drafts(req, team).await?;
        } else {
            let body = workspace_metadata(&req)?;
            req.respond("200 OK", body).await?;
        }
    }
    Ok(())
}

async fn apply_workspace_result(
    ctx: &mut RuntimeContext,
    state: &mut AppState,
    rx: &mut mpsc::Receiver<Action>,
    expected: &str,
) -> TestResult {
    let action = timeout(WAIT, rx.recv())
        .await?
        .ok_or("missing workspace result")?;
    if !matches!(&action, Action::Workspace(WorkspaceAction::SwitchCompleted(outcome)) if outcome.result.is_ok())
    {
        return Err(format!("unexpected workspace result {action:?}").into());
    }
    let effects = reduce(state, action);
    assert_eq!(
        state.active_server().map(|server| server.name.as_str()),
        Some(expected)
    );
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Session(SessionEffect::StartRealtime { subscription, .. })
            if subscription.subdomain.as_str() == expected
    )));
    let local_effects = effects
        .into_iter()
        .filter(|effect| {
            matches!(
                effect,
                Effect::Post(PostEffect::UpsertDraft(_) | PostEffect::DeleteDraft(_))
                    | Effect::Session(SessionEffect::SaveWorkspacePreference(_))
            )
        })
        .collect();
    dispatch_effects(None, ctx, state, local_effects);
    assert_eq!(ctx.user_config.workspace.as_deref(), Some(expected));
    Ok(())
}

#[tokio::test]
async fn workspace_snapshot_waits_for_earlier_saves_and_deletions() -> TestResult {
    let acme = Subdomain::parse("acme")?;
    check_workspace_reload(draft_save(acme.clone(), "latest"), Some("latest")).await?;
    check_workspace_reload(draft_delete(acme), None).await
}

async fn check_workspace_reload(effect: Effect, expected: Option<&str>) -> TestResult {
    let (_dir, listener, mut ctx, mut rx) = context().await?;
    reload_during_held_write(&listener, &mut ctx, &mut rx, effect, expected).await
}

async fn reload_during_held_write(
    listener: &TcpListener,
    ctx: &mut RuntimeContext,
    rx: &mut mpsc::Receiver<Action>,
    effect: Effect,
    expected: Option<&str>,
) -> TestResult {
    let mut state = AppState::new(ThemePreset::Charm);
    state.servers = serde_json::from_value(workspace_servers())?;
    state.load_status = LoadStatus::Ready;
    let mut store = DraftStore {
        draft: Some(draft_payload("old")),
    };
    dispatch_effects(None, ctx, &state, vec![effect]);
    let held = request(listener).await?;
    return_to_origin(listener, ctx, &mut state, rx).await?;
    serve_workspace(listener, None).await?;
    assert_no_next_request(listener, "workspace read drafts before its write finished").await;
    store.apply(held).await?;
    let read = request(listener).await?;
    store.serve_drafts(read, ACME).await?;
    apply_workspace_result(ctx, &mut state, rx, "acme").await?;
    assert_eq!(state.draft_message(CHANNEL, Some(ROOT)), expected);
    Ok(())
}

async fn return_to_origin(
    listener: &TcpListener,
    ctx: &mut RuntimeContext,
    state: &mut AppState,
    rx: &mut mpsc::Receiver<Action>,
) -> TestResult {
    switch_workspace(ctx, state, "beta");
    serve_workspace(listener, Some((&DraftStore::default(), BETA))).await?;
    apply_workspace_result(ctx, state, rx, "beta").await?;
    switch_workspace(ctx, state, "acme");
    Ok(())
}

fn seeded_send_state() -> TestResult<AppState> {
    let mut state = AppState::new(ThemePreset::Charm);
    state.servers = serde_json::from_value(workspace_servers())?;
    state.me = Some(serde_json::from_value(
        json!({"id": USER, "user_id": 55, "username": "me"}),
    )?);
    state.channels = serde_json::from_value(json!([
        {"id": CHANNEL, "team_id": ACME, "type": "O", "name": "general", "display_name": "General"}
    ]))?;
    state.active_channel_id = Some(CHANNEL);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    Ok(state)
}

async fn recv_and_dispatch(
    ctx: &mut RuntimeContext,
    state: &mut AppState,
    rx: &mut mpsc::Receiver<Action>,
) -> TestResult {
    let action = timeout(WAIT, rx.recv()).await?.ok_or("missing action")?;
    let effects = reduce(state, action);
    dispatch_effects(None, ctx, state, effects);
    Ok(())
}

async fn serve_draft_delete(
    listener: &TcpListener,
    expected_path_fragment: &str,
    status: &str,
    body: Value,
) -> TestResult {
    for _ in 0..3 {
        let req = request(listener).await?;
        if req.line.starts_with("DELETE ") && req.line.contains(expected_path_fragment) {
            req.respond(status, body).await?;
            return Ok(());
        }
        // Ignore concurrent read-receipt requests (MarkThreadRead / MarkChannelViewed).
        if req.line.contains("/read/") || req.line.contains("/members/me/view") {
            req.respond("200 OK", json!({"status": "OK"})).await?;
            continue;
        }
        return Err(format!(
            "unexpected request while awaiting draft delete: {}",
            req.line
        )
        .into());
    }
    Err("did not receive expected draft DELETE request".into())
}

async fn expect_draft_delete(listener: &TcpListener, expected_path_fragment: &str) -> TestResult {
    serve_draft_delete(listener, expected_path_fragment, "200 OK", json!({})).await
}

async fn serve_file_upload(listener: &TcpListener, file_id: &str) -> TestResult {
    let upload_req = request(listener).await?;
    assert!(
        upload_req.line.starts_with("POST /api/v4/files"),
        "expected file upload first, got: {}",
        upload_req.line
    );
    upload_req
        .respond(
            "201 Created",
            json!({"file_infos": [{"id": file_id, "name": "report.txt"}]}),
        )
        .await
}

async fn serve_attachment_reply(
    listener: &TcpListener,
    file_id: &str,
    succeed: bool,
) -> TestResult {
    serve_file_upload(listener, file_id).await?;
    let post_req = request(listener).await?;
    assert!(post_req.line.starts_with("POST /api/v4/posts "));
    if !succeed {
        return post_req
            .respond(
                "500 Internal Server Error",
                json!({"id": "err", "message": "rejected", "status_code": 500}),
            )
            .await;
    }
    let body: Value = serde_json::from_slice(&post_req.body)?;
    assert_eq!(
        (
            &body["channel_id"],
            &body["root_id"],
            &body["message"],
            &body["file_ids"]
        ),
        (
            &json!(CHANNEL),
            &json!(ROOT),
            &json!("reply body"),
            &json!([file_id])
        )
    );
    post_req
        .respond(
            "201 Created",
            json!({
                "id": Uuid::from_u128(601),
                "channel_id": CHANNEL,
                "root_id": ROOT,
                "user_id": USER,
                "message": "reply body",
                "file_ids": [file_id],
                "create_at": 200_u64,
            }),
        )
        .await
}

fn submit_enter_without_early_delete(
    ctx: &mut RuntimeContext,
    state: &mut AppState,
    context_label: &str,
) {
    let effects = reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::DeleteDraft(_)))),
        "submitting {context_label} must not emit DeleteDraft before the send succeeds"
    );
    dispatch_effects(None, ctx, state, effects);
}

#[tokio::test]
async fn rejected_thread_reply_preserves_text_attachments_and_draft_until_retry_succeeds()
-> TestResult {
    let (_dir, listener, mut ctx, mut rx) = context().await?;
    let mut state = seeded_send_state()?;
    let root_post: kerm_chat_api::models::post::Post = serde_json::from_value(json!({
        "id": ROOT, "channel_id": CHANNEL, "user_id": USER, "message": "root", "create_at": 100_u64
    }))?;
    let _ = state.open_thread(CHANNEL, root_post);
    state.upsert_local_draft(CHANNEL, Some(ROOT), "reply body".to_owned());
    state.replace_thread_composer_text("reply body");
    let attachment = kerm_chat_core::attachments::PendingAttachment::from_bytes(
        "report.txt".to_owned(),
        b"data".to_vec(),
    );
    state
        .thread
        .as_deref_mut()
        .ok_or("missing open thread")?
        .session
        .pending_attachments
        .push(attachment.clone());
    state.focus = crate::state::FocusPane::ThreadComposer;

    // 1. Rejected send keeps text, attachments, and server/local draft intact.
    submit_enter_without_early_delete(&mut ctx, &mut state, "a thread reply");
    serve_attachment_reply(&listener, "file-1", false).await?;
    recv_and_dispatch(&mut ctx, &mut state, &mut rx).await?;
    assert_no_next_request(
        &listener,
        "rejected thread reply must not delete server draft",
    )
    .await;
    assert_eq!(state.draft_message(CHANNEL, Some(ROOT)), Some("reply body"));
    let thread = state.thread.as_deref().ok_or("missing open thread")?;
    assert_eq!(thread.composer.lines().join("\n"), "reply body");
    assert_eq!(thread.session.pending_attachments, vec![attachment]);

    // 2. Retrying via Enter succeeds, deletes the draft, and clears the submission.
    submit_enter_without_early_delete(&mut ctx, &mut state, "a retried thread reply");
    serve_attachment_reply(&listener, "file-2", true).await?;
    recv_and_dispatch(&mut ctx, &mut state, &mut rx).await?;
    expect_draft_delete(
        &listener,
        &format!("channels/{CHANNEL}/drafts?root_id={ROOT}"),
    )
    .await?;
    assert_eq!(state.draft_message(CHANNEL, Some(ROOT)), None);
    let thread = state.thread.as_deref().ok_or("missing open thread")?;
    assert_eq!(thread.composer.lines().join("\n"), "");
    assert_eq!(thread.session.pending_attachments, Vec::new());
    Ok(())
}

async fn serve_channel_post(listener: &TcpListener, succeed: bool) -> TestResult {
    let post_req = request(listener).await?;
    assert!(post_req.line.starts_with("POST /api/v4/posts "));
    assert_no_next_request(
        listener,
        "draft DELETE must not fire while channel send is still in flight",
    )
    .await;
    if succeed {
        post_req
            .respond(
                "201 Created",
                json!({
                    "id": Uuid::from_u128(602),
                    "channel_id": CHANNEL,
                    "user_id": USER,
                    "message": "channel msg",
                    "create_at": 201_u64,
                }),
            )
            .await
    } else {
        post_req
            .respond(
                "500 Internal Server Error",
                json!({"id": "err", "message": "rejected", "status_code": 500}),
            )
            .await
    }
}

#[tokio::test]
async fn channel_send_keeps_draft_until_send_succeeds() -> TestResult {
    let (_dir, listener, mut ctx, mut rx) = context().await?;
    let mut state = seeded_send_state()?;
    state.upsert_local_draft(CHANNEL, None, "channel msg".to_owned());
    state.replace_composer_text("channel msg");
    state.focus = crate::state::FocusPane::Composer;

    // 1. Failed channel send must not delete the draft.
    submit_enter_without_early_delete(&mut ctx, &mut state, "a channel message");
    serve_channel_post(&listener, false).await?;
    recv_and_dispatch(&mut ctx, &mut state, &mut rx).await?;
    assert_eq!(state.draft_message(CHANNEL, None), Some("channel msg"));
    assert_no_next_request(
        &listener,
        "failed channel send must not delete server draft",
    )
    .await;

    // 2. Successful channel send deletes the draft only after the server accepts the post.
    state.replace_composer_text("channel msg");
    submit_enter_without_early_delete(&mut ctx, &mut state, "a retried channel message");
    serve_channel_post(&listener, true).await?;
    recv_and_dispatch(&mut ctx, &mut state, &mut rx).await?;
    expect_draft_delete(&listener, &format!("channels/{CHANNEL}/drafts ")).await?;
    assert_eq!(state.draft_message(CHANNEL, None), None);
    Ok(())
}

fn retry_draft_delete_from_sidebar(
    ctx: &mut RuntimeContext,
    state: &mut AppState,
    channel_id: Uuid,
    root_id: Option<Uuid>,
) -> TestResult {
    let draft_idx = state
        .sorted_draft_entries()
        .iter()
        .position(|entry| entry.channel_id == channel_id && entry.root_id == root_id)
        .ok_or("restored draft missing from Drafts view")?;
    state.main_view = crate::state::MainView::Drafts;
    state.drafts_view.tab = crate::state::DraftsTab::Drafts;
    state.drafts_view.selected_index = draft_idx;
    state.focus = crate::state::FocusPane::DraftsList;
    let effects = reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE)),
    );
    dispatch_effects(None, ctx, state, effects);
    Ok(())
}

fn assert_error_banner_visible(state: &AppState) {
    assert!(
        matches!(
            state.banner.as_ref(),
            Some(banner) if banner.kind == crate::state::BannerKind::Error && !banner.text.is_empty()
        ),
        "expected visible error banner after failed draft deletion, got: {:?}",
        state.banner
    );
}

#[tokio::test]
async fn failed_draft_delete_after_send_surfaces_error_and_is_retryable_from_sidebar() -> TestResult
{
    let (_dir, listener, mut ctx, mut rx) = context().await?;
    let mut state = seeded_send_state()?;
    state.upsert_local_draft(CHANNEL, None, "channel msg".to_owned());
    state.replace_composer_text("channel msg");
    state.focus = crate::state::FocusPane::Composer;

    // 1. Send succeeds (201), but the follow-up draft DELETE fails (500).
    submit_enter_without_early_delete(&mut ctx, &mut state, "a channel message");
    serve_channel_post(&listener, true).await?;
    recv_and_dispatch(&mut ctx, &mut state, &mut rx).await?;
    serve_draft_delete(
        &listener,
        &format!("channels/{CHANNEL}/drafts "),
        "500 Internal Server Error",
        json!({"id": "err", "message": "delete failed", "status_code": 500}),
    )
    .await?;
    recv_and_dispatch(&mut ctx, &mut state, &mut rx).await?;

    // 2. Error banner is visible, composer stays empty, and draft stays actionable even across flushes.
    assert_error_banner_visible(&state);
    assert_eq!(state.composer.lines().join("\n"), "");
    assert_eq!(state.draft_message(CHANNEL, None), Some("channel msg"));
    assert_eq!(crate::action::flush_active_drafts(&mut state), Vec::new());
    state.restore_channel_draft(CHANNEL);
    assert_eq!(state.composer.lines().join("\n"), "");

    // 3. Retrying deletion via `d` in DRAFTS sends only one DELETE and zero additional POSTs.
    retry_draft_delete_from_sidebar(&mut ctx, &mut state, CHANNEL, None)?;
    expect_draft_delete(&listener, &format!("channels/{CHANNEL}/drafts ")).await?;
    assert_no_next_request(
        &listener,
        "retrying draft deletion must not send additional POST or DELETE requests",
    )
    .await;
    assert_eq!(state.draft_message(CHANNEL, None), None);
    Ok(())
}

#[tokio::test]
async fn failed_thread_draft_delete_is_retryable_without_resending_reply() -> TestResult {
    let (_dir, listener, mut ctx, mut rx) = context().await?;
    let mut state = seeded_send_state()?;
    let root_post: kerm_chat_api::models::post::Post = serde_json::from_value(json!({
        "id": ROOT, "channel_id": CHANNEL, "user_id": USER, "message": "root", "create_at": 100_u64
    }))?;
    let _ = state.open_thread(CHANNEL, root_post);
    state.upsert_local_draft(CHANNEL, Some(ROOT), "thread msg".to_owned());
    state.replace_thread_composer_text("thread msg");
    state.focus = crate::state::FocusPane::ThreadComposer;

    submit_enter_without_early_delete(&mut ctx, &mut state, "a thread reply");
    let post_req = request(&listener).await?;
    assert!(post_req.line.starts_with("POST /api/v4/posts "));
    post_req
        .respond(
            "201 Created",
            json!({
                "id": Uuid::from_u128(603),
                "channel_id": CHANNEL,
                "root_id": ROOT,
                "user_id": USER,
                "message": "thread msg",
                "create_at": 202_u64,
            }),
        )
        .await?;
    recv_and_dispatch(&mut ctx, &mut state, &mut rx).await?;

    let path = format!("channels/{CHANNEL}/drafts?root_id={ROOT}");
    serve_draft_delete(
        &listener,
        &path,
        "500 Internal Server Error",
        json!({"id": "err", "message": "delete failed", "status_code": 500}),
    )
    .await?;
    recv_and_dispatch(&mut ctx, &mut state, &mut rx).await?;

    assert_error_banner_visible(&state);
    assert_eq!(state.draft_message(CHANNEL, Some(ROOT)), Some("thread msg"));
    let thread = state.thread.as_deref().ok_or("missing open thread")?;
    assert_eq!(thread.composer.lines().join("\n"), "");

    retry_draft_delete_from_sidebar(&mut ctx, &mut state, CHANNEL, Some(ROOT))?;
    expect_draft_delete(&listener, &path).await?;
    assert_no_next_request(
        &listener,
        "retrying thread draft deletion must not resend the thread reply",
    )
    .await;
    assert_eq!(state.draft_message(CHANNEL, Some(ROOT)), None);
    Ok(())
}

#[test]
fn draft_delete_failure_ignores_stale_scope_and_preserves_newer_draft() -> TestResult {
    let mut state = seeded_send_state()?;
    let acme = Subdomain::parse("acme")?;
    let beta = Subdomain::parse("beta")?;
    let base = |generation, subdomain, user_id, message: &str| {
        Action::Post(crate::action::PostAction::DraftDeleteFailed(Box::new(
            crate::action::DraftDeleteFailure {
                generation,
                subdomain,
                user_id,
                channel_id: CHANNEL,
                root_id: None,
                message: message.to_owned(),
                priority: None,
                update_at: 10,
            },
        )))
    };

    // Wrong generation, wrong workspace, and wrong authenticated user are ignored.
    for action in [
        base(state.workspace_generation + 1, acme.clone(), USER, "old"),
        base(state.workspace_generation, beta, USER, "old"),
        base(
            state.workspace_generation,
            acme.clone(),
            Uuid::from_u128(999),
            "old",
        ),
    ] {
        assert_eq!(reduce(&mut state, action), Vec::new());
        assert_eq!(state.draft_message(CHANNEL, None), None);
        assert!(state.banner.is_none());
    }

    // Newer local draft written for the same key is not overwritten by a stale delete failure.
    state.upsert_local_draft(CHANNEL, None, "newer draft".to_owned());
    let generation = state.workspace_generation;
    assert_eq!(
        reduce(&mut state, base(generation, acme, USER, "stale old")),
        Vec::new()
    );
    assert_eq!(state.draft_message(CHANNEL, None), Some("newer draft"));
    assert!(state.banner.is_none());
    Ok(())
}

#[tokio::test]
async fn refresh_drafts_waits_for_in_flight_draft_write_before_reading() -> TestResult {
    let (_dir, listener, mut ctx, mut rx) = context().await?;
    let state = seeded_send_state()?;
    let mut store = DraftStore::default();
    let generation = state.workspace_generation;

    let sub = Subdomain::parse("acme")?;
    dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![draft_save(sub.clone(), "fresh draft")],
    );
    let write = request(&listener).await?;

    dispatch_effects(
        None,
        &mut ctx,
        &state,
        vec![Effect::Query(QueryEffect::RefreshDrafts {
            generation,
            subdomain: sub,
            team_id: ACME,
        })],
    );
    assert_no_next_request(
        &listener,
        "RefreshDrafts must wait for in-flight draft write",
    )
    .await;

    store.apply(write).await?;
    let read = request(&listener).await?;
    store.serve_drafts(read, ACME).await?;

    let action = timeout(WAIT, rx.recv())
        .await?
        .ok_or("expected WorkspaceAction::DraftsRefreshed")?;
    match action {
        Action::Workspace(WorkspaceAction::DraftsRefreshed {
            generation: g,
            drafts,
        }) => {
            assert_eq!(g, generation);
            assert_eq!(drafts.len(), 1);
            assert_eq!(drafts[0].message, "fresh draft");
        }
        other => return Err(format!("unexpected action: {other:?}").into()),
    }
    Ok(())
}
