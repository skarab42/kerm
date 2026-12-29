//! Deterministic TEA reducer tests for post pin/unpin (`P`, `/pin`), rollback fencing,
//! keymap preset coverage, and realtime `post_edited` `is_pinned` updates.

use kerm_chat_api::models::{
    channel::Channel,
    post::{EPHEMERAL_POST_TYPE, Post},
    server::Server,
    user::CurrentUser,
};
use kerm_chat_rt::{EventScope, RealtimeEvent};
use kerm_tui::{
    KeymapPreset, ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers},
};
use rust_i18n::t;
use serde_json::json;
use uuid::Uuid;

use super::{Action, Effect, PostAction, PostEffect, reduce};
use crate::{
    keymap::{ChatKeymap, ChatMessagesAction},
    state::{AppState, BannerKind, FocusPane, LoadStatus},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn seeded_state() -> Result<(AppState, Uuid, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let (team_id, me_id, ch_id) = (
        Uuid::from_u128(200),
        Uuid::from_u128(20),
        Uuid::from_u128(2),
    );
    let srv: Server = serde_json::from_value(json!({
        "id": team_id, "name": "acme", "display_name": "Acme", "team_id": team_id,
    }))?;
    let me: CurrentUser =
        serde_json::from_value(json!({"id": me_id, "user_id": 20, "username": "me"}))?;
    let ch: Channel = serde_json::from_value(json!({
        "id": ch_id, "team_id": team_id, "type": "O", "display_name": "General", "name": "general",
    }))?;
    state.servers = vec![srv];
    state.active_server_idx = 0;
    state.me = Some(me);
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    Ok((state, team_id, me_id, ch_id))
}

fn make_post(id: Uuid, ch_id: Uuid, user_id: Uuid, msg: &str, pinned: bool) -> Post {
    let mut post = crate::test_helpers::test_post(id, ch_id, user_id, msg);
    post.is_pinned = pinned;
    post
}

fn open_thread_with_posts(state: &mut AppState, ch_id: Uuid, root: &Post, replies: &[Post]) {
    state.open_thread(ch_id, root.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts.extend(replies.iter().cloned());
        thread.stream.selected_post_id = Some(root.id);
    }
}

fn press_shift_p(state: &mut AppState) -> Vec<Effect> {
    reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Char('P'), Modifiers::SHIFT)),
    )
}

fn submit_slash_pin(state: &mut AppState, in_thread: bool) -> Vec<Effect> {
    if in_thread {
        if let Some(thread) = state.thread.as_deref_mut() {
            thread.composer.insert_str("/pin");
        }
        state.focus = FocusPane::ThreadComposer;
    } else {
        state.composer.insert_str("/pin");
        state.focus = FocusPane::Composer;
    }
    reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    )
}

fn assert_both_buffers_pinned(state: &AppState, expected: bool) {
    assert_eq!(state.stream.buffer.posts[0].is_pinned, expected);
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.stream.buffer.posts[0].is_pinned),
        Some(expected)
    );
}

fn assert_banner(state: &AppState, kind: BannerKind, text: &str) {
    assert_eq!(
        state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
        Some((kind, text))
    );
}

#[test]
fn pin_post_keymap_is_bound_to_shift_p_in_all_presets() {
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        let km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.messages.primary_key(ChatMessagesAction::PinPost),
            Some("P".to_owned()),
            "expected PinPost bound to P in preset {preset:?}"
        );
    }
}

#[test]
fn pin_and_unpin_in_main_stream_updates_both_buffers_and_bumps_revisions() -> TestResult {
    let (mut state, _, me_id, ch_id) = seeded_state()?;
    let post_id = Uuid::from_u128(201);
    let post = make_post(post_id, ch_id, me_id, "release notes", false);
    state.stream.buffer.posts.push(post.clone());
    state.stream.selected_post_id = Some(post_id);
    open_thread_with_posts(&mut state, ch_id, &post, &[]);
    state.focus = FocusPane::Messages;

    let stream_rev = state.stream.posts_revision;
    let thread_rev = state
        .thread
        .as_deref()
        .map_or(0, |t| t.stream.posts_revision);

    let effects = press_shift_p(&mut state);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Post(PostEffect::SetPostPinned(p))]
            if p.post_id == post_id && p.pinned && p.generation == state.workspace_generation
    ));
    assert_both_buffers_pinned(&state, true);
    assert!(state.stream.posts_revision > stream_rev);
    assert!(
        state
            .thread
            .as_deref()
            .is_some_and(|t| t.stream.posts_revision > thread_rev)
    );
    assert_banner(&state, BannerKind::Info, &t!("messages.post_pinned"));

    let unpin_effects = press_shift_p(&mut state);
    assert!(matches!(
        unpin_effects.as_slice(),
        [Effect::Post(PostEffect::SetPostPinned(p))] if p.post_id == post_id && !p.pinned
    ));
    assert_both_buffers_pinned(&state, false);
    assert_banner(&state, BannerKind::Info, &t!("messages.post_unpinned"));
    Ok(())
}

#[test]
fn pin_and_unpin_in_thread_stream_updates_both_buffers() -> TestResult {
    let (mut state, _, me_id, ch_id) = seeded_state()?;
    let (root_id, reply_id) = (Uuid::from_u128(202), Uuid::from_u128(203));
    let root = make_post(root_id, ch_id, me_id, "root post", false);
    let mut reply = make_post(reply_id, ch_id, me_id, "thread reply", false);
    reply.root_id = Some(root_id);

    state.stream.buffer.posts.push(root.clone());
    open_thread_with_posts(&mut state, ch_id, &root, &[reply]);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = Some(reply_id);
    }
    state.focus = FocusPane::ThreadMessages;

    let effects = press_shift_p(&mut state);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Post(PostEffect::SetPostPinned(p))] if p.post_id == reply_id && p.pinned
    ));
    assert!(
        state
            .thread
            .as_deref()
            .and_then(|t| t.stream.buffer.posts.iter().find(|p| p.id == reply_id))
            .is_some_and(|p| p.is_pinned)
    );
    Ok(())
}

#[test]
fn slash_pin_toggles_selected_post_or_shows_no_selection_hint() -> TestResult {
    let (mut state, _, me_id, ch_id) = seeded_state()?;
    let post_id = Uuid::from_u128(204);
    state
        .stream
        .buffer
        .posts
        .push(make_post(post_id, ch_id, me_id, "announcement", false));

    state.stream.selected_post_id = None;
    let no_sel = submit_slash_pin(&mut state, false);
    assert!(!no_sel.iter().any(|e| matches!(e, Effect::Post(_))));
    assert_banner(
        &state,
        BannerKind::Info,
        &t!("messages.pin_no_selection", key = "P"),
    );

    state.stream.selected_post_id = Some(post_id);
    let main_pin = submit_slash_pin(&mut state, false);
    assert!(main_pin.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SetPostPinned(p)) if p.post_id == post_id && p.pinned
    )));
    assert!(state.stream.buffer.posts[0].is_pinned);

    let pinned_root = state.stream.buffer.posts[0].clone();
    open_thread_with_posts(&mut state, ch_id, &pinned_root, &[]);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = None;
    }
    let thread_no_sel = submit_slash_pin(&mut state, true);
    assert!(!thread_no_sel.iter().any(|e| matches!(e, Effect::Post(_))));
    assert_banner(
        &state,
        BannerKind::Info,
        &t!("messages.pin_no_selection", key = "P"),
    );

    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = Some(post_id);
    }
    let thread_unpin = submit_slash_pin(&mut state, true);
    assert!(thread_unpin.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SetPostPinned(p)) if p.post_id == post_id && !p.pinned
    )));
    assert_both_buffers_pinned(&state, false);
    Ok(())
}

#[test]
fn pin_guards_ephemeral_posts_in_messages_and_slash_command() -> TestResult {
    let (mut state, _, _, ch_id) = seeded_state()?;
    let eph_id = Uuid::from_u128(205);
    let eph: Post = serde_json::from_value(json!({
        "id": eph_id, "channel_id": ch_id, "user_id": Uuid::nil(),
        "message": "Only visible to you", "type": EPHEMERAL_POST_TYPE,
        "create_at": 1_700_000_000_000_u64,
    }))?;
    state.stream.buffer.posts.push(eph);
    state.stream.selected_post_id = Some(eph_id);
    state.focus = FocusPane::Messages;

    assert_eq!(press_shift_p(&mut state), []);
    assert!(!state.stream.buffer.posts[0].is_pinned);
    assert_banner(
        &state,
        BannerKind::Info,
        &state.ephemeral_action_unsupported_notice(),
    );

    state.banner = None;
    let cmd_fx = submit_slash_pin(&mut state, false);
    assert!(!cmd_fx.iter().any(|e| matches!(e, Effect::Post(_))));
    assert_banner(
        &state,
        BannerKind::Info,
        &state.ephemeral_action_unsupported_notice(),
    );
    Ok(())
}

#[test]
fn pin_failure_rolls_back_both_buffers_only_when_fence_matches() -> TestResult {
    let (mut state, _, me_id, ch_id) = seeded_state()?;
    let post_id = Uuid::from_u128(206);
    let post = make_post(post_id, ch_id, me_id, "pinned target", false);
    state.stream.buffer.posts.push(post.clone());
    state.stream.selected_post_id = Some(post_id);
    open_thread_with_posts(&mut state, ch_id, &post, &[]);
    state.focus = FocusPane::Messages;

    let fx = press_shift_p(&mut state);
    let [Effect::Post(PostEffect::SetPostPinned(params))] = fx.as_slice() else {
        return Err(format!("expected SetPostPinned, got {fx:?}").into());
    };
    let (generation, request_id) = (params.generation, params.request_id);

    for (gen_id, req_id, msg) in [
        (generation + 99, request_id, "wrong gen"),
        (generation, request_id + 1, "stale req"),
    ] {
        let _ = reduce(
            &mut state,
            Action::Post(PostAction::SetPinnedFailed(
                gen_id,
                req_id,
                post_id,
                msg.to_owned(),
            )),
        );
        assert_both_buffers_pinned(&state, true);
    }

    let _ = reduce(
        &mut state,
        Action::Post(PostAction::SetPinnedFailed(
            generation,
            request_id,
            post_id,
            "server error".to_owned(),
        )),
    );
    assert_both_buffers_pinned(&state, false);
    assert_banner(&state, BannerKind::Error, "server error");
    Ok(())
}

fn pin_toggle_req_id(state: &mut AppState) -> Result<u64, Box<dyn std::error::Error>> {
    let fx = press_shift_p(state);
    match fx.as_slice() {
        [Effect::Post(PostEffect::SetPostPinned(p))] => Ok(p.request_id),
        _ => Err(format!("expected SetPostPinned, got {fx:?}").into()),
    }
}

#[test]
fn pin_completion_updates_baseline_and_rapid_double_toggle_preserves_original_baseline()
-> TestResult {
    let (mut state, _, me_id, ch_id) = seeded_state()?;
    let post_id = Uuid::from_u128(208);
    let post = make_post(post_id, ch_id, me_id, "baseline pin", false);
    state.stream.buffer.posts.push(post.clone());
    state.stream.selected_post_id = Some(post_id);
    open_thread_with_posts(&mut state, ch_id, &post, &[]);
    state.focus = FocusPane::Messages;
    let generation = state.workspace_generation;

    // 1. Toggle 1 (false -> true) succeeds and clears its tracker entry.
    let req1 = pin_toggle_req_id(&mut state)?;
    assert_both_buffers_pinned(&state, true);
    let _ = reduce(
        &mut state,
        Action::Post(PostAction::SetPinnedSucceeded {
            generation,
            request_id: req1,
            post_id,
        }),
    );
    assert!(state.pin_requests.is_empty());

    // 2. Later toggle 2 (true -> false) fails -> must roll back to confirmed `true`, not `false`.
    let req2 = pin_toggle_req_id(&mut state)?;
    assert_both_buffers_pinned(&state, false);
    let _ = reduce(
        &mut state,
        Action::Post(PostAction::SetPinnedFailed(
            generation,
            req2,
            post_id,
            "unpin failed".to_owned(),
        )),
    );
    assert_both_buffers_pinned(&state, true);
    assert_banner(&state, BannerKind::Error, "unpin failed");

    // 3. Rapid double-toggle without completion (true -> false -> true): if the 2nd fails,
    //    it rolls back to the original confirmed baseline `true` (not intermediate `false`).
    let _ = pin_toggle_req_id(&mut state)?;
    let req4 = pin_toggle_req_id(&mut state)?;
    assert_both_buffers_pinned(&state, true);
    let _ = reduce(
        &mut state,
        Action::Post(PostAction::SetPinnedFailed(
            generation,
            req4,
            post_id,
            "repin failed".to_owned(),
        )),
    );
    assert_both_buffers_pinned(&state, true);
    assert!(state.pin_requests.is_empty());
    Ok(())
}

#[test]
fn realtime_post_edited_toggles_is_pinned_in_channel_and_thread() -> TestResult {
    let (mut state, _, me_id, ch_id) = seeded_state()?;
    let post_id = Uuid::from_u128(207);
    let post = make_post(post_id, ch_id, me_id, "important", false);
    state.stream.buffer.posts.push(post.clone());
    open_thread_with_posts(&mut state, ch_id, &post, &[]);

    for expected_pinned in [true, false] {
        let post_json = json!({
            "id": post_id, "channel_id": ch_id, "user_id": me_id,
            "message": "important", "create_at": post.create_at, "is_pinned": expected_pinned,
        });
        let generation = state.workspace_generation;
        let _ = reduce(
            &mut state,
            Action::Realtime {
                generation,
                event: RealtimeEvent::Domain {
                    scope: EventScope::Posts,
                    channel: Some(format!("private-channel.{ch_id}")),
                    event_name: "post_edited".to_owned(),
                    data: Some(json!({ "post": post_json.to_string() })),
                },
            },
        );
        assert_both_buffers_pinned(&state, expected_pinned);
    }
    Ok(())
}
