//! Deterministic TEA reducer tests for post actions:
//! mark unread (`U`), copy permalink (`K`), copy post ID (`I`), and ephemeral guards.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::{
    Subdomain,
    models::{
        channel::Channel,
        post::{EPHEMERAL_POST_TYPE, Post, PostList},
        server::Server,
        thread::ThreadSummary,
        user::CurrentUser,
    },
};
use kerm_tui::ThemePreset;
use rust_i18n::t;
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, MediaEffect, PostAction, PostEffect, QueryEffect,
    params::{CopyKind, MarkPostUnreadParams, MarkThreadUnreadParams},
    reduce,
};
use crate::state::{AppState, BannerKind, FocusPane, MainView};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn seeded_state() -> Result<(AppState, Uuid, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Charm);
    let team_id = Uuid::from_u128(100);
    let me_id = Uuid::from_u128(10);
    let ch_id = Uuid::from_u128(1);
    let srv: Server = serde_json::from_value(json!({
        "id": team_id,
        "name": "acme",
        "display_name": "Acme",
        "team_id": team_id,
    }))?;
    let me: CurrentUser = serde_json::from_value(json!({
        "id": me_id,
        "user_id": 10,
        "username": "me",
    }))?;
    let ch: Channel = serde_json::from_value(json!({
        "id": ch_id,
        "team_id": team_id,
        "type": "O",
        "display_name": "General",
        "name": "general",
    }))?;
    state.servers = vec![srv];
    state.active_server_idx = 0;
    state.me = Some(me);
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.rebuild_sidebar();
    Ok((state, team_id, me_id, ch_id))
}

fn make_post(
    channel_id: Uuid,
    id: u128,
    create_at: u64,
    root_id: Option<Uuid>,
    message: &str,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(10),
        "root_id": root_id,
        "message": message,
        "create_at": create_at,
    }))
}

fn make_ephemeral(
    channel_id: Uuid,
    id: u128,
    root_id: Option<Uuid>,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::nil(),
        "root_id": root_id,
        "message": "Only visible to you",
        "type": EPHEMERAL_POST_TYPE,
        "create_at": 2_000,
    }))
}

fn press_char(state: &mut AppState, ch: char) -> Vec<Effect> {
    let modifiers = if ch.is_ascii_uppercase() {
        KeyModifiers::SHIFT
    } else {
        KeyModifiers::NONE
    };
    reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Char(ch), modifiers)),
    )
}

#[test]
fn channel_mark_unread_sets_divider_and_suppresses_read_receipt() -> TestResult {
    let (mut state, team_id, me_id, ch_id) = seeded_state()?;
    let p1 = make_post(ch_id, 11, 1_000, None, "first")?;
    let p2 = make_post(ch_id, 12, 2_000, None, "second")?;
    state.stream.buffer.posts = vec![p1.clone(), p2];
    state.stream.selected_post_id = Some(p1.id);
    state.unread_divider_at = Some(500);
    state.focus = FocusPane::Messages;
    let generation = state.workspace_generation;

    let effects = press_char(&mut state, 'U');
    assert_eq!(state.unread_divider_at, Some(999));
    assert!(state.suppress_channel_read_receipt);
    assert_eq!(state.last_viewed_post.get(&ch_id), None);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.text.as_str()),
        Some(t!("messages.marked_unread").as_ref())
    );
    assert_eq!(
        effects,
        vec![Effect::Post(PostEffect::MarkPostUnread(
            MarkPostUnreadParams {
                generation,
                subdomain: Subdomain::parse("acme")?,
                team_id,
                channel_id: ch_id,
                user_id: me_id,
                post_id: p1.id,
                prev_unread_divider_at: Some(500),
            }
        ))]
    );

    let tail_effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE)),
    );
    assert!(
        !tail_effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::MarkChannelViewed { .. }))),
        "manual mark-unread must suppress immediate MarkChannelViewed: {tail_effects:?}"
    );
    Ok(())
}

#[test]
fn channel_mark_unread_emits_read_receipt_when_returning_to_channel() -> TestResult {
    let (mut state, team_id, _me_id, ch_a) = seeded_state()?;
    let ch_b = Uuid::from_u128(2);
    state.channels.push(serde_json::from_value(json!({
        "id": ch_b, "team_id": team_id, "type": "O", "display_name": "Dev", "name": "dev",
    }))?);
    state.rebuild_sidebar();

    let (p1, p2) = (
        make_post(ch_a, 11, 1_000, None, "first")?,
        make_post(ch_a, 12, 2_000, None, "second")?,
    );
    let p2_id = p2.id;
    state.stream.buffer.posts = vec![p1.clone(), p2.clone()];
    state.stream.selected_post_id = Some(p1.id);
    state.last_viewed_post.insert(ch_a, p2_id);
    state.focus = FocusPane::Messages;
    let generation = state.workspace_generation;

    let _ = press_char(&mut state, 'U');
    assert!(state.suppress_channel_read_receipt);
    assert_eq!(
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE))
        ),
        Vec::new()
    );

    let _ = super::workspace::open_channel_by_id(&mut state, ch_b);
    assert!(!state.suppress_channel_read_receipt);
    let _ = super::workspace::open_channel_by_id(&mut state, ch_a);
    let request_id = state.posts_request_id;
    let return_effects = reduce(
        &mut state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id: ch_a,
            request_id,
            posts: post_list_of(vec![p1, p2]),
            users: Vec::new(),
            reset_scroll: true,
            is_around: false,
        }),
    );
    assert_eq!(
        return_effects,
        vec![Effect::Post(PostEffect::MarkChannelViewed {
            generation,
            subdomain: Subdomain::parse("acme")?,
            channel_id: ch_a,
            post_id: p2_id,
        })]
    );
    Ok(())
}

fn post_list_of(posts: Vec<Post>) -> PostList {
    let order = posts.iter().rev().map(|p| p.id).collect();
    let map = posts.into_iter().map(|p| (p.id, p)).collect();
    PostList {
        order,
        posts: map,
        next_post_id: None,
        prev_post_id: None,
        has_next: false,
        has_limitation: false,
    }
}

#[test]
fn channel_mark_unread_ack_refreshes_channels() -> TestResult {
    let (mut state, team_id, _me_id, _ch_id) = seeded_state()?;
    let generation = state.workspace_generation;

    let stale_ack = reduce(
        &mut state,
        Action::Post(PostAction::MarkedUnread {
            generation: generation + 1,
            subdomain: Subdomain::parse("acme")?,
            team_id,
        }),
    );
    assert_eq!(stale_ack, Vec::new());

    let ack = reduce(
        &mut state,
        Action::Post(PostAction::MarkedUnread {
            generation,
            subdomain: Subdomain::parse("acme")?,
            team_id,
        }),
    );
    assert_eq!(
        ack,
        vec![Effect::Query(QueryEffect::RefreshChannels {
            generation,
            subdomain: Subdomain::parse("acme")?,
            team_id,
        })]
    );
    Ok(())
}

#[test]
fn channel_mark_unread_failure_rolls_back_divider() -> TestResult {
    let (mut state, team_id, _me_id, ch_id) = seeded_state()?;
    state.unread_divider_at = Some(999);
    state.suppress_channel_read_receipt = true;
    let generation = state.workspace_generation;

    let stale_err = reduce(
        &mut state,
        Action::Post(PostAction::MarkUnreadFailed {
            generation: generation + 1,
            channel_id: ch_id,
            prev_unread_divider_at: Some(500),
            message: "stale".to_owned(),
        }),
    );
    assert_eq!(stale_err, Vec::new());
    assert_eq!(state.unread_divider_at, Some(999));

    let err_effects = reduce(
        &mut state,
        Action::Post(PostAction::MarkUnreadFailed {
            generation,
            channel_id: ch_id,
            prev_unread_divider_at: Some(500),
            message: "Network error".to_owned(),
        }),
    );
    assert_eq!(state.unread_divider_at, Some(500));
    assert!(!state.suppress_channel_read_receipt);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    assert_eq!(
        err_effects,
        vec![Effect::Query(QueryEffect::RefreshChannels {
            generation,
            subdomain: Subdomain::parse("acme")?,
            team_id,
        })]
    );
    Ok(())
}

#[test]
fn thread_mark_unread_emits_mark_thread_unread_with_root_and_selected_post() -> TestResult {
    let (mut state, team_id, _me_id, ch_id) = seeded_state()?;
    let root = make_post(ch_id, 20, 1_000, None, "root")?;
    let reply = make_post(ch_id, 21, 2_000, Some(root.id), "reply")?;
    let _ = state.open_thread(ch_id, root.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts = vec![root.clone(), reply.clone()];
        thread.stream.selected_post_id = Some(reply.id);
    }
    state.focus = FocusPane::ThreadMessages;
    let generation = state.workspace_generation;

    let effects = press_char(&mut state, 'U');
    assert_eq!(
        state.banner.as_ref().map(|b| b.text.as_str()),
        Some(t!("messages.marked_unread").as_ref())
    );
    assert!(effects.contains(&Effect::Post(PostEffect::MarkThreadUnread(
        MarkThreadUnreadParams {
            generation,
            subdomain: Subdomain::parse("acme")?,
            team_id,
            thread_id: root.id,
            post_id: reply.id,
        }
    ))));
    Ok(())
}

#[test]
fn copy_permalink_and_post_id_work_in_channel_thread_and_threads_list() -> TestResult {
    let (mut state, _team_id, _me_id, ch_id) = seeded_state()?;
    let root = make_post(ch_id, 30, 1_000, None, "hello")?;
    let reply = make_post(ch_id, 31, 2_000, Some(root.id), "reply")?;
    state.stream.buffer.posts = vec![root.clone()];
    state.stream.selected_post_id = Some(root.id);
    state.focus = FocusPane::Messages;

    assert_copy_permalink_and_id(&mut state, root.id);

    let _ = state.open_thread(ch_id, root.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts = vec![root.clone(), reply.clone()];
        thread.stream.selected_post_id = Some(reply.id);
    }
    state.focus = FocusPane::ThreadMessages;

    assert_copy_permalink_and_id(&mut state, reply.id);

    let summary: ThreadSummary = serde_json::from_value(json!({
        "id": root.id,
        "reply_count": 1,
        "last_reply_at": 2_000,
        "last_viewed_at": 2_000,
        "participants": [],
        "unread_replies": 0,
        "unread_mentions": 0,
        "is_following": true,
        "post": {
            "id": root.id,
            "channel_id": ch_id,
            "user_id": Uuid::from_u128(10),
            "message": "hello",
            "create_at": 1_000,
        }
    }))?;
    state.threads_view.inbox.threads = vec![summary];
    state.threads_view.selected_index = 0;
    state.main_view = MainView::Threads;
    state.focus = FocusPane::ThreadsList;

    assert_eq!(
        press_char(&mut state, 'K'),
        vec![Effect::Media(MediaEffect::CopyToClipboard {
            text: format!("https://acme.kchat.infomaniak.com/acme/pl/{}", root.id),
            kind: CopyKind::Permalink,
        })]
    );
    Ok(())
}

fn assert_copy_permalink_and_id(state: &mut AppState, post_id: Uuid) {
    assert_eq!(
        press_char(state, 'K'),
        vec![Effect::Media(MediaEffect::CopyToClipboard {
            text: format!("https://acme.kchat.infomaniak.com/acme/pl/{post_id}"),
            kind: CopyKind::Permalink,
        })]
    );
    assert_eq!(
        press_char(state, 'I'),
        vec![Effect::Media(MediaEffect::CopyToClipboard {
            text: post_id.to_string(),
            kind: CopyKind::PostId,
        })]
    );
}

fn assert_ephemeral_post_actions_rejected(state: &mut AppState, expected: &str) {
    for ch in ['U', 'K', 'I'] {
        state.clear_banner();
        assert_eq!(press_char(state, ch), Vec::new());
        assert_eq!(
            state.banner.as_ref().map(|b| b.text.as_str()),
            Some(expected)
        );
    }
}

#[test]
fn ephemeral_posts_reject_mark_unread_copy_permalink_and_copy_post_id() -> TestResult {
    let (mut state, _team_id, _me_id, ch_id) = seeded_state()?;
    let root = make_post(ch_id, 40, 1_000, None, "root")?;
    let channel_ephemeral = make_ephemeral(ch_id, 41, None)?;
    let thread_ephemeral = make_ephemeral(ch_id, 42, Some(root.id))?;
    state.stream.buffer.posts = vec![root.clone(), channel_ephemeral.clone()];
    state.stream.selected_post_id = Some(channel_ephemeral.id);

    let expected = t!("messages.ephemeral_action_unsupported").into_owned();
    state.focus = FocusPane::Messages;
    assert_ephemeral_post_actions_rejected(&mut state, &expected);

    let _ = state.open_thread(ch_id, root.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts = vec![root, thread_ephemeral.clone()];
        thread.stream.selected_post_id = Some(thread_ephemeral.id);
    }
    state.focus = FocusPane::ThreadMessages;
    assert_ephemeral_post_actions_rejected(&mut state, &expected);
    Ok(())
}
