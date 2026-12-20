//! TEA reducer unit tests for inline ephemeral posts, Pusher `ephemeral_message`,
//! interactive safeguards, live refresh retention, and pagination cursor safety.

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::{
    channel::Channel,
    command::{CommandResponse, CommandResponseType},
    post::{EPHEMERAL_POST_TYPE, Post, PostList},
    server::Server,
    user::CurrentUser,
};
use kerm_chat_rt::{EVENT_EPHEMERAL_MESSAGE, EventScope, RealtimeEvent};
use kerm_tui::ThemePreset;
use rust_i18n::t;
use serde_json::json;
use uuid::Uuid;

use super::{Action, Effect, MediaEffect, WorkspaceAction, params::CopyKind, reduce};
use crate::state::{
    AppState, BannerKind, FocusPane, LoadedPostPage, MAX_CHANNEL_POSTS_BUFFER, Overlay,
    PaginationState,
};

fn seeded_state() -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Charm);
    let srv: Server = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440000","name":"acme","display_name":"Acme","team_id":"550e8400-e29b-41d4-a716-446655440000"}"#,
    )?;
    let me: CurrentUser = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440010","user_id":10,"username":"me"}"#,
    )?;
    let ch_gen: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let ch_dev: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440002","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"Dev","name":"dev"}"#,
    )?;
    let (gen_id, dev_id) = (ch_gen.id, ch_dev.id);
    state.servers = vec![srv];
    state.active_server_idx = 0;
    state.me = Some(me);
    state.channels = vec![ch_gen, ch_dev];
    state.active_channel_id = Some(gen_id);
    state.rebuild_sidebar();
    Ok((state, gen_id, dev_id))
}

fn make_post(
    channel_id: Uuid,
    id: u128,
    create_at: u64,
    message: &str,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(10),
        "message": message,
        "create_at": create_at,
    }))
}

fn make_ephemeral_post(
    channel_id: Uuid,
    id: u128,
    create_at: u64,
    message: &str,
    root_id: Option<Uuid>,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::nil(),
        "root_id": root_id,
        "message": message,
        "type": EPHEMERAL_POST_TYPE,
        "create_at": create_at,
        "props": {
            "from_bot": "true",
            "override_username": "kChat"
        }
    }))
}

fn press_key(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    reduce(state, Action::Key(KeyEvent::new(code, KeyModifiers::NONE)))
}

fn dispatch_ephemeral_event(state: &mut AppState, payload: serde_json::Value) -> Vec<Effect> {
    reduce(
        state,
        Action::Realtime {
            generation: state.workspace_generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Posts,
                channel: Some("private-user.10".to_owned()),
                event_name: EVENT_EPHEMERAL_MESSAGE.to_owned(),
                data: Some(payload),
            },
        },
    )
}

#[test]
fn realtime_ephemeral_event_injects_into_active_channel_and_ignores_other_channels()
-> Result<(), serde_json::Error> {
    let (mut state, gen_id, dev_id) = seeded_state()?;

    let channel_payload = json!({
        "post": json!({
            "id": "",
            "channel_id": gen_id,
            "message": "Your reminders list",
            "create_at": 1_750_000_000_000_u64,
            "props": {
                "override_username": "kChat",
                "attachments": [{ "title": "Reminders", "text": "No upcoming reminders" }]
            }
        }).to_string()
    });
    assert_eq!(dispatch_ephemeral_event(&mut state, channel_payload), []);
    assert_eq!(state.stream.buffer.posts.len(), 1);
    assert!(state.stream.buffer.posts[0].is_ephemeral());
    assert_eq!(state.stream.buffer.posts[0].message, "Your reminders list");
    assert_eq!(state.stream.buffer.posts[0].message_attachments().len(), 1);

    let other_payload = json!({
        "post": { "channel_id": dev_id, "message": "Other channel secret" }
    });
    assert_eq!(dispatch_ephemeral_event(&mut state, other_payload), []);
    assert_eq!(state.stream.buffer.posts.len(), 1);
    Ok(())
}

#[test]
fn realtime_ephemeral_event_injects_into_matching_open_thread_without_effects()
-> Result<(), serde_json::Error> {
    let (mut state, _, dev_id) = seeded_state()?;
    let root_id = Uuid::from_u128(0xabcd);
    let root = make_post(dev_id, 0xabcd, 1_000, "Root message")?;
    let _ = state.open_thread(dev_id, root);

    let thread_payload = json!({
        "post": {
            "channel_id": dev_id,
            "root_id": root_id,
            "message": "Thread-only hint",
            "create_at": 2_000_u64
        }
    });
    assert_eq!(dispatch_ephemeral_event(&mut state, thread_payload), []);
    assert!(state.stream.buffer.posts.is_empty());
    let thread_posts = state
        .thread
        .as_deref()
        .map(|t| &t.stream.buffer.posts)
        .ok_or_else(|| serde_json::Error::io(std::io::Error::other("missing thread")))?;
    assert_eq!(thread_posts.len(), 2);
    assert!(thread_posts[1].is_ephemeral());
    assert_eq!(thread_posts[1].message, "Thread-only hint");
    Ok(())
}

#[test]
fn ephemeral_post_survives_live_refresh_and_clears_on_channel_switch_or_clear()
-> Result<(), serde_json::Error> {
    let (mut state, gen_id, _) = seeded_state()?;
    let p1 = make_post(gen_id, 1, 1_000, "First")?;
    let eph = make_ephemeral_post(gen_id, 2, 1_500, "Ephemeral notice", None)?;
    let p2 = make_post(gen_id, 3, 2_000, "Second")?;
    state.stream.buffer.posts = vec![p1.clone(), eph.clone()];
    let req_id = state.next_posts_request_id();

    let mut posts_map = BTreeMap::new();
    posts_map.insert(p1.id, p1.clone());
    posts_map.insert(p2.id, p2.clone());
    state.apply_post_list(
        LoadedPostPage {
            channel_id: gen_id,
            request_id: req_id,
            posts: PostList {
                order: vec![p2.id, p1.id],
                posts: posts_map,
                next_post_id: None,
                prev_post_id: None,
                has_next: false,
                has_limitation: false,
            },
            users: Vec::new(),
            is_around: false,
        },
        false,
    );
    assert_eq!(
        state
            .stream
            .buffer
            .posts
            .iter()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        vec![p1.id, eph.id, p2.id]
    );

    // `/clear` clears ephemeral posts along with local scrollback.
    state.composer.insert_str("/clear");
    let _ = press_key(&mut state, KeyCode::Enter);
    assert!(state.stream.buffer.posts.is_empty());

    // Channel switch (`reset_active_channel_state`) also clears ephemeral posts.
    assert!(state.inject_ephemeral_post(eph));
    assert_eq!(state.stream.buffer.posts.len(), 1);
    state.reset_active_channel_state();
    assert!(state.stream.buffer.posts.is_empty());
    Ok(())
}

#[test]
fn ephemeral_post_actions_dismiss_guard_and_copy() -> Result<(), serde_json::Error> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gen_id, _) = seeded_state()?;
    let generation = state.workspace_generation;
    let response = CommandResponse {
        response_type: Some(CommandResponseType::Ephemeral),
        attachments: vec![json!({ "title": "Reminder Card", "text": "Standup at 10:00" })],
        ..CommandResponse::default()
    };
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandExecuted {
            generation,
            channel_id: gen_id,
            root_id: None,
            command_name: "/reminders".to_owned(),
            response: Box::new(response),
        }),
    );
    assert_eq!(state.stream.buffer.posts.len(), 1);
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(state.stream.buffer.posts[0].id);

    let copy_effects = press_key(&mut state, KeyCode::Char('y'));
    assert!(matches!(
        copy_effects.as_slice(),
        [Effect::Media(MediaEffect::CopyToClipboard { text, kind: CopyKind::Text })]
            if text.contains("Reminder Card")
    ));

    let expected_msg = t!("messages.ephemeral_action_unsupported").into_owned();
    for key in [
        KeyCode::Char('e'),
        KeyCode::Char('r'),
        KeyCode::Char('b'),
        KeyCode::Char('m'),
        KeyCode::Enter,
    ] {
        state.clear_banner();
        assert_eq!(press_key(&mut state, key), []);
        assert_eq!(state.overlay, Overlay::None);
        assert!(state.thread.is_none());
        assert_eq!(
            state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
            Some((BannerKind::Info, expected_msg.as_str()))
        );
    }

    state.clear_banner();
    assert_eq!(press_key(&mut state, KeyCode::Char('d')), []);
    assert_eq!(state.overlay, Overlay::None);
    assert!(state.stream.buffer.posts.is_empty());
    assert_eq!(state.stream.selected_post_id, None);
    Ok(())
}

#[test]
fn thread_ephemeral_post_dismisses_locally_with_d() -> Result<(), serde_json::Error> {
    let (mut state, gen_id, _) = seeded_state()?;
    let root_id = Uuid::from_u128(0x5555);
    let root = make_post(gen_id, 0x5555, 1_000, "Root")?;
    let _ = state.open_thread(gen_id, root);

    let eph = make_ephemeral_post(gen_id, 0x6666, 2_000, "Thread ephemeral", Some(root_id))?;
    let eph_id = eph.id;
    assert!(state.inject_ephemeral_post(eph));
    state.focus = FocusPane::ThreadMessages;
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = Some(eph_id);
    }

    let effects = press_key(&mut state, KeyCode::Char('d'));
    assert_eq!(effects, []);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state.thread.as_deref().map(|t| t.stream.buffer.posts.len()),
        Some(1)
    );
    Ok(())
}

#[test]
fn sync_channel_post_cursors_skips_ephemeral_posts() -> Result<(), serde_json::Error> {
    let (mut state, gen_id, _) = seeded_state()?;
    let p1 = make_post(gen_id, 1, 1_000, "oldest real")?;
    let eph_old = make_ephemeral_post(gen_id, 2, 1_500, "ephemeral old", None)?;
    let p2 = make_post(gen_id, 3, 2_000, "middle real")?;
    let eph_new = make_ephemeral_post(gen_id, 4, 2_500, "ephemeral new", None)?;
    let p3 = make_post(gen_id, 5, 3_000, "newest real")?;
    state.stream.buffer.posts = vec![p1.clone(), eph_old, p2.clone(), eph_new, p3.clone()];
    state.oldest_post_id = Some(p1.id);
    state.newest_post_id = Some(p3.id);

    state.remove_post_by_id(p1.id);
    assert_eq!(state.oldest_post_id, Some(p2.id));
    state.remove_post_by_id(p3.id);
    assert_eq!(state.newest_post_id, Some(p2.id));
    Ok(())
}

#[test]
fn prepend_older_posts_at_buffer_cap_skips_leading_ephemeral_post() -> Result<(), serde_json::Error>
{
    let (mut state, gen_id, _) = seeded_state()?;
    let req_id = state.next_older_posts_request_id();
    let eph_earliest = make_ephemeral_post(gen_id, 9_999, 10, "earliest ephemeral", None)?;
    let mut existing = vec![eph_earliest];
    let existing_real = MAX_CHANNEL_POSTS_BUFFER - 11;
    for i in 0..existing_real {
        let id = 100 + i as u128;
        existing.push(make_post(
            gen_id,
            id,
            u64::try_from(id).unwrap_or(0) * 1_000,
            "real",
        )?);
    }
    state.stream.buffer.posts = existing;
    state.oldest_post_id = Some(Uuid::from_u128(100));

    let mut order = Vec::new();
    let mut posts = BTreeMap::new();
    for i in (50_u128..=80_u128).rev() {
        let post = make_post(gen_id, i, u64::try_from(i).unwrap_or(0) * 1_000, "older")?;
        order.push(post.id);
        posts.insert(post.id, post);
    }
    state.prepend_older_posts(LoadedPostPage {
        channel_id: gen_id,
        request_id: req_id,
        posts: PostList {
            order,
            posts,
            next_post_id: Some(Uuid::from_u128(49)),
            prev_post_id: None,
            has_next: true,
            has_limitation: false,
        },
        users: Vec::new(),
        is_around: false,
    });
    assert_eq!(state.stream.buffer.posts.len(), MAX_CHANNEL_POSTS_BUFFER);
    assert_eq!(state.pagination, PaginationState::Exhausted);
    assert_ne!(state.oldest_post_id, Some(Uuid::from_u128(9_999)));
    assert_eq!(state.oldest_post_id, Some(Uuid::from_u128(71)));
    Ok(())
}
