//! Reducer and interaction tests for `Overlay::ForwardPost` (`F` / `Shift+F`).

use kerm_chat_api::models::{
    channel::Channel,
    post::Post,
    server::Server,
    user::{CurrentUser, User},
};
use kerm_chat_core::{
    forward::ForwardPrivacy,
    loader::{ForwardPostDestination, ForwardedPostOutcome},
};
use kerm_tui::{
    ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::layout::Rect;
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, PostAction, PostEffect, QueryEffect, params::ForwardPostParams, reduce,
};
use crate::{
    i18n::TestLocaleGuard,
    state::{AppState, BannerKind, FocusPane, ForwardModalFocus, LoadStatus, Overlay},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

fn shift_f() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('F'), Modifiers::SHIFT)
}

fn make_channel(
    id: u128,
    kind: &str,
    name: &str,
    delete_at: u64,
) -> Result<Channel, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "team_id": Uuid::from_u128(1),
        "type": kind,
        "display_name": name,
        "name": name.to_ascii_lowercase(),
        "delete_at": delete_at
    }))
}

fn make_post(id: u128, ch_id: Uuid, user_id: Uuid, msg: &str) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": ch_id,
        "user_id": user_id,
        "message": msg,
        "create_at": 1_700_000_000_000_u64
    }))
}

fn seeded_state() -> Result<(AppState, Uuid, Uuid, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let me_id = Uuid::from_u128(100);
    let peer_id = Uuid::from_u128(101);
    let pub_ch = make_channel(10, "O", "general", 0)?;
    let target_ch = make_channel(11, "O", "engineering", 0)?;
    let priv_ch = make_channel(12, "P", "secret-ops", 0)?;

    let server: Server = serde_json::from_value(json!({
        "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme", "team_id": Uuid::from_u128(1)
    }))?;
    let me: CurrentUser = serde_json::from_value(json!({
        "id": me_id, "user_id": 1, "username": "me", "first_name": "Me", "last_name": "User"
    }))?;
    let peer: User = serde_json::from_value(json!({
        "id": peer_id, "user_id": 2, "username": "bob", "first_name": "Bob", "last_name": "Builder"
    }))?;

    state.servers = vec![server];
    state.active_server_idx = 0;
    state.me = Some(me);
    state.users.insert(peer_id, peer);
    state.channels = vec![pub_ch.clone(), target_ch.clone(), priv_ch.clone()];
    state.active_channel_id = Some(pub_ch.id);
    state.load_status = LoadStatus::Ready;
    state.focus = FocusPane::Messages;
    state.rebuild_sidebar();

    let post = make_post(30, pub_ch.id, peer_id, "Release v0.3 is ready")?;
    state.stream.selected_post_id = Some(post.id);
    state.stream.buffer.posts = vec![post];
    Ok((state, pub_ch.id, target_ch.id, priv_ch.id, peer_id))
}

fn assert_forward_blocked(
    state: &mut AppState,
    raw_post: &serde_json::Value,
    expected_substr: &str,
) -> TestResult {
    let post: Post = serde_json::from_value(raw_post.clone())?;
    state.active_channel_id = Some(post.channel_id);
    state.stream.selected_post_id = Some(post.id);
    state.stream.buffer.posts = vec![post];
    state.clear_banner();

    reduce(state, Action::Key(shift_f()));
    assert_eq!(state.overlay, Overlay::None);
    let banner = state.banner.as_ref().ok_or("expected info banner")?;
    assert_eq!(banner.kind, BannerKind::Info);
    assert!(
        banner.text.contains(expected_substr),
        "expected `{expected_substr}` in `{}`",
        banner.text
    );
    Ok(())
}

#[test]
fn blocked_posts_and_channels_show_localized_info_notices() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, pub_id, _, _, peer_id) = seeded_state()?;
    state.channels.push(make_channel(50, "D", "dm-bob", 0)?);
    state.channels.push(make_channel(51, "G", "gm-team", 0)?);
    state
        .channels
        .push(make_channel(52, "P", "old-secret", 1_700_000_000_000)?);

    let cases = [
        (
            json!({"id": Uuid::from_u128(40), "channel_id": pub_id, "user_id": peer_id, "message": "x", "create_at": 1_700_000_000_000_u64, "type": "system_ephemeral"}),
            "ephemeral messages",
        ),
        (
            json!({"id": Uuid::from_u128(41), "channel_id": pub_id, "user_id": peer_id, "message": "x", "create_at": 1_700_000_000_000_u64, "type": "system_join_channel"}),
            "System messages cannot be forwarded",
        ),
        (
            json!({"id": Uuid::from_u128(42), "channel_id": pub_id, "user_id": peer_id, "message": "x", "create_at": 1_700_000_000_000_u64, "delete_at": 1_700_000_010_000_u64}),
            "Deleted messages cannot be forwarded",
        ),
        (
            json!({"id": Uuid::from_u128(43), "channel_id": Uuid::from_u128(50), "user_id": peer_id, "message": "x", "create_at": 1_700_000_000_000_u64}),
            "Direct and group messages cannot be forwarded",
        ),
        (
            json!({"id": Uuid::from_u128(44), "channel_id": Uuid::from_u128(51), "user_id": peer_id, "message": "x", "create_at": 1_700_000_000_000_u64}),
            "Direct and group messages cannot be forwarded",
        ),
        (
            json!({"id": Uuid::from_u128(45), "channel_id": Uuid::from_u128(52), "user_id": peer_id, "message": "x", "create_at": 1_700_000_000_000_u64}),
            "archived private channels cannot be forwarded",
        ),
    ];
    for (raw, expected) in &cases {
        assert_forward_blocked(&mut state, raw, expected)?;
    }
    Ok(())
}

fn apply_forwarded(
    state: &mut AppState,
    request_id: u64,
    target_label: &str,
    created_dm: Option<Channel>,
    post: Post,
) -> Vec<Effect> {
    let generation = state.workspace_generation;
    let outcome = Box::new(ForwardedPostOutcome {
        channel_id: post.channel_id,
        created_dm,
        post,
    });
    reduce(
        state,
        Action::Post(PostAction::Forwarded {
            generation,
            request_id,
            target_label: target_label.to_owned(),
            outcome,
        }),
    )
}

fn expect_forward_effect(
    effects: &[Effect],
) -> Result<&ForwardPostParams, Box<dyn std::error::Error>> {
    match effects.first() {
        Some(Effect::Post(PostEffect::ForwardPost(params))) => Ok(params),
        other => Err(format!("expected ForwardPost effect, got {other:?}").into()),
    }
}

#[test]
fn public_channel_open_filter_comment_and_forward_stays_on_source_channel() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, pub_id, target_id, _, _) = seeded_state()?;

    reduce(&mut state, Action::Key(shift_f()));
    let Overlay::ForwardPost(m) = &state.overlay else {
        return Err("expected ForwardPost overlay".into());
    };
    assert_eq!(m.focus, ForwardModalFocus::Target);
    let req_id = m.request_id;

    reduce(&mut state, Action::Paste("eng".to_owned()));
    reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    reduce(&mut state, Action::Paste("FYI".to_owned()));

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let params = expect_forward_effect(&effects)?;
    assert_eq!(
        params.destination,
        ForwardPostDestination::Channel(target_id)
    );
    assert_eq!(params.target_label, "#engineering");
    assert!(
        params
            .message
            .starts_with("FYI\n\nhttps://acme.kchat.infomaniak.com/acme/pl/")
    );

    let post = make_post(99, target_id, Uuid::from_u128(100), &params.message)?;
    let follow_up = apply_forwarded(&mut state, req_id, "#engineering", None, post);
    assert_eq!(follow_up, Vec::new());
    assert_eq!(
        (&state.overlay, state.active_channel_id),
        (&Overlay::None, Some(pub_id))
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text.contains("#engineering"))
    );
    Ok(())
}

#[test]
fn private_channel_locks_target_starts_on_comment_and_upserts_post_in_place() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, _, priv_id, peer_id) = seeded_state()?;
    state.active_channel_id = Some(priv_id);
    let post = make_post(31, priv_id, peer_id, "Confidential update")?;
    state.stream.selected_post_id = Some(post.id);
    state.stream.buffer.posts = vec![post];

    reduce(&mut state, Action::Key(shift_f()));
    let Overlay::ForwardPost(m) = &state.overlay else {
        return Err("expected ForwardPost overlay".into());
    };
    assert_eq!(m.focus, ForwardModalFocus::Comment);
    assert!(matches!(
        m.privacy,
        ForwardPrivacy::PrivateChannel { channel_id, .. } if channel_id == priv_id
    ));
    let req_id = m.request_id;

    reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    assert!(matches!(
        &state.overlay,
        Overlay::ForwardPost(m) if m.focus == ForwardModalFocus::Comment
    ));

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let params = expect_forward_effect(&effects)?;
    assert_eq!(params.destination, ForwardPostDestination::Channel(priv_id));

    let forwarded = make_post(105, priv_id, Uuid::from_u128(100), &params.message)?;
    apply_forwarded(
        &mut state,
        req_id,
        &params.target_label,
        None,
        forwarded.clone(),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(
        state
            .stream
            .buffer
            .posts
            .iter()
            .any(|p| p.id == forwarded.id)
    );
    Ok(())
}

#[test]
fn forward_to_new_dm_emits_new_dm_destination_and_refreshes_channels() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, _, _, peer_id) = seeded_state()?;

    reduce(&mut state, Action::Key(shift_f()));
    for ch in "bob".chars() {
        reduce(&mut state, Action::Key(key(KeyCode::Char(ch))));
    }
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let Effect::Post(PostEffect::ForwardPost(params)) = &effects[0] else {
        return Err("expected ForwardPost effect".into());
    };
    assert_eq!(
        params.destination,
        ForwardPostDestination::NewDm {
            me_id: Uuid::from_u128(100),
            peer_id,
        }
    );
    assert_eq!(params.target_label, "@bob");

    let dm = make_channel(88, "D", "dm-me-bob", 0)?;
    let forwarded = make_post(106, dm.id, Uuid::from_u128(100), &params.message)?;
    let generation = state.workspace_generation;
    let follow_up = reduce(
        &mut state,
        Action::Post(PostAction::Forwarded {
            generation,
            request_id: params.request_id,
            target_label: "@bob".to_owned(),
            outcome: Box::new(ForwardedPostOutcome {
                channel_id: dm.id,
                created_dm: Some(dm.clone()),
                post: forwarded,
            }),
        }),
    );
    assert!(state.has_channel_entry(dm.id));
    assert!(
        follow_up
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
    Ok(())
}

#[test]
fn max_post_size_and_server_error_preserve_comment_and_selection() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, _, _, _) = seeded_state()?;
    state.max_post_size = 80;

    reduce(&mut state, Action::Key(shift_f()));
    reduce(&mut state, Action::Key(key(KeyCode::Down)));
    reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    reduce(&mut state, Action::Paste("x".repeat(60)));

    let blocked = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(blocked, Vec::new());
    assert!(matches!(
        &state.overlay,
        Overlay::ForwardPost(m) if !m.submitting && m.error.is_some() && m.selected == 1
    ));

    state.max_post_size = 4_000;
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let Effect::Post(PostEffect::ForwardPost(params)) = &effects[0] else {
        return Err("expected ForwardPost effect".into());
    };
    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::Post(PostAction::ForwardFailed {
            generation,
            request_id: params.request_id,
            message: "Permission denied".to_owned(),
        }),
    );
    match &state.overlay {
        Overlay::ForwardPost(m) => {
            assert!(!m.submitting);
            assert_eq!(m.error.as_deref(), Some("Permission denied"));
            assert_eq!(m.selected, 1);
            assert_eq!(m.comment_text(), "x".repeat(60));
        }
        other => return Err(format!("expected ForwardPost modal kept open, got {other:?}").into()),
    }
    Ok(())
}

fn click(state: &mut AppState, col: u16, row: u16) {
    let mouse = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: col,
        row,
        modifiers: Modifiers::NONE,
    };
    let _ = reduce(state, Action::Mouse(mouse));
}

#[test]
fn preview_mode_allows_forward_and_mouse_selects_and_dismisses() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, _, _, peer_id) = seeded_state()?;

    let preview_ch = make_channel(77, "O", "announcements", 0)?;
    let preview_post = make_post(78, preview_ch.id, peer_id, "Public preview post")?;
    state.preview_channel = Some(preview_ch.clone());
    state.active_channel_id = Some(preview_ch.id);
    state.stream.buffer.posts = vec![preview_post.clone()];
    state.stream.selected_post_id = Some(preview_post.id);

    reduce(&mut state, Action::Key(shift_f()));
    assert!(matches!(
        &state.overlay,
        Overlay::ForwardPost(m) if m.post_id == preview_post.id && m.source_channel_label == "#announcements"
    ));

    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(5, 2, 70, 20);
    regions.overlay_list = Rect::new(7, 5, 66, 5);
    regions.overlay_list_offset = 0;
    state.layout.set(regions);

    click(&mut state, 10, 6);
    assert!(matches!(&state.overlay, Overlay::ForwardPost(m) if m.selected == 1));

    click(&mut state, 0, 0);
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn thread_stream_shift_f_opens_forward_modal() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, pub_id, _, _, peer_id) = seeded_state()?;
    let root = make_post(80, pub_id, peer_id, "Thread root")?;
    state.open_thread(pub_id, root.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = Some(root.id);
    }
    state.focus = FocusPane::ThreadMessages;

    reduce(&mut state, Action::Key(shift_f()));
    assert!(matches!(&state.overlay, Overlay::ForwardPost(m) if m.post_id == root.id));
    Ok(())
}

#[test]
fn target_focus_supports_filterable_picker_editing_and_custom_nav_keymap() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, _, _, _) = seeded_state()?;
    state.keymap = crate::keymap::ChatKeymap::load(
        kerm_tui::KeymapPreset::Default,
        &kerm_tui::KeymapFile::parse_toml(
            "[common.nav]\nmove_down = [\"Alt+j\"]\n\
             [common.composer]\nclear_input = [\"Ctrl+X\"]\n",
        ),
    );

    reduce(&mut state, Action::Key(shift_f()));
    // Custom CommonNavAction::MoveDown advances target selection.
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('j'), Modifiers::ALT)),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::ForwardPost(m) if m.selected == 1
    ));
    // Typing updates query and resets selection to 0.
    reduce(&mut state, Action::Paste("eng".to_owned()));
    assert!(matches!(
        &state.overlay,
        Overlay::ForwardPost(m) if m.query == "eng" && m.selected == 0
    ));
    // Custom CommonComposerAction::ClearInput clears query via handle_filterable_picker_key.
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('x'), Modifiers::CONTROL)),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::ForwardPost(m) if m.query.is_empty() && m.selected == 0
    ));
    Ok(())
}

#[test]
fn shrinking_target_list_clamps_selection_to_last_entry_on_submit() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, pub_id, target_id, _, _) = seeded_state()?;

    reduce(&mut state, Action::Key(shift_f()));
    // Move to the last target (index 3), then shrink to 2 alphabetically sorted entries:
    // index 0 = #engineering (target_id), index 1 = #general (pub_id).
    if let Overlay::ForwardPost(modal) = &mut state.overlay {
        modal.selected = 3;
    }
    state.users.clear();
    state
        .channel_entries
        .retain(|e| e.channel.id != Uuid::from_u128(12));
    assert_eq!(state.channel_entries.len(), 2);
    assert_eq!(state.channel_entries[0].channel.id, target_id);
    assert_eq!(state.channel_entries[1].channel.id, pub_id);

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let params = expect_forward_effect(&effects)?;
    assert_eq!(params.destination, ForwardPostDestination::Channel(pub_id));
    assert_eq!(params.target_label, "#general");
    Ok(())
}
