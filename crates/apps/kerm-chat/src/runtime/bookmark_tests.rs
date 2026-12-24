//! Runtime + reducer regression tests for overlapping bookmark toggle ordering and rollback fencing.

use std::{collections::HashSet, time::Duration};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::{Url, models::post::Post};
use kerm_chat_core::config::UserConfig;
use kerm_tui::ThemePreset;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::{net::TcpListener, sync::mpsc, time::timeout};
use uuid::Uuid;

use super::{
    RuntimeContext,
    draft_tests::{Request, assert_no_next_request, request as next_request},
    effects::dispatch_effects,
    tests::{isolated_config_store, make_api},
};
use crate::{
    action::{Action, SearchAction, reduce},
    state::{AppState, FocusPane, LoadStatus, Overlay, SearchTab},
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const WAIT: Duration = Duration::from_secs(3);
const TEAM: Uuid = Uuid::from_u128(701);
const CHANNEL: Uuid = Uuid::from_u128(702);
const USER: Uuid = Uuid::from_u128(703);
pub(super) const POST_ID: Uuid = Uuid::from_u128(704);

#[derive(Default)]
struct BookmarkStore {
    saved: HashSet<Uuid>,
}

impl BookmarkStore {
    fn parse_post_id(body: &[u8]) -> TestResult<Uuid> {
        let payload: Value = serde_json::from_slice(body)?;
        let raw = payload[0]["name"]
            .as_str()
            .ok_or("missing preference post id")?;
        Ok(Uuid::parse_str(raw)?)
    }

    async fn apply(&mut self, req: Request) -> TestResult<bool> {
        let post_id = Self::parse_post_id(&req.body)?;
        if req.line.starts_with("PUT /api/v4/users/me/preferences ") {
            self.saved.insert(post_id);
            req.respond("200 OK", json!({"status": "OK"})).await?;
            return Ok(true);
        }
        if req
            .line
            .starts_with("POST /api/v4/users/me/preferences/delete ")
        {
            self.saved.remove(&post_id);
            req.respond("200 OK", json!({"status": "OK"})).await?;
            return Ok(false);
        }
        Err(format!("unexpected bookmark request: {}", req.line).into())
    }

    async fn serve_flagged(&self, req: Request) -> TestResult {
        assert!(
            req.line.starts_with("GET /api/v4/users/me/posts/flagged?"),
            "expected flagged posts GET, got: {}",
            req.line
        );
        let mut order = Vec::new();
        let mut posts = serde_json::Map::new();
        for &id in &self.saved {
            order.push(json!(id));
            posts.insert(
                id.to_string(),
                json!({
                    "id": id,
                    "channel_id": CHANNEL,
                    "user_id": USER,
                    "message": "bookmark target",
                    "create_at": 1_700_000_000_000_u64,
                }),
            );
        }
        req.respond("200 OK", json!({"order": order, "posts": posts}))
            .await
    }
}

pub(super) struct Harness {
    _temp_dir: TempDir,
    pub(super) listener: TcpListener,
    pub(super) ctx: RuntimeContext,
    pub(super) rx: mpsc::Receiver<Action>,
    pub(super) state: AppState,
}

impl Harness {
    pub(super) async fn new() -> TestResult<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let url = Url::parse(&format!("http://{}", listener.local_addr()?))?;
        let (tx, rx) = mpsc::channel(16);
        let (temp_dir, store) = isolated_config_store()?;
        let ctx = RuntimeContext::new(
            (Some(make_api(url)?), super::EndpointOverrides::default()),
            store,
            (UserConfig::default(), kerm_tui::TuiPreferences::default()),
            tx,
            kerm_tui::NotifyCapabilities::detect_from_env(|_| None),
        );
        let mut state = AppState::new(ThemePreset::Charm);
        state.servers = serde_json::from_value(json!([
            {"id": TEAM, "name": "acme", "display_name": "Acme", "team_id": TEAM}
        ]))?;
        state.me = Some(serde_json::from_value(
            json!({"id": USER, "user_id": 55, "username": "me"}),
        )?);
        state.channels = serde_json::from_value(json!([
            {"id": CHANNEL, "team_id": TEAM, "type": "O", "name": "general", "display_name": "General"}
        ]))?;
        let post: Post = serde_json::from_value(json!({
            "id": POST_ID,
            "channel_id": CHANNEL,
            "user_id": USER,
            "message": "bookmark target",
            "create_at": 1_700_000_000_000_u64,
        }))?;
        state.active_channel_id = Some(CHANNEL);
        state.stream.buffer.posts.push(post);
        state.stream.selected_post_id = Some(POST_ID);
        state.focus = FocusPane::Messages;
        state.load_status = LoadStatus::Ready;
        state.rebuild_sidebar();
        Ok(Self {
            _temp_dir: temp_dir,
            listener,
            ctx,
            rx,
            state,
        })
    }

    pub(super) fn press_messages_key(&mut self, code: KeyCode, modifiers: KeyModifiers) {
        self.state.focus = FocusPane::Messages;
        let effects = reduce(&mut self.state, Action::Key(KeyEvent::new(code, modifiers)));
        dispatch_effects(None, &mut self.ctx, &self.state, effects);
    }

    fn press_bookmark(&mut self) {
        self.press_messages_key(KeyCode::Char('b'), KeyModifiers::NONE);
    }

    async fn drain_bookmark_succeeded(&mut self, expected_reqs: &[u64]) -> TestResult {
        for &expected_req in expected_reqs {
            let ok_action = timeout(WAIT, self.rx.recv())
                .await?
                .ok_or("missing SetFlaggedSucceeded action")?;
            assert!(matches!(
                &ok_action,
                Action::Search(SearchAction::SetFlaggedSucceeded { request_id, post_id, .. })
                    if *request_id == expected_req && *post_id == POST_ID
            ));
            let effects = reduce(&mut self.state, ok_action);
            dispatch_effects(None, &mut self.ctx, &self.state, effects);
        }
        Ok(())
    }

    pub(super) async fn assert_no_pending_action(&mut self) {
        let pending = timeout(Duration::from_millis(80), self.rx.recv()).await;
        assert!(
            pending.is_err(),
            "unexpected UI action arrived: {pending:?}"
        );
    }

    async fn reload_saved_and_assert(
        &mut self,
        store: &BookmarkStore,
        expected_saved: bool,
    ) -> TestResult {
        self.state.focus = FocusPane::Composer;
        self.state.clear_composer();
        self.state.composer.insert_str("/saved");
        let effects = reduce(
            &mut self.state,
            Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        );
        dispatch_effects(None, &mut self.ctx, &self.state, effects);

        let req = next_request(&self.listener).await?;
        store.serve_flagged(req).await?;

        let action = timeout(WAIT, self.rx.recv())
            .await?
            .ok_or("missing FlaggedLoaded action")?;
        let effects = reduce(&mut self.state, action);
        dispatch_effects(None, &mut self.ctx, &self.state, effects);

        assert_eq!(
            self.state.flagged_post_ids.contains(&POST_ID),
            expected_saved
        );
        assert!(matches!(
            &self.state.overlay,
            Overlay::Search(modal)
                if modal.tab == SearchTab::Saved
                    && !modal.loading
                    && modal.saved_posts.iter().any(|p| p.id == POST_ID) == expected_saved
        ));
        Ok(())
    }
}

#[tokio::test]
async fn overlapping_bookmark_toggle_late_success_preserves_last_choice() -> TestResult {
    let mut h = Harness::new().await?;
    let mut store = BookmarkStore::default();

    // 1. First toggle (save) hits HTTP and is delayed.
    h.press_bookmark();
    assert!(h.state.flagged_post_ids.contains(&POST_ID));
    let first = next_request(&h.listener).await?;
    assert!(first.line.starts_with("PUT /api/v4/users/me/preferences "));

    // 2. Second toggle (unsave) while the first is still in flight must wait for the first.
    h.press_bookmark();
    assert!(!h.state.flagged_post_ids.contains(&POST_ID));
    assert_no_next_request(
        &h.listener,
        "second bookmark toggle reached HTTP before the first completed",
    )
    .await;

    // 3. Delayed first request succeeds, then the second request (unsave) runs and succeeds.
    assert!(store.apply(first).await?);
    let second = next_request(&h.listener).await?;
    assert!(!store.apply(second).await?);
    h.drain_bookmark_succeeded(&[1, 2]).await?;
    h.assert_no_pending_action().await;
    assert!(h.state.bookmark_requests.is_empty());

    // 4. UI state and the next Saved reload both reflect the final choice (unsaved).
    assert!(!h.state.flagged_post_ids.contains(&POST_ID));
    h.reload_saved_and_assert(&store, false).await
}

#[tokio::test]
async fn overlapping_bookmark_toggle_late_failure_does_not_roll_back_newer_choice() -> TestResult {
    let mut h = Harness::new().await?;
    let mut store = BookmarkStore::default();

    // 1. Toggle 1 (save) hits HTTP and is delayed.
    h.press_bookmark();
    assert!(h.state.flagged_post_ids.contains(&POST_ID));
    let first = next_request(&h.listener).await?;
    assert!(first.line.starts_with("PUT /api/v4/users/me/preferences "));

    // 2. Toggle 2 (unsave) then Toggle 3 (save) while Toggle 1 is still in flight.
    h.press_bookmark();
    assert!(!h.state.flagged_post_ids.contains(&POST_ID));
    h.press_bookmark();
    assert!(h.state.flagged_post_ids.contains(&POST_ID));

    // 3. Delayed Toggle 1 fails with 500; Toggle 2 (unsave) and Toggle 3 (save) run in order.
    first
        .respond(
            "500 Internal Server Error",
            json!({"id": "err", "message": "stale save failed", "status_code": 500}),
        )
        .await?;
    let second = next_request(&h.listener).await?;
    assert!(!store.apply(second).await?);
    let third = next_request(&h.listener).await?;
    assert!(store.apply(third).await?);

    // 4. Explicitly receive and reduce the stale SetFlaggedFailed action from Toggle 1.
    let stale_failure = timeout(WAIT, h.rx.recv())
        .await?
        .ok_or("missing stale SetFlaggedFailed action")?;
    assert!(
        matches!(
            &stale_failure,
            Action::Search(SearchAction::SetFlaggedFailed(_, 1, post_id, _))
                if *post_id == POST_ID
        ),
        "expected stale SetFlaggedFailed for Toggle 1, got {stale_failure:?}"
    );
    let effects = reduce(&mut h.state, stale_failure);
    dispatch_effects(None, &mut h.ctx, &h.state, effects);
    h.drain_bookmark_succeeded(&[2, 3]).await?;
    h.assert_no_pending_action().await;
    assert!(h.state.bookmark_requests.is_empty());

    // 5. Stale failure from Toggle 1 must NOT roll back Toggle 3's saved state or show an error.
    assert!(
        h.state.flagged_post_ids.contains(&POST_ID),
        "stale bookmark failure rolled back the newer saved choice"
    );
    assert!(
        !matches!(
            h.state.banner.as_ref().map(|b| b.kind),
            Some(crate::state::BannerKind::Error)
        ),
        "stale bookmark failure surfaced an error banner: {:?}",
        h.state.banner
    );
    h.reload_saved_and_assert(&store, true).await
}

#[tokio::test]
async fn latest_bookmark_failure_rolls_back_and_surfaces_error() -> TestResult {
    let mut h = Harness::new().await?;

    // Single toggle (save) fails with 500 and is NOT superseded by a newer toggle.
    h.press_bookmark();
    assert!(h.state.flagged_post_ids.contains(&POST_ID));
    let req = next_request(&h.listener).await?;
    assert!(req.line.starts_with("PUT /api/v4/users/me/preferences "));
    req.respond(
        "500 Internal Server Error",
        json!({"id": "err", "message": "save failed", "status_code": 500}),
    )
    .await?;

    let action = timeout(WAIT, h.rx.recv())
        .await?
        .ok_or("missing SetFlaggedFailed action")?;
    let effects = reduce(&mut h.state, action);
    dispatch_effects(None, &mut h.ctx, &h.state, effects);

    assert!(!h.state.flagged_post_ids.contains(&POST_ID));
    assert!(matches!(
        h.state.banner.as_ref().map(|b| b.kind),
        Some(crate::state::BannerKind::Error)
    ));
    Ok(())
}

#[tokio::test]
async fn saved_reload_waits_for_inflight_bookmark_toggle() -> TestResult {
    let mut h = Harness::new().await?;
    let mut store = BookmarkStore::default();

    // Start a bookmark save and hold it at HTTP.
    h.press_bookmark();
    let held = next_request(&h.listener).await?;
    assert!(held.line.starts_with("PUT /api/v4/users/me/preferences "));

    // Trigger /saved while the bookmark write is still in flight.
    h.state.focus = FocusPane::Composer;
    h.state.clear_composer();
    h.state.composer.insert_str("/saved");
    let effects = reduce(
        &mut h.state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    dispatch_effects(None, &mut h.ctx, &h.state, effects);
    assert_no_next_request(
        &h.listener,
        "Saved reload hit HTTP before pending bookmark write finished",
    )
    .await;

    // Once the held bookmark write completes, /saved fetches the updated server state.
    assert!(store.apply(held).await?);
    let flagged_req = next_request(&h.listener).await?;
    store.serve_flagged(flagged_req).await?;

    for _ in 0..2 {
        let action = timeout(WAIT, h.rx.recv())
            .await?
            .ok_or("missing bookmark completion or FlaggedLoaded action")?;
        let effects = reduce(&mut h.state, action);
        dispatch_effects(None, &mut h.ctx, &h.state, effects);
    }
    assert!(h.state.bookmark_requests.is_empty());

    assert!(h.state.flagged_post_ids.contains(&POST_ID));
    assert!(matches!(
        &h.state.overlay,
        Overlay::Search(modal)
            if modal.tab == SearchTab::Saved
                && !modal.loading
                && modal.saved_posts.iter().any(|p| p.id == POST_ID)
    ));
    Ok(())
}
