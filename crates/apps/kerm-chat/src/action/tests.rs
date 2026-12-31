//! Unit tests for the TEA reducer (`action`).

use kerm_chat_api::models::{channel::Channel, server::Server, user::User};
use kerm_tui::{
    ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers},
};
use uuid::Uuid;

use super::{
    Action, ClipboardTarget, DraftClearPolicy, Effect, MediaAction, MediaEffect, PostAction,
    PostEffect, QueryEffect, ReplyOrigin, SentPost, SessionEffect, StatusEffect, ThreadAction,
    WorkspaceAction, reduce,
};
use crate::state::{
    AppState, BannerKind, FocusPane, Overlay, PaginationState, RealtimeSyncState, Screen,
};

fn type_and_enter(state: &mut AppState, text: &str) -> Vec<Effect> {
    state.composer.insert_str(text);
    reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    )
}

fn post_sent(state: &mut AppState, post: kerm_chat_api::models::post::Post) -> Vec<Effect> {
    let generation = state.workspace_generation;
    let draft_policy = DraftClearPolicy::IfUnchanged(
        state
            .draft_message(post.channel_id, None)
            .map(str::to_owned),
    );
    reduce(
        state,
        Action::Post(PostAction::Sent {
            generation,
            sent: Box::new(SentPost { post, draft_policy }),
        }),
    )
}

fn active_reply_origin(state: &AppState) -> ReplyOrigin {
    ReplyOrigin {
        generation: state.workspace_generation,
        subdomain: state.active_server().map_or_else(
            || kerm_chat_api::Subdomain::parse("acme").unwrap_or_else(|_| unreachable!()),
            |s| s.name.clone(),
        ),
        sender_user_id: state.me.as_ref().map_or(Uuid::nil(), |m| m.id),
    }
}

fn reply_sent(state: &mut AppState, post: kerm_chat_api::models::post::Post) -> Vec<Effect> {
    let origin = active_reply_origin(state);
    let draft_policy = DraftClearPolicy::IfUnchanged(
        state
            .draft_message(post.channel_id, post.root_id)
            .map(str::to_owned),
    );
    reduce(
        state,
        Action::Thread(ThreadAction::ReplySent {
            origin,
            sent: Box::new(SentPost { post, draft_policy }),
        }),
    )
}

fn thread_composer_text(state: &AppState) -> Option<String> {
    state
        .thread
        .as_deref()
        .map(|t| t.composer.lines().join("\n"))
}

pub(super) fn seeded_chat_state() -> Result<(AppState, Uuid, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let srv_a: Server = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440000","name":"acme","display_name":"Acme Corp","team_id":"550e8400-e29b-41d4-a716-446655440000"}"#,
    )?;
    let srv_b: Server = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440099","name":"beta","display_name":"Beta Labs","team_id":"550e8400-e29b-41d4-a716-446655440099"}"#,
    )?;
    let me: kerm_chat_api::models::user::CurrentUser = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440010","user_id":10,"username":"me"}"#,
    )?;
    let alice: User = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440020","username":"alice","nickname":"Ali"}"#,
    )?;
    let ch_gen: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let ch_dev: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440002","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"Dev Ops","name":"devops"}"#,
    )?;
    let ch_dm: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440003","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"D","display_name":"","name":"550e8400-e29b-41d4-a716-446655440010__550e8400-e29b-41d4-a716-446655440020"}"#,
    )?;
    let gen_id = ch_gen.id;
    let dev_id = ch_dev.id;
    let dm_id = ch_dm.id;

    state.servers = vec![srv_a, srv_b];
    state.active_server_idx = 0;
    state.me = Some(me);
    state.users.insert(alice.id, alice);
    state.channels = vec![ch_gen, ch_dev, ch_dm];
    state.active_channel_id = Some(gen_id);
    state.rebuild_sidebar();
    Ok((state, gen_id, dev_id, dm_id))
}

#[test]
fn ctrl_c_requests_clean_quit() {
    let mut state = AppState::new(ThemePreset::Kerm);
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('c'), Modifiers::CONTROL)),
    );
    assert!(state.should_quit);
    assert_eq!(effects, []);
}

#[test]
fn tab_cycles_focus_across_composer_sidebar_and_messages() {
    let mut state = AppState::new(ThemePreset::Kerm);
    assert_eq!(state.focus, FocusPane::Composer);
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, Modifiers::NONE)),
    );
    assert_eq!(state.focus, FocusPane::Sidebar);
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, Modifiers::NONE)),
    );
    assert_eq!(state.focus, FocusPane::Messages);
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, Modifiers::NONE)),
    );
    assert_eq!(state.focus, FocusPane::Composer);
}

#[test]
fn onboarding_paste_and_enter_emits_connect_effect() -> Result<(), kerm_chat_api::ApiError> {
    let mut state = AppState::onboarding(ThemePreset::Kerm, "/tmp/kerm-chat/.env".to_owned(), None);
    reduce(
        &mut state,
        Action::Paste("  ik_test_token_123 \n".to_owned()),
    );
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    let expected_token = kerm_chat_api::BearerToken::parse("ik_test_token_123")?;
    assert_eq!(
        effects,
        vec![Effect::Session(SessionEffect::ConnectWithToken {
            token: expected_token,
            save_backend: Some(kerm_core::AuthBackend::Auto),
            generation: state.workspace_generation,
        })]
    );
    assert!(matches!(state.screen, Screen::Onboarding(ref s) if s.is_verifying()));
    Ok(())
}

#[test]
fn backtab_cycles_focus_in_reverse_and_esc_clears_composer() {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.composer.insert_str("draft text");
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &[""]);

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::BackTab, Modifiers::SHIFT)),
    );
    assert_eq!(state.focus, FocusPane::Messages);
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::BackTab, Modifiers::SHIFT)),
    );
    assert_eq!(state.focus, FocusPane::Sidebar);
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::BackTab, Modifiers::SHIFT)),
    );
    assert_eq!(state.focus, FocusPane::Composer);
}

#[test]
fn onboarding_and_connect_effect_redact_debug_tokens() -> Result<(), kerm_chat_api::ApiError> {
    let mut onboarding = crate::state::OnboardingState::new("/tmp/.env".to_owned(), None);
    onboarding.token_input = "super_secret_ik_token".to_owned();
    let onboarding_dbg = format!("{onboarding:?}");
    assert!(!onboarding_dbg.contains("super_secret_ik_token"));
    assert!(onboarding_dbg.contains("REDACTED"));

    let effect = Effect::Session(SessionEffect::ConnectWithToken {
        token: kerm_chat_api::BearerToken::parse("super_secret_ik_token")?,
        save_backend: Some(kerm_core::AuthBackend::Auto),
        generation: 1,
    });
    let effect_dbg = format!("{effect:?}");
    assert!(!effect_dbg.contains("super_secret_ik_token"));
    assert!(effect_dbg.contains("REDACTED"));
    Ok(())
}

#[test]
fn onboarding_tab_switches_focus_and_arrows_cycle_storage_preserving_strict_keyring()
-> Result<(), kerm_chat_api::ApiError> {
    use kerm_core::AuthBackend;

    use crate::state::{OnboardingFocus as Focus, OnboardingSaveMode as Mode, OnboardingState};

    let mut state = AppState::onboarding(ThemePreset::Kerm, "/tmp/.env".to_owned(), None);
    state.screen = Screen::Onboarding(Box::new(OnboardingState::with_backend(
        "/tmp/.env".to_owned(),
        AuthBackend::Keyring,
        None,
    )));
    let snap = |s: &AppState| match &s.screen {
        Screen::Onboarding(o) => Some((o.focus, o.storage.mode, o.target_backend())),
        Screen::Chat => None,
    };
    let send =
        |s: &mut AppState, code| reduce(s, Action::Key(KeyEvent::new(code, Modifiers::NONE)));

    assert_eq!(
        snap(&state),
        Some((Focus::TokenInput, Mode::Keyring, Some(AuthBackend::Keyring)))
    );
    let _ = reduce(&mut state, Action::Paste("ik_session_token".to_owned()));
    let _ = send(&mut state, KeyCode::Tab);
    let _ = send(&mut state, KeyCode::Char('x'));
    assert!(matches!(&state.screen, Screen::Onboarding(o) if o.token_input == "ik_session_token"));

    for (code, mode, backend) in [
        (KeyCode::Down, Mode::EnvFile, Some(AuthBackend::Env)),
        (KeyCode::Up, Mode::Keyring, Some(AuthBackend::Keyring)),
        (KeyCode::Char(' '), Mode::EnvFile, Some(AuthBackend::Env)),
        (KeyCode::Down, Mode::SessionOnly, None),
    ] {
        let _ = send(&mut state, code);
        assert_eq!(snap(&state), Some((Focus::StorageMode, mode, backend)));
    }
    let _ = send(&mut state, KeyCode::Tab);
    assert_eq!(
        snap(&state),
        Some((Focus::TokenInput, Mode::SessionOnly, None))
    );
    let _ = send(&mut state, KeyCode::Tab);
    assert_eq!(
        send(&mut state, KeyCode::Enter),
        vec![Effect::Session(SessionEffect::ConnectWithToken {
            token: kerm_chat_api::BearerToken::parse("ik_session_token")?,
            save_backend: None,
            generation: state.workspace_generation,
        })]
    );
    Ok(())
}

#[test]
fn stale_post_list_and_stale_channel_error_are_ignored() {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch_a = Uuid::from_u128(1);
    let ch_b = Uuid::from_u128(2);
    state.active_channel_id = Some(ch_b);
    state.load_status = crate::state::LoadStatus::LoadingMessages;
    let current_req = state.next_posts_request_id();

    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ApiError {
            generation,
            channel_id: Some(ch_a),
            request_id: Some(current_req),
            message: "stale error".to_owned(),
        }),
    );
    assert_eq!(state.load_status, crate::state::LoadStatus::LoadingMessages);
    assert!(state.banner.is_none());

    let stale_list = kerm_chat_api::models::post::PostList {
        order: vec![Uuid::from_u128(99)],
        posts: std::collections::BTreeMap::new(),
        next_post_id: None,
        prev_post_id: None,
        has_next: false,
        has_limitation: false,
    };
    reduce(
        &mut state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id: ch_b,
            request_id: current_req.wrapping_sub(1),
            posts: stale_list,
            users: Vec::new(),
            reset_scroll: true,
            is_around: false,
        }),
    );
    assert_eq!(state.load_status, crate::state::LoadStatus::LoadingMessages);
}

#[test]
fn sidebar_selection_survives_dm_reordering_on_channels_refreshed()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch1: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"D","display_name":"Alice","name":"dm1","last_post_at":100}"#,
    )?;
    let ch2: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440002","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"D","display_name":"Bob","name":"dm2","last_post_at":200}"#,
    )?;
    let ch1_id = ch1.id;
    state.channels = vec![ch1.clone(), ch2.clone()];
    state.rebuild_sidebar();
    state.move_sidebar(1);
    assert_eq!(state.selected_channel_id(), Some(ch1_id));

    let mut ch1_bumped = ch1;
    ch1_bumped.last_post_at = 500;
    let gen_id = state.workspace_generation;
    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ChannelsRefreshed {
            generation: gen_id,
            snapshot: Box::new(kerm_chat_core::loader::ChannelsRefreshSnapshot {
                channels: vec![ch1_bumped, ch2],
                members: Vec::new(),
                categories: Vec::new(),
                category_order: Vec::new(),
                users: Vec::new(),
                statuses: std::collections::HashMap::new(),
                unread_threads_totals: kerm_chat_core::loader::UnreadThreadsTotals::default(),
            }),
        }),
    );
    assert_eq!(state.selected_channel_id(), Some(ch1_id));
    Ok(())
}

#[test]
fn auth_failed_from_chat_emits_stop_realtime_and_rollback_clears_receipt() {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch = Uuid::from_u128(10);
    let post_id = Uuid::from_u128(20);
    state.last_viewed_post.insert(ch, post_id);

    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::MarkViewedFailed {
            channel_id: ch,
            post_id,
        }),
    );
    assert!(!state.last_viewed_post.contains_key(&ch));

    let generation = state.workspace_generation;
    let effects = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::AuthFailed {
            generation,
            reason: "expired".to_owned(),
            env_path_display: "/tmp/.env".to_owned(),
        }),
    );
    assert_eq!(effects, vec![Effect::Session(SessionEffect::StopRealtime)]);
    assert!(matches!(state.screen, Screen::Onboarding(_)));
}

#[test]
fn slash_commands_join_msg_me_theme_ws_clear_help_quit_and_escape()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _gen_id, dev_id, dm_id) = seeded_chat_state()?;

    let effects = type_and_enter(&mut state, "/join #dev");
    assert_eq!(state.active_channel_id, Some(dev_id));
    let loaded = |e: &Effect| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == dev_id);
    assert!(effects.iter().any(loaded));

    let effects = type_and_enter(&mut state, "/msg @alice hello there");
    assert_eq!(state.active_channel_id, Some(dm_id));
    assert!(effects.iter().any(|e| matches!(e, Effect::Post(PostEffect::SendMessage { channel_id, message, .. }) if *channel_id == dm_id && message == "hello there")));

    let effects = type_and_enter(&mut state, "/me waves");
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::SendMessage { message, .. }) if message == "_waves_"))
    );

    let effects = type_and_enter(&mut state, "//notacommand");
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::SendMessage { message, .. }) if message == "/notacommand"))
    );

    let effects = type_and_enter(&mut state, "/unknowncmd");
    assert!(matches!(
        effects.as_slice(),
        [Effect::Post(PostEffect::ExecuteCommand(p))] if p.command == "/unknowncmd"
    ));

    let effects = type_and_enter(&mut state, "/theme tokyo-night");
    assert_eq!(state.theme_name, "tokyo-night");
    assert!(effects.contains(&Effect::Session(SessionEffect::SaveTheme {
        name: "tokyo-night".to_owned(),
        auto: true,
    })));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::SaveCommandHistory(_))))
    );

    let effects = type_and_enter(&mut state, "/ws beta");
    assert!(effects.iter().any(
        |e| matches!(e, Effect::Session(SessionEffect::SwitchWorkspace { subdomain, .. }) if subdomain.as_str() == "beta")
    ));

    type_and_enter(&mut state, "/help");
    assert_eq!(state.overlay, Overlay::Help);
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);

    type_and_enter(&mut state, "/q");
    assert!(state.should_quit);
    Ok(())
}

#[test]
fn quick_switcher_filters_and_jumps_to_channel() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    state.focus = FocusPane::Messages;

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('k'), Modifiers::CONTROL)),
    );
    assert!(matches!(state.overlay, Overlay::QuickSwitcher(_)));

    for ch in "dev".chars() {
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), Modifiers::NONE)),
        );
    }
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.focus, FocusPane::Composer);
    assert_eq!(state.active_channel_id, Some(dev_id));
    assert!(effects.iter().any(
        |e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == dev_id)
    ));
    Ok(())
}

#[test]
fn composer_up_down_recalls_command_history_and_restores_draft()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _gen_id, _dev_id, _dm_id) = seeded_chat_state()?;

    type_and_enter(&mut state, "/theme tokyo");
    type_and_enter(&mut state, "/clear");
    state.composer.insert_str("/");

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &["/clear"]);

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &["/theme tokyo"]);

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &["/clear"]);

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &["/"]);
    Ok(())
}

#[test]
fn tab_autocompletes_slash_commands_and_cycles_arguments() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, _gen_id, _dev_id, _dm_id) = seeded_chat_state()?;

    state.composer.insert_str("/th");
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &["/theme "]);
    assert_eq!(state.focus, FocusPane::Composer);

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &["/theme kerm"]);

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &["/theme kerm-light"]);

    state.clear_composer();
    state.composer.insert_str("/join d");
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &["/join devops"]);
    Ok(())
}

fn make_post_list(
    channel_id: Uuid,
    ids_and_times: &[(u128, u64)],
    next_post_id: Option<Uuid>,
    has_limitation: bool,
) -> Result<kerm_chat_api::models::post::PostList, serde_json::Error> {
    let mut order = Vec::new();
    let mut posts = std::collections::BTreeMap::new();
    for &(id_num, ts) in ids_and_times {
        let id = Uuid::from_u128(id_num);
        order.push(id);
        let post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
            "id": id,
            "channel_id": channel_id,
            "user_id": Uuid::from_u128(99),
            "message": format!("msg-{id_num}"),
            "create_at": ts,
        }))?;
        posts.insert(id, post);
    }
    Ok(kerm_chat_api::models::post::PostList {
        order,
        posts,
        next_post_id,
        prev_post_id: None,
        has_next: false,
        has_limitation,
    })
}

#[test]
fn upward_scroll_prefetches_older_posts_preserves_scroll_and_handles_end()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
    let req_id = state.next_posts_request_id();
    let initial = make_post_list(
        gen_id,
        &[(200, 2000), (199, 1900)],
        Some(Uuid::from_u128(198)),
        false,
    )?;
    reduce(
        &mut state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id: gen_id,
            request_id: req_id,
            posts: initial,
            users: Vec::new(),
            reset_scroll: true,
            is_around: false,
        }),
    );
    assert_eq!(state.pagination, PaginationState::HasMore);

    state.focus = FocusPane::Messages;
    state.stream.last_max_scroll.set(20);
    state.stream.scroll_from_bottom.set(10);

    let page_up = KeyEvent::new(KeyCode::PageUp, Modifiers::NONE);
    let effects = reduce(&mut state, Action::Key(page_up));
    let older_req = state.older_posts_request_id;
    assert_eq!(state.pagination, PaginationState::Loading);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Query(QueryEffect::LoadOlderPosts(p))]
            if p.channel_id == gen_id && p.before == Uuid::from_u128(199) && p.request_id == older_req
    ));
    assert_eq!(reduce(&mut state, Action::Key(page_up)), []);

    let older_page = make_post_list(gen_id, &[(198, 1800), (197, 1700)], None, true)?;
    reduce(
        &mut state,
        Action::Post(PostAction::OlderLoaded {
            channel_id: gen_id,
            request_id: older_req,
            posts: older_page,
            users: Vec::new(),
        }),
    );
    assert_eq!(state.pagination, PaginationState::Exhausted);
    assert!(state.has_limitation);
    assert_eq!(state.stream.scroll_from_bottom.get(), 20);
    assert_eq!(state.stream.buffer.posts.len(), 4);
    assert_eq!(state.stream.buffer.posts[0].id, Uuid::from_u128(197));
    Ok(())
}

fn conn_action(generation: u64, conn: kerm_chat_rt::ConnectionState) -> Action {
    Action::Realtime {
        generation,
        event: kerm_chat_rt::RealtimeEvent::Connection(conn),
    }
}

#[test]
fn reconnect_to_connected_triggers_resync_without_initial_connect_churn()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_rt::ConnectionState;

    let (mut state, gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
    let peer_id = Uuid::from_u128(20);
    state
        .statuses
        .insert(peer_id, kerm_chat_api::models::user::PresenceState::Online);
    let ws_gen = state.workspace_generation;

    assert_eq!(
        reduce(&mut state, conn_action(ws_gen, ConnectionState::Connected)),
        []
    );

    state.record_typing(gen_id, None, peer_id);
    reduce(
        &mut state,
        conn_action(
            ws_gen,
            ConnectionState::Reconnecting {
                attempt: 1,
                delay_secs: 2,
            },
        ),
    );
    assert!(state.realtime_sync.is_pending_reconnect_resync());
    assert!(state.typing.is_empty());

    let effects = reduce(&mut state, conn_action(ws_gen, ConnectionState::Connected));
    assert!(state.realtime_sync.is_synced());
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshStatuses { .. })))
    );
    assert!(effects.iter().any(
        |e| matches!(e, Effect::Session(SessionEffect::WatchChannel { channel_id, .. }) if *channel_id == gen_id)
    ));
    assert!(effects.iter().any(
        |e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == gen_id && !p.reset_scroll)
    ));
    Ok(())
}

fn subscribed_action(generation: u64, channel: &str) -> Action {
    Action::Realtime {
        generation,
        event: kerm_chat_rt::RealtimeEvent::Subscribed {
            channel: channel.to_owned(),
        },
    }
}

#[test]
fn first_workspace_subscription_catches_up_once_and_skips_presence_and_subsequent_channels()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
    state.load_status = crate::state::LoadStatus::Ready;
    state.realtime_sync = RealtimeSyncState::pending_initial_catchup(10_000);
    let ws_gen = state.workspace_generation;

    // Presence channel confirmation must not consume the initial workspace catch-up.
    let presence = reduce(
        &mut state,
        subscribed_action(ws_gen, &format!("presence-channel.{gen_id}")),
    );
    assert_eq!(presence, []);
    assert!(state.realtime_sync.is_pending_initial_catchup());

    // First workspace subscription triggers only the active channel post refresh (no unrelated traffic).
    let first = reduce(&mut state, subscribed_action(ws_gen, "private-team.1"));
    assert!(state.realtime_sync.is_synced());
    assert!(matches!(
        first.as_slice(),
        [Effect::Query(QueryEffect::LoadChannelPosts(p))]
            if p.channel_id == gen_id && !p.reset_scroll
    ));

    // Subsequent workspace channel subscriptions must not trigger duplicate catch-up requests.
    assert_eq!(
        reduce(&mut state, subscribed_action(ws_gen, "presence-teamUser.1")),
        []
    );
    assert_eq!(
        reduce(&mut state, subscribed_action(ws_gen, "presence-user.10")),
        []
    );
    Ok(())
}

#[test]
fn first_workspace_subscription_catches_up_while_loading_and_skips_when_detached_or_jumping()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
    let ws_gen = state.workspace_generation;

    // Even if initial history is still in flight, first subscription must catch up and bump request_id
    // to fence any pre-subscription snapshot that missed posts created before subscription succeeded.
    state.load_status = crate::state::LoadStatus::LoadingMessages;
    let prev_req = state.next_posts_request_id();
    state.realtime_sync = RealtimeSyncState::pending_initial_catchup(10_000);
    let loading_effects = reduce(&mut state, subscribed_action(ws_gen, "private-team.1"));
    assert!(state.realtime_sync.is_synced());
    assert_eq!(state.posts_request_id, prev_req + 1);
    assert!(matches!(
        loading_effects.as_slice(),
        [Effect::Query(QueryEffect::LoadChannelPosts(p))]
            if p.channel_id == gen_id && !p.reset_scroll && p.request_id == prev_req + 1
    ));

    // When detached from live tail (viewing historical around window), must not hijack scroll with Latest.
    state.load_status = crate::state::LoadStatus::Ready;
    state.newer_pagination = PaginationState::HasMore;
    state.realtime_sync = RealtimeSyncState::pending_initial_catchup(10_000);
    assert_eq!(
        reduce(&mut state, subscribed_action(ws_gen, "private-team.1")),
        []
    );
    assert!(state.realtime_sync.is_synced());

    // When a jump-to-post request is pending, must not overwrite it with Latest.
    state.newer_pagination = PaginationState::Exhausted;
    state.pending_jump_post_id = Some(Uuid::from_u128(500));
    state.realtime_sync = RealtimeSyncState::pending_initial_catchup(10_000);
    assert_eq!(
        reduce(&mut state, subscribed_action(ws_gen, "private-team.1")),
        []
    );
    assert!(state.realtime_sync.is_synced());
    Ok(())
}

fn beta_workspace_snapshot(
    beta_team: Uuid,
    beta_ch: Uuid,
) -> Result<super::WorkspaceSnapshot, serde_json::Error> {
    let server: Server = serde_json::from_value(serde_json::json!({
        "id": beta_team,
        "name": "beta",
        "display_name": "Beta",
        "team_id": beta_team
    }))?;
    let me: kerm_chat_api::models::user::CurrentUser = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(992),
        "user_id": 99_u64,
        "username": "me"
    }))?;
    let channel: Channel = serde_json::from_value(serde_json::json!({
        "id": beta_ch,
        "team_id": beta_team,
        "type": "O",
        "display_name": "Beta General",
        "name": "general"
    }))?;
    Ok(super::WorkspaceSnapshot {
        servers: vec![server],
        active_server_idx: 0,
        me,
        channels: vec![channel],
        members: Vec::new(),
        categories: Vec::new(),
        category_order: Vec::new(),
        unread_threads_totals: kerm_chat_core::loader::UnreadThreadsTotals::default(),
        drafts: Vec::new(),
        scheduled_posts: Vec::new(),
        flagged_post_ids: std::collections::HashSet::new(),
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
        users: Vec::new(),
        statuses: std::collections::HashMap::new(),
    })
}

#[test]
fn workspace_switch_rearms_initial_post_catchup_for_new_generation()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
    let old_gen = state.workspace_generation;
    state.load_status = crate::state::LoadStatus::Ready;
    state.realtime_sync = RealtimeSyncState::synced();

    let (beta_team, beta_ch) = (Uuid::from_u128(990), Uuid::from_u128(991));
    let switch_req = state.workspace_switch_request_id.wrapping_add(1);
    state.workspace_switch_request_id = switch_req;
    let _switch_effects = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::SwitchCompleted(
            super::WorkspaceSwitchOutcome {
                request_id: switch_req,
                result: Ok(Box::new(beta_workspace_snapshot(beta_team, beta_ch)?)),
                env_path_display: "/tmp/.env".to_owned(),
            },
        )),
    );
    let new_gen = state.workspace_generation;
    assert_ne!(new_gen, old_gen);
    assert!(state.realtime_sync.is_pending_initial_catchup());

    state.active_channel_id = Some(beta_ch);
    state.load_status = crate::state::LoadStatus::Ready;
    assert_eq!(
        reduce(&mut state, subscribed_action(old_gen, "private-team.old")),
        []
    );
    assert!(state.realtime_sync.is_pending_initial_catchup());

    let effects = reduce(
        &mut state,
        subscribed_action(new_gen, &format!("private-team.{beta_team}")),
    );
    assert!(state.realtime_sync.is_synced());
    assert!(matches!(
        effects.as_slice(),
        [Effect::Query(QueryEffect::LoadChannelPosts(p))]
            if p.channel_id == beta_ch && !p.reset_scroll
    ));
    Ok(())
}

fn deleted_post_refresh_channels(effects: &[Effect]) -> Vec<Uuid> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Query(QueryEffect::RefreshDeletedPosts { channel_id, .. }) => Some(*channel_id),
            _ => None,
        })
        .collect()
}

#[test]
fn reconnect_and_lagged_emit_refresh_deleted_posts_when_detached_and_for_cross_channel_thread()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_rt::{ConnectionState, RealtimeEvent};

    let (mut state, gen_id, dev_id, _) = seeded_chat_state()?;
    let ws_gen = state.workspace_generation;
    state.active_channel_id = Some(gen_id);
    state.newer_pagination = PaginationState::HasMore;
    state.realtime_sync.record_synced(100_000);

    // Same-channel open thread must NOT emit a duplicate RefreshDeletedPosts.
    let gen_root = make_thread_post(1100, gen_id, None, "gen root", 1_000)?;
    let _ = state.open_thread(gen_id, gen_root);

    let reconnecting = ConnectionState::Reconnecting {
        attempt: 1,
        delay_secs: 1,
    };
    reduce(&mut state, conn_action(ws_gen, reconnecting));
    let reconnect_fx = reduce(&mut state, conn_action(ws_gen, ConnectionState::Connected));
    assert_eq!(deleted_post_refresh_channels(&reconnect_fx), vec![gen_id]);
    assert!(
        !reconnect_fx
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(_)))),
        "detached channel must not emit LoadChannelPosts(Latest)"
    );

    // Cross-channel open thread must emit RefreshDeletedPosts for both active and thread channels.
    let dev_root = make_thread_post(1101, dev_id, None, "dev root", 1_100)?;
    let _ = state.open_thread(dev_id, dev_root);
    let lagged_fx = reduce(
        &mut state,
        Action::Realtime {
            generation: ws_gen,
            event: RealtimeEvent::Lagged { dropped: 4 },
        },
    );
    assert_eq!(
        deleted_post_refresh_channels(&lagged_fx),
        vec![gen_id, dev_id]
    );
    Ok(())
}

#[test]
fn deleted_posts_refreshed_prunes_detached_channel_and_ignores_stale_generation()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, _, _) = seeded_chat_state()?;
    let ws_gen = state.workspace_generation;
    let p1 = make_thread_post(1201, gen_id, None, "keep me", 1_000)?;
    let p2 = make_thread_post(1202, gen_id, None, "delete me", 1_100)?;
    state.active_channel_id = Some(gen_id);
    state.newer_pagination = PaginationState::HasMore;
    state.stream.buffer.posts = vec![p1.clone(), p2.clone()];
    state.oldest_post_id = Some(p1.id);
    state.newest_post_id = Some(p2.id);
    state.editing_post = Some(crate::state::EditingPost {
        post_id: p2.id,
        channel_id: gen_id,
        in_thread: false,
    });

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::DeletedPostsRefreshed {
            generation: ws_gen.wrapping_add(1),
            channel_id: gen_id,
            post_ids: vec![p2.id],
        }),
    );
    assert_eq!(state.stream.buffer.posts.len(), 2);
    assert!(state.editing_post.is_some());

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::DeletedPostsRefreshed {
            generation: ws_gen,
            channel_id: gen_id,
            post_ids: vec![p2.id],
        }),
    );
    assert_eq!(state.stream.buffer.posts.len(), 1);
    assert_eq!(state.stream.buffer.posts[0].id, p1.id);
    assert_eq!(state.newest_post_id, Some(p1.id));
    assert!(state.editing_post.is_none());
    Ok(())
}

#[test]
fn deleted_posts_refreshed_prunes_and_closes_cross_channel_open_thread()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _) = seeded_chat_state()?;
    let ws_gen = state.workspace_generation;
    let keep = make_thread_post(1205, gen_id, None, "active channel post", 1_000)?;
    let root = make_thread_post(1203, dev_id, None, "dev root", 1_200)?;
    let reply = make_thread_post(1204, dev_id, Some(root.id), "dev reply", 1_300)?;
    state.active_channel_id = Some(gen_id);
    state.stream.buffer.posts = vec![keep];
    let _ = state.open_thread(dev_id, root.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts = vec![root.clone(), reply.clone()];
    }
    state.editing_post = Some(crate::state::EditingPost {
        post_id: reply.id,
        channel_id: dev_id,
        in_thread: true,
    });

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::DeletedPostsRefreshed {
            generation: ws_gen,
            channel_id: dev_id,
            post_ids: vec![reply.id],
        }),
    );
    assert!(state.editing_post.is_none());
    let thread = state.thread.as_deref().ok_or("thread should remain open")?;
    assert_eq!(thread.stream.buffer.posts.len(), 1);
    assert_eq!(thread.stream.buffer.posts[0].id, root.id);

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::DeletedPostsRefreshed {
            generation: ws_gen,
            channel_id: dev_id,
            post_ids: vec![root.id],
        }),
    );
    assert!(state.thread.is_none());
    assert_eq!(state.stream.buffer.posts.len(), 1);
    Ok(())
}

#[test]
fn mouse_click_focuses_panes_opens_sidebar_channel_and_dismisses_modal()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;

    let (mut state, _gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    state.layout.set(crate::state::LayoutRegions {
        sidebar: Rect::new(0, 0, 28, 20),
        sidebar_list: Rect::new(0, 2, 28, 18),
        sidebar_offset: 0,
        messages: Rect::new(29, 0, 50, 16),
        composer: Rect::new(29, 17, 50, 3),
        overlay_modal: Rect::new(10, 4, 60, 14),
        overlay_list: Rect::new(12, 7, 56, 8),
        overlay_list_offset: 0,
        ..crate::state::LayoutRegions::default()
    });

    let click = |col, row| {
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: col,
            row,
            modifiers: Modifiers::NONE,
        })
    };

    // Click in messages pane focuses Messages
    reduce(&mut state, click(35, 5));
    assert_eq!(state.focus, FocusPane::Messages);

    // Click in composer focuses Composer
    reduce(&mut state, click(35, 18));
    assert_eq!(state.focus, FocusPane::Composer);

    // Mouse wheel over messages scrolls without stealing Composer focus
    state.stream.last_max_scroll.set(20);
    reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 35,
            row: 5,
            modifiers: Modifiers::NONE,
        }),
    );
    assert_eq!(state.focus, FocusPane::Composer);
    assert_eq!(state.stream.scroll_from_bottom.get(), 3);

    // Click on Dev Ops row in sidebar opens it and focuses Composer
    // Row 0 = Threads, Row 1 = Drafts, Row 2 = Spacer, Row 3 = CHANNELS header, Row 4 = Dev Ops
    let effects = reduce(&mut state, click(5, 6));
    assert_eq!(state.active_channel_id, Some(dev_id));
    assert_eq!(state.focus, FocusPane::Composer);
    assert!(effects.iter().any(
        |e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == dev_id)
    ));

    // Click outside Help modal closes it
    state.overlay = Overlay::Help;
    reduce(&mut state, click(2, 1));
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn ctrl_j_inserts_newline_as_cross_platform_fallback() {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.composer.insert_str("line 1");
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('j'), Modifiers::CONTROL)),
    );
    assert_eq!(effects, []);
    state.composer.insert_str("line 2");
    assert_eq!(state.composer.lines(), &["line 1", "line 2"]);
}

#[test]
fn theme_picker_previews_live_reverts_on_cancel_and_persists_on_apply()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;

    let (mut state, _gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
    assert_eq!(state.theme_name, "kerm");

    // /theme without args opens modal (and saves command history)
    let effects = type_and_enter(&mut state, "/theme");
    assert!(
        effects
            .iter()
            .all(|e| matches!(e, Effect::Session(SessionEffect::SaveCommandHistory(_))))
    );
    assert!(matches!(state.overlay, Overlay::ThemePicker(_)));

    // Tab cycles to KermLight with immediate live preview
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, Modifiers::NONE)),
    );
    assert_eq!(state.theme_name, "kerm-light");

    // Esc reverts back to Kerm without emitting SaveTheme
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(effects, []);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_name, "kerm");

    // Reopen, click directly on Laurent (row index 2), applies & persists
    type_and_enter(&mut state, "/theme");
    state.layout.set(crate::state::LayoutRegions {
        overlay_modal: Rect::new(15, 6, 50, 10),
        overlay_list: Rect::new(18, 8, 44, 3),
        ..crate::state::LayoutRegions::default()
    });
    let effects = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 20,
            row: 10,
            modifiers: Modifiers::NONE,
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_name, "laurent");
    assert_eq!(
        effects,
        vec![Effect::Session(SessionEffect::SaveTheme {
            name: "laurent".to_owned(),
            auto: true,
        })]
    );
    Ok(())
}

#[test]
fn custom_theme_new_and_builtin_edit_validation_work() -> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _, _) = seeded_chat_state()?;

    assert_eq!(state.theme_name, "kerm");
    for cmd in [
        "/theme edit",
        "/theme edit kerm",
        "/theme new",
        "/theme new new",
    ] {
        let fx = type_and_enter(&mut state, cmd);
        assert!(
            !fx.iter().any(|e| matches!(
                e,
                Effect::Session(
                    SessionEffect::CreateTheme { .. } | SessionEffect::EditTheme { .. }
                )
            )),
            "expected no theme file effect for {cmd:?}"
        );
        assert_eq!(
            state.banner.as_ref().map(|b| b.kind),
            Some(BannerKind::Error)
        );
    }

    assert!(
        type_and_enter(&mut state, "/theme new gruvbox").contains(&Effect::Session(
            SessionEffect::CreateTheme {
                name: "gruvbox".to_owned(),
                source: kerm_tui::ThemePalette::from_preset(ThemePreset::Kerm),
            }
        ))
    );
    Ok(())
}

#[test]
fn custom_theme_commands_reload_and_edit_work() -> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    std::fs::write(dir.join("nord.toml"), "accent = \"#88c0d0\"\n")?;

    let (mut state, _, _, _) = seeded_chat_state()?;
    let reg = kerm_tui::ThemeRegistry::load_from_dir(dir);
    let reload_fx = type_and_enter(&mut state, "/theme reload");
    assert!(reload_fx.contains(&Effect::Session(SessionEffect::ReloadThemes)));
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ThemesReloaded(reg)),
    );
    assert_eq!(state.theme_registry.custom_count(), 1);

    let sw_fx = type_and_enter(&mut state, "/theme NORD");
    assert_eq!(state.theme_name, "nord");
    assert_eq!(
        state.theme.accent,
        ratatui::style::Color::Rgb(0x88, 0xc0, 0xd0)
    );
    assert!(sw_fx.contains(&Effect::Session(SessionEffect::SaveTheme {
        name: "nord".to_owned(),
        auto: true,
    })));

    let edit = |n: &str| Effect::Session(SessionEffect::EditTheme { name: n.to_owned() });
    assert!(type_and_enter(&mut state, "/theme edit").contains(&edit("nord")));
    assert!(type_and_enter(&mut state, "/theme edit gruvbox").contains(&edit("gruvbox")));

    for (outcome, expected) in [
        (
            kerm_tui::ThemeFileOutcome::AlreadyExists("nord".to_owned()),
            BannerKind::Error,
        ),
        (
            kerm_tui::ThemeFileOutcome::NotFound("ghost".to_owned()),
            BannerKind::Error,
        ),
    ] {
        let fx = reduce(
            &mut state,
            Action::Workspace(WorkspaceAction::ThemeFileResult(outcome)),
        );
        assert_eq!(fx, Vec::new());
        assert_eq!(state.banner.as_ref().map(|b| b.kind), Some(expected));
    }

    Ok(())
}

#[test]
fn theme_new_created_outcome_registers_activates_and_persists()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let (mut state, _, _, _) = seeded_chat_state()?;
    state.apply_theme_name("tokyo-night");

    let gruvbox_path = kerm_tui::create_theme_file(
        dir,
        "gruvbox",
        state
            .theme_registry
            .active_source_palette(&state.theme_name),
    )?;
    let reloaded = kerm_tui::PaletteRegistry::load_from_dir(dir);
    let fx = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ThemeFileResult(
            kerm_tui::ThemeFileOutcome::Created {
                name: "gruvbox".to_owned(),
                path: gruvbox_path,
                registry: reloaded,
            },
        )),
    );
    assert_eq!(state.theme_name, "gruvbox");
    assert!(state.theme_registry.find("gruvbox").is_some());
    assert_eq!(
        state.theme.accent,
        kerm_tui::Theme::from_preset(ThemePreset::TokyoNight).accent
    );
    assert_eq!(
        fx,
        vec![Effect::Session(SessionEffect::SaveTheme {
            name: "gruvbox".to_owned(),
            auto: true,
        })]
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );

    Ok(())
}

#[test]
fn custom_theme_scrolled_picker_click_applies_entry() -> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;

    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    std::fs::write(dir.join("nord.toml"), "accent = \"#88c0d0\"\n")?;
    std::fs::write(dir.join("solar.toml"), "accent = \"#b58900\"\n")?;

    let (mut state, _, _, _) = seeded_chat_state()?;
    state.reload_themes(kerm_tui::ThemeRegistry::load_from_dir(dir));
    type_and_enter(&mut state, "/theme");
    state.layout.set(crate::state::LayoutRegions {
        overlay_modal: Rect::new(10, 4, 56, 10),
        overlay_list: Rect::new(12, 6, 52, 4),
        overlay_list_offset: ThemePreset::ALL.len(),
        ..crate::state::LayoutRegions::default()
    });
    let effects = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 15,
            row: 7,
            modifiers: Modifiers::NONE,
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_name, "solar");
    assert_eq!(
        effects,
        vec![Effect::Session(SessionEffect::SaveTheme {
            name: "solar".to_owned(),
            auto: true,
        })]
    );

    Ok(())
}

#[test]
fn color_scheme_changed_live_switches_builtin_and_custom_pairs()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::ColorScheme;

    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    std::fs::write(
        dir.join("brand.toml"),
        "is_light = false\naccent = \"#112233\"\n",
    )?;
    std::fs::write(
        dir.join("brand-light.toml"),
        "is_light = true\naccent = \"#445566\"\n",
    )?;
    std::fs::write(
        dir.join("solo.toml"),
        "is_light = false\naccent = \"#778899\"\n",
    )?;

    let (mut state, _, _, _) = seeded_chat_state()?;
    state.reload_themes(kerm_tui::ThemeRegistry::load_from_dir(dir));

    // Fallback when no ColorSchemeChanged arrives: configured theme remains intact.
    assert_eq!(state.theme_name, "kerm");
    assert!(state.theme_auto);
    assert_eq!(state.detected_color_scheme, None);

    // Built-in kerm <-> kerm-light and tokyo-night <-> tokyo-day.
    assert_eq!(
        reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Light)),
        Vec::new()
    );
    assert_eq!(state.detected_color_scheme, Some(ColorScheme::Light));
    assert_eq!(state.theme_name, "kerm-light");

    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    assert_eq!(state.theme_name, "kerm");

    let _ = type_and_enter(&mut state, "/theme tokyo-night");
    assert_eq!(state.theme_name, "tokyo-night");
    assert!(state.theme_auto);
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Light));
    assert_eq!(state.theme_name, "tokyo-day");
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    assert_eq!(state.theme_name, "tokyo-night");

    // Custom paired theme switches symmetrically; unpaired custom stays untouched.
    let _ = type_and_enter(&mut state, "/theme brand");
    assert_eq!(state.theme_name, "brand");
    assert!(state.theme_auto);
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Light));
    assert_eq!(state.theme_name, "brand-light");
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    assert_eq!(state.theme_name, "brand");

    let _ = type_and_enter(&mut state, "/theme solo");
    assert_eq!(state.theme_name, "solo");
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Light));
    assert_eq!(state.theme_name, "solo");

    Ok(())
}

#[test]
fn explicit_opposite_polarity_selection_disables_auto_and_theme_auto_command_works()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::ColorScheme;

    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _, _) = seeded_chat_state()?;
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    assert_eq!(state.theme_name, "kerm");
    assert!(state.theme_auto);

    // Explicitly selecting light theme on dark terminal disables theme_auto.
    let fx = type_and_enter(&mut state, "/theme kerm-light");
    assert_eq!(state.theme_name, "kerm-light");
    assert!(!state.theme_auto);
    assert!(fx.contains(&Effect::Session(SessionEffect::SaveTheme {
        name: "kerm-light".to_owned(),
        auto: false,
    })));

    // Subsequent ColorSchemeChanged does not override while auto is off.
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    assert_eq!(state.theme_name, "kerm-light");

    // `/theme auto on` re-enables auto and resolves immediately to dark counterpart.
    let on_fx = type_and_enter(&mut state, "/theme auto on");
    assert!(state.theme_auto);
    assert_eq!(state.theme_name, "kerm");
    assert!(on_fx.contains(&Effect::Session(SessionEffect::SaveTheme {
        name: "kerm".to_owned(),
        auto: true,
    })));
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );

    // Bare `/theme auto` toggles off; `/theme auto off` stays off; invalid shows error.
    let toggle_fx = type_and_enter(&mut state, "/theme auto");
    assert!(!state.theme_auto);
    assert!(
        toggle_fx.contains(&Effect::Session(SessionEffect::SaveTheme {
            name: "kerm".to_owned(),
            auto: false,
        }))
    );

    let invalid_fx = type_and_enter(&mut state, "/theme auto bogus");
    assert!(!invalid_fx.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::SaveTheme { .. } | SessionEffect::SaveThemeAuto(_))
    )));
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );

    Ok(())
}

#[test]
fn theme_picker_guards_live_preview_toggles_auto_and_preserves_no_color()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::ColorScheme;

    let key = |code: KeyCode| KeyEvent::new(code, Modifiers::NONE);
    let (mut state, _, _, _) = seeded_chat_state()?;
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    assert_eq!(state.theme_name, "kerm");

    // Open picker and move to kerm-light: preview must NOT auto-flip back to kerm!
    type_and_enter(&mut state, "/theme");
    assert!(matches!(state.overlay, Overlay::ThemePicker(_)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    assert_eq!(state.theme_name, "kerm-light");

    // ColorSchemeChanged arriving while picker is open records scheme without clobbering preview.
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Light));
    assert_eq!(state.detected_color_scheme, Some(ColorScheme::Light));
    assert_eq!(state.theme_name, "kerm-light");

    // Pressing 'a' toggles theme_auto and persists only SaveThemeAuto without leaking preview name.
    let toggle_fx = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    assert!(!state.theme_auto);
    assert_eq!(
        toggle_fx,
        vec![Effect::Session(SessionEffect::SaveThemeAuto(false))]
    );
    let toggle_back = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    assert!(state.theme_auto);
    assert_eq!(
        toggle_back,
        vec![Effect::Session(SessionEffect::SaveThemeAuto(true))]
    );

    // Esc cancels picker and re-resolves picker.original ("kerm") against Light -> "kerm-light".
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_name, "kerm-light");

    // NO_COLOR (monochrome) is preserved across ColorSchemeChanged and `/theme auto`.
    state.theme.monochrome = true;
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    assert_eq!(state.theme_name, "kerm");
    assert!(state.theme.monochrome);
    let _ = type_and_enter(&mut state, "/theme auto off");
    assert!(state.theme.monochrome);

    Ok(())
}

#[test]
fn status_command_and_picker_emit_update_status_and_apply_response()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::models::user::{PresenceState, UserStatus};

    let (mut state, _gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
    let me_id = state.me.as_ref().map(|m| m.id).ok_or("missing me")?;

    // Direct /status dnd emits Effect::UpdateStatus
    let effects = type_and_enter(&mut state, "/status dnd");
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Status(StatusEffect::Update { user_id, status: PresenceState::Dnd, .. }) if *user_id == me_id
    )));

    // Action::StatusUpdated stores status and sets info banner
    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::StatusUpdated {
            generation,
            status: UserStatus {
                user_id: me_id,
                status: PresenceState::Dnd,
                manual: true,
                last_activity_at: None,
            },
        }),
    );
    assert_eq!(state.statuses.get(&me_id), Some(&PresenceState::Dnd));

    // /status without args opens modal, Tab moves to Offline, Enter emits UpdateStatus
    let open_effects = type_and_enter(&mut state, "/status");
    assert!(
        open_effects
            .iter()
            .all(|e| matches!(e, Effect::Session(SessionEffect::SaveCommandHistory(_))))
    );
    assert!(matches!(state.overlay, Overlay::StatusPicker(_)));
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, Modifiers::NONE)),
    );
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Status(StatusEffect::Update {
            status: PresenceState::Offline,
            ..
        })]
    ));
    Ok(())
}

#[test]
fn msg_command_post_sent_before_channel_load_does_not_stick_loading_messages()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let effects = type_and_enter(&mut state, "/msg @alice hello");
    let req_id = effects
        .iter()
        .find_map(|e| match e {
            Effect::Query(QueryEffect::LoadChannelPosts(p)) => Some(p.request_id),
            _ => None,
        })
        .ok_or("missing LoadChannelPosts")?;
    let dm_id = state.active_channel_id.ok_or("missing active channel")?;

    let sent_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(500), "channel_id": dm_id, "user_id": Uuid::from_u128(10),
        "message": "hello", "create_at": 2_000_u64,
    }))?;
    let history_post: kerm_chat_api::models::post::Post =
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(499), "channel_id": dm_id, "user_id": Uuid::from_u128(20),
            "message": "earlier", "create_at": 1_000_u64,
        }))?;
    post_sent(&mut state, sent_post.clone());
    let posts = kerm_chat_api::models::post::PostList {
        order: vec![history_post.id],
        posts: std::collections::BTreeMap::from([(history_post.id, history_post.clone())]),
        next_post_id: None,
        prev_post_id: None,
        has_next: false,
        has_limitation: false,
    };
    reduce(
        &mut state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id: dm_id,
            request_id: req_id,
            posts,
            users: Vec::new(),
            reset_scroll: true,
            is_around: false,
        }),
    );

    assert_eq!(state.load_status, crate::state::LoadStatus::Ready);
    assert_eq!(state.stream.buffer.posts.len(), 2);
    assert_eq!(state.stream.buffer.posts[0].id, history_post.id);
    assert_eq!(state.stream.buffer.posts[1].id, sent_post.id);
    Ok(())
}

#[test]
fn workspace_generation_fences_stale_refreshes_and_zero_channel_workspace_resets_state()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let old_gen = state.workspace_generation;
    let old_channel = state.active_channel_id.ok_or("active channel")?;
    state.connection_state = kerm_chat_rt::ConnectionState::Connected;
    state.record_typing(old_channel, None, Uuid::from_u128(777));

    let first = type_and_enter(&mut state, "/ws beta");
    let latest = type_and_enter(&mut state, "/ws beta");
    let first_request = workspace_switch_request(&first)?;
    let latest_request = workspace_switch_request(&latest)?;
    assert_ne!(first_request, latest_request);
    assert_eq!(state.workspace_generation, old_gen);
    assert_eq!(state.active_channel_id, Some(old_channel));

    assert_eq!(complete_workspace_switch(&mut state, first_request)?, []);
    assert_eq!(state.workspace_generation, old_gen);
    assert_eq!(state.active_channel_id, Some(old_channel));

    let effects = complete_workspace_switch(&mut state, latest_request)?;
    assert_ne!(state.workspace_generation, old_gen);
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::Session(SessionEffect::SaveWorkspacePreference(target)) if target.as_str() == "beta"
    )));
    assert_eq!(complete_workspace_switch(&mut state, latest_request)?, []);

    assert!(state.active_channel_id.is_none());
    assert!(state.stream.buffer.posts.is_empty());
    assert!(state.typing.is_empty());
    assert_eq!(
        state.connection_state,
        kerm_chat_rt::ConnectionState::Disconnected
    );

    let stale_ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440088","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"Stale","name":"stale"}"#,
    )?;
    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ChannelsRefreshed {
            generation: old_gen,
            snapshot: Box::new(kerm_chat_core::loader::ChannelsRefreshSnapshot {
                channels: vec![stale_ch],
                members: Vec::new(),
                categories: Vec::new(),
                category_order: Vec::new(),
                users: Vec::new(),
                statuses: std::collections::HashMap::new(),
                unread_threads_totals: kerm_chat_core::loader::UnreadThreadsTotals::default(),
            }),
        }),
    );
    assert_eq!(state.channels, []);
    Ok(())
}

fn workspace_switch_request(effects: &[Effect]) -> Result<u64, &'static str> {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Session(SessionEffect::SwitchWorkspace { request_id, .. }) => Some(*request_id),
            _ => None,
        })
        .ok_or("missing workspace switch request")
}

fn complete_workspace_switch(
    state: &mut AppState,
    request_id: u64,
) -> Result<Vec<Effect>, serde_json::Error> {
    let snapshot = empty_workspace_snapshot(state.servers.clone(), 1)?;
    Ok(reduce(
        state,
        Action::Workspace(WorkspaceAction::SwitchCompleted(
            super::WorkspaceSwitchOutcome {
                request_id,
                result: Ok(Box::new(snapshot)),
                env_path_display: String::new(),
            },
        )),
    ))
}

fn empty_workspace_snapshot(
    servers: Vec<Server>,
    active_server_idx: usize,
) -> Result<crate::action::WorkspaceSnapshot, serde_json::Error> {
    let me: kerm_chat_api::models::user::CurrentUser = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440099","user_id":42,"username":"me","email":"me@example.com"}"#,
    )?;
    Ok(crate::action::WorkspaceSnapshot {
        servers,
        active_server_idx,
        me,
        channels: Vec::new(),
        members: Vec::new(),
        categories: Vec::new(),
        category_order: Vec::new(),
        users: Vec::new(),
        statuses: std::collections::HashMap::new(),
        unread_threads_totals: kerm_chat_core::loader::UnreadThreadsTotals::default(),
        drafts: Vec::new(),
        scheduled_posts: Vec::new(),
        flagged_post_ids: std::collections::HashSet::new(),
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
fn realtime_refresh_removes_deleted_posts_while_preserving_older_history()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let ch_id = state.active_channel_id.ok_or("active channel")?;
    let p_old: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(1), "channel_id": ch_id, "user_id": Uuid::from_u128(10),
        "message": "older", "create_at": 100_u64,
    }))?;
    let p_keep: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(2), "channel_id": ch_id, "user_id": Uuid::from_u128(10),
        "message": "keep", "create_at": 200_u64,
    }))?;
    let p_del: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(3), "channel_id": ch_id, "user_id": Uuid::from_u128(10),
        "message": "deleted", "create_at": 300_u64,
    }))?;
    state.stream.buffer.posts = vec![p_old.clone(), p_keep.clone(), p_del];

    let req = state.next_posts_request_id();
    let mut posts_map = std::collections::BTreeMap::new();
    posts_map.insert(p_keep.id, p_keep.clone());
    // Full-window refresh (with next_post_id so older post p_old is outside the window)
    reduce(
        &mut state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id: ch_id,
            request_id: req,
            posts: kerm_chat_api::models::post::PostList {
                order: vec![p_keep.id],
                posts: posts_map,
                next_post_id: Some(p_old.id),
                prev_post_id: None,
                has_next: false,
                has_limitation: false,
            },
            users: Vec::new(),
            reset_scroll: false,
            is_around: false,
        }),
    );

    let ids: Vec<Uuid> = state.stream.buffer.posts.iter().map(|p| p.id).collect();
    assert_eq!(ids, vec![p_old.id, p_keep.id]);
    Ok(())
}

#[test]
fn multiline_history_recall_preserves_draft_and_clamped_scroll_moves_immediately() {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.input_history.push("first".to_owned());
    state.input_history.push("line1\nline2".to_owned());

    let up = KeyEvent::new(KeyCode::Up, Modifiers::NONE);
    let down = KeyEvent::new(KeyCode::Down, Modifiers::NONE);

    reduce(&mut state, Action::Key(up));
    assert_eq!(state.composer.lines(), &["line1", "line2"]);
    reduce(&mut state, Action::Key(up));
    assert_eq!(state.composer.lines(), &["first"]);
    reduce(&mut state, Action::Key(down));
    assert_eq!(state.composer.lines(), &["line1", "line2"]);
    reduce(&mut state, Action::Key(down));
    assert_eq!(state.composer.lines(), &[""]);

    // Clamped downward full-page scroll after terminal widening
    state.focus = FocusPane::Messages;
    state.stream.scroll_from_bottom.set(80);
    state.stream.last_max_scroll.set(30);
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::PageDown, Modifiers::NONE)),
    );
    assert_eq!(state.stream.scroll_from_bottom.get(), 20);

    // Pressing 'q' in Sidebar must NOT quit
    state.focus = FocusPane::Sidebar;
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('q'), Modifiers::NONE)),
    );
    assert!(!state.should_quit);
}

#[test]
fn realtime_channel_extraction_filters_double_encoded_posts()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let active_ch = state.active_channel_id.ok_or("active channel")?;
    let other_ch = Uuid::from_u128(0xDEAD);
    let ws_gen = state.workspace_generation;

    let domain_post = |ch: Uuid| Action::Realtime {
        generation: ws_gen,
        event: kerm_chat_rt::RealtimeEvent::Domain {
            scope: kerm_chat_rt::EventScope::Posts,
            event_name: "posted".to_owned(),
            channel: None,
            data: Some(serde_json::json!({ "post": format!(r#"{{"channel_id":"{ch}"}}"#) })),
        },
    };

    let other_effects = reduce(&mut state, domain_post(other_ch));
    assert!(
        !other_effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(_))))
    );

    let active_effects = reduce(&mut state, domain_post(active_ch));
    assert!(
        active_effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == active_ch))
    );
    Ok(())
}

#[test]
fn older_posts_failed_restores_has_more_and_ignores_stale_request_id()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let active_ch = state.active_channel_id.ok_or("active channel")?;
    state.pagination = PaginationState::Loading;
    let older_req = state.next_older_posts_request_id();

    reduce(
        &mut state,
        Action::Post(PostAction::OlderFailed {
            channel_id: active_ch,
            request_id: older_req.wrapping_sub(1),
            message: "stale".to_owned(),
        }),
    );
    assert_eq!(state.pagination, PaginationState::Loading);

    reduce(
        &mut state,
        Action::Post(PostAction::OlderFailed {
            channel_id: active_ch,
            request_id: older_req,
            message: "network error".to_owned(),
        }),
    );
    assert_eq!(state.pagination, PaginationState::HasMore);
    Ok(())
}

#[test]
fn typing_suppression_and_read_receipt_gating_work_as_expected()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let active_ch = state.active_channel_id.ok_or("active channel")?;
    state.focus = FocusPane::Composer;
    state.me = Some(serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440099","user_id":42,"username":"me","email":"me@example.com"}"#,
    )?);

    let key = |c| Action::Key(KeyEvent::new(KeyCode::Char(c), Modifiers::NONE));
    assert_eq!(reduce(&mut state, key('/')), Vec::new());
    state.clear_composer();
    assert!(
        reduce(&mut state, key('h'))
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::SendTyping { .. })))
    );
    assert_eq!(reduce(&mut state, key('i')), Vec::new());

    let post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(901), "channel_id": active_ch, "user_id": Uuid::from_u128(10),
        "message": "ping", "create_at": 500_u64,
    }))?;
    state.stream.scroll_from_bottom.set(5);
    assert_eq!(post_sent(&mut state, post.clone()), Vec::new());

    state.stream.scroll_from_bottom.set(0);
    let receipt = post_sent(&mut state, post.clone());
    assert!(
        receipt
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::MarkChannelViewed { post_id, .. }) if *post_id == post.id))
    );
    assert_eq!(post_sent(&mut state, post), Vec::new());
    Ok(())
}

#[test]
fn workspace_picker_and_ghost_completion_keys_work() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _gen_id, _dev_id, _dm_id) = seeded_chat_state()?;

    // Right arrow at end of single-line composer accepts inline ghost-text
    state.replace_composer_text("/th");
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Right, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &["/theme "]);

    // Esc dismisses completion strip without clearing composer text; second Esc clears it
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(
        state.completion_visibility,
        crate::state::CompletionVisibility::Dismissed
    );
    assert_eq!(state.composer.lines(), &["/theme "]);
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &[""]);

    // /ws without args opens workspace modal; Tab selects beta, Enter switches
    type_and_enter(&mut state, "/ws");
    assert!(matches!(state.overlay, Overlay::WorkspacePicker(_)));
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, Modifiers::NONE)),
    );
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(effects.iter().any(
        |e| matches!(e, Effect::Session(SessionEffect::SwitchWorkspace { subdomain, .. }) if subdomain.as_str() == "beta")
    ));
    Ok(())
}

#[test]
fn messages_pane_selects_posts_and_scrolls_full_page() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
    let p1 = Uuid::from_u128(301);
    let p2 = Uuid::from_u128(302);
    let page = make_post_list(gen_id, &[(302, 2000), (301, 1000)], None, false)?;
    let req = state.posts_request_id;
    reduce(
        &mut state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id: gen_id,
            request_id: req,
            posts: page,
            users: Vec::new(),
            reset_scroll: true,
            is_around: false,
        }),
    );

    state.focus = FocusPane::Messages;
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, Modifiers::NONE)),
    );
    assert_eq!(state.stream.selected_post_id, Some(p2));
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, Modifiers::NONE)),
    );
    assert_eq!(state.stream.selected_post_id, Some(p1));
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::NONE)),
    );
    assert_eq!(state.stream.selected_post_id, Some(p2));
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(state.stream.selected_post_id, None);

    // Full-page PageUp uses viewport height minus 2 lines of context overlap
    state.stream.last_max_scroll.set(40);
    state.layout.set(crate::state::LayoutRegions {
        messages_stream: ratatui::layout::Rect::new(29, 2, 51, 16),
        ..crate::state::LayoutRegions::default()
    });
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::PageUp, Modifiers::NONE)),
    );
    assert_eq!(state.stream.scroll_from_bottom.get(), 14);
    Ok(())
}

#[test]
fn edit_own_post_via_ctrl_e_and_guard_non_owners() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
    let me_id = state.me.as_ref().map(|m| m.id).ok_or("missing me")?;
    let own: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(701), "channel_id": gen_id, "user_id": me_id,
        "message": "original text", "create_at": 1_000_u64,
    }))?;
    let other: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(702), "channel_id": gen_id, "user_id": Uuid::from_u128(999),
        "message": "someone else", "create_at": 2_000_u64,
    }))?;
    state.stream.buffer.posts = vec![own.clone(), other.clone()];

    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(other.id);
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('e'), Modifiers::NONE)),
    );
    assert!(state.editing_post.is_none());
    assert!(matches!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    ));

    state.clear_banner();
    state.focus = FocusPane::Composer;
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('e'), Modifiers::CONTROL)),
    );
    assert_eq!(state.editing_post.map(|e| e.post_id), Some(own.id));
    state.replace_composer_text("revised text");
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(matches!(
        fx.as_slice(),
        [Effect::Post(PostEffect::EditPost { post_id, message, .. })] if *post_id == own.id && message == "revised text"
    ));
    Ok(())
}

#[test]
fn delete_own_post_opens_confirmation_modal_and_removes_post()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
    let me_id = state.me.as_ref().map(|m| m.id).ok_or("missing me")?;
    let own: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(701), "channel_id": gen_id, "user_id": me_id,
        "message": "bye", "create_at": 1_000_u64,
    }))?;
    state.stream.buffer.posts = vec![own.clone()];

    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(own.id);
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('d'), Modifiers::NONE)),
    );
    assert!(matches!(state.overlay, Overlay::DeleteConfirm(_)));
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(
        matches!(fx.as_slice(), [Effect::Post(PostEffect::DeletePost { post_id, .. })] if *post_id == own.id)
    );
    reduce(
        &mut state,
        Action::Post(PostAction::Deleted {
            channel_id: gen_id,
            post_id: own.id,
        }),
    );
    assert!(state.stream.buffer.posts.is_empty());
    Ok(())
}

fn open_and_submit_reaction(state: &mut AppState, query: &str) -> Vec<Effect> {
    reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Char('r'), Modifiers::NONE)),
    );
    for ch in query.chars() {
        reduce(
            state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), Modifiers::NONE)),
        );
    }
    reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    )
}

#[test]
fn reaction_picker_filters_toggles_add_and_remove_and_updates_post()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
    let me_id = state.me.as_ref().map(|m| m.id).ok_or("missing me")?;
    let post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(801), "channel_id": gen_id, "user_id": Uuid::from_u128(999),
        "message": "launch day", "create_at": 1_000_u64,
    }))?;
    state.stream.buffer.posts = vec![post.clone()];
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(post.id);

    let add_fx = open_and_submit_reaction(&mut state, "rocket");
    assert!(matches!(
        add_fx.as_slice(),
        [Effect::Post(PostEffect::AddReaction(p))] if p.post_id == post.id && p.emoji_name == "rocket"
    ));
    reduce(
        &mut state,
        Action::Post(PostAction::ReactionAdded(
            kerm_chat_api::models::post::Reaction {
                user_id: me_id,
                post_id: post.id,
                emoji_name: "rocket".to_owned(),
                create_at: Some(2_000),
            },
        )),
    );
    assert!(state.has_my_reaction(post.id, "rocket"));

    let rm_fx = open_and_submit_reaction(&mut state, "rocket");
    assert!(matches!(
        rm_fx.as_slice(),
        [Effect::Post(PostEffect::RemoveReaction(p))] if p.post_id == post.id && p.emoji_name == "rocket"
    ));
    reduce(
        &mut state,
        Action::Post(PostAction::ReactionRemoved {
            post_id: post.id,
            user_id: me_id,
            emoji_name: "rocket".to_owned(),
        }),
    );
    assert!(!state.has_my_reaction(post.id, "rocket"));
    Ok(())
}

fn make_thread_post(
    id: u128,
    channel_id: Uuid,
    root_id: Option<Uuid>,
    message: &str,
    create_at: u64,
) -> Result<kerm_chat_api::models::post::Post, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(999),
        "root_id": root_id,
        "message": message,
        "create_at": create_at,
    }))
}

#[test]
fn thread_open_and_load_marks_read_and_focuses_composer() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(901, gen_id, None, "root topic", 1_000)?;
    let reply1 = make_thread_post(902, gen_id, Some(root.id), "first reply", 2_000)?;
    state.stream.buffer.posts = vec![root.clone()];
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(root.id);

    let open_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(state.focus, FocusPane::ThreadComposer);
    let req_id = open_fx
        .iter()
        .find_map(|fx| match fx {
            Effect::Query(QueryEffect::LoadPostThread(p)) if p.root_post_id == root.id => {
                Some(p.request_id)
            }
            _ => None,
        })
        .ok_or("expected LoadPostThread")?;

    let map = std::collections::BTreeMap::from([(root.id, root.clone()), (reply1.id, reply1)]);
    let load_fx = reduce(
        &mut state,
        Action::Thread(ThreadAction::Loaded(Box::new(
            crate::state::LoadedThreadPage {
                channel_id: gen_id,
                root_post_id: root.id,
                request_id: req_id,
                is_older_page: false,
                posts: kerm_chat_api::models::post::PostList {
                    order: vec![Uuid::from_u128(902), root.id],
                    posts: map,
                    next_post_id: None,
                    prev_post_id: None,
                    has_next: false,
                    has_limitation: false,
                },
                users: Vec::new(),
            },
        ))),
    );
    assert!(matches!(
        load_fx.as_slice(),
        [Effect::Post(PostEffect::MarkThreadRead(p))] if p.thread_id == root.id && p.timestamp_ms == 2_000
    ));
    assert_eq!(state.stream.buffer.posts[0].reply_count, 1);
    Ok(())
}

#[test]
fn thread_reply_realtime_refresh_and_esc_close() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(901, gen_id, None, "root topic", 1_000)?;
    state.stream.buffer.posts = vec![root.clone()];
    state.open_thread(gen_id, root.clone());

    for ch in "hello thread".chars() {
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), Modifiers::NONE)),
        );
    }
    let send_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(matches!(
        send_fx.as_slice(),
        [Effect::Post(PostEffect::SendThreadReply(p))]
            if p.root_post_id == root.id && p.message == "hello thread"
    ));

    let reply = make_thread_post(902, gen_id, Some(root.id), "hello thread", 2_000)?;
    reply_sent(&mut state, reply);
    let generation = state.workspace_generation;
    let rt_fx = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: kerm_chat_rt::RealtimeEvent::Domain {
                scope: kerm_chat_rt::EventScope::Posts,
                event_name: "posted".to_owned(),
                channel: None,
                data: Some(serde_json::json!({ "channel_id": gen_id.to_string() })),
            },
        },
    );
    assert!(
        rt_fx
            .iter()
            .any(|fx| matches!(fx, Effect::Query(QueryEffect::LoadPostThread(p)) if p.root_post_id == root.id))
    );

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert!(state.thread.is_none());
    assert_eq!(state.focus, FocusPane::Messages);
    Ok(())
}

#[test]
fn thread_messages_support_edit_delete_react_and_unread_sidebar_open()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let me_id = state.me.as_ref().map(|m| m.id).ok_or("me")?;
    let root: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(950), "channel_id": gen_id, "user_id": me_id,
        "message": "my root", "create_at": 1_000_u64,
    }))?;
    state.threads_view.inbox.unread_threads_count = 1;
    state.rebuild_sidebar();
    assert!(matches!(
        state.sidebar_rows.first(),
        Some(crate::state::SidebarRow::ThreadsView)
    ));

    // Open thread and select own post in ThreadMessages -> edit (`e`) enters in-thread edit mode.
    state.open_thread(gen_id, root.clone());
    state.focus = FocusPane::ThreadMessages;
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, Modifiers::NONE)),
    );
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('e'), Modifiers::NONE)),
    );
    assert!(
        state
            .editing_post
            .is_some_and(|e| e.in_thread && e.post_id == root.id)
    );
    assert_eq!(state.focus, FocusPane::ThreadComposer);
    let edit_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(matches!(
        edit_fx.as_slice(),
        [Effect::Post(PostEffect::EditPost { post_id, .. })] if *post_id == root.id
    ));
    Ok(())
}

#[test]
fn sidebar_section_folding_hides_rows_persists_and_auto_expands_on_jump()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    state.categories = serde_json::from_value(serde_json::json!([
        {"id": "ch_cat_1", "type": "channels", "display_name": "Channels", "channel_ids": [gen_id, dev_id], "collapsed": false, "muted": false}
    ]))?;
    state.rebuild_sidebar();
    state.focus = FocusPane::Sidebar;
    assert!(state.select_channel_by_id(gen_id).selected);

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Left, Modifiers::NONE)),
    );
    assert_eq!(state.selected_section_id(), Some("channels"));

    let collapse_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(matches!(
        collapse_fx.as_slice(),
        [Effect::Post(PostEffect::UpdateCategory(p))]
            if p.category.id == "ch_cat_1"
                && p.category.collapsed
                && p.rollback_collapsed == Some(false)
                && p.origin == super::params::CategoryUpdateOrigin::Collapse
    ));
    assert!(state.active_channel().is_some());
    assert!(
        !state
            .sidebar_rows
            .iter()
            .any(|r| matches!(r, crate::state::SidebarRow::Channel(c) if c.channel.id == gen_id))
    );

    let selection = state.select_channel_by_id(gen_id);
    assert!(selection.selected);
    assert_eq!(
        selection.expanded_category,
        Some(crate::state::CategoryCollapseChange {
            category_id: "ch_cat_1".to_owned(),
            previous_collapsed: true,
        })
    );
    assert!(!state.is_section_collapsed("channels"));
    Ok(())
}

fn seed_channels_category(
    state: &mut AppState,
    id: &str,
    channel_ids: &[Uuid],
    collapsed: bool,
) -> Result<(), serde_json::Error> {
    state.categories = serde_json::from_value(serde_json::json!([
        {"id": id, "type": "channels", "display_name": "Channels", "channel_ids": channel_ids, "collapsed": collapsed, "muted": false}
    ]))?;
    state.rebuild_sidebar();
    Ok(())
}

#[test]
fn jump_into_collapsed_section_emits_update_category_effect()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    seed_channels_category(&mut state, "ch_cat_1", &[gen_id, dev_id], false)?;
    let assert_expanded = |state: &AppState, fx: &[Effect]| {
        assert!(!state.is_section_collapsed("channels"));
        assert_eq!(state.active_channel_id, Some(dev_id));
        assert!(fx.iter().any(|e| matches!(
            e,
            Effect::Post(PostEffect::UpdateCategory(p))
                if p.category.id == "ch_cat_1" && !p.category.collapsed && p.rollback_collapsed == Some(true)
        )));
        assert!(fx.iter().any(|e| matches!(
            e,
            Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == dev_id
        )));
    };

    assert!(
        state
            .set_sidebar_section_collapsed("channels", true)
            .is_some()
    );
    state.focus = FocusPane::Composer;
    let join_fx = type_and_enter(&mut state, "/join #dev");
    assert_expanded(&state, &join_fx);

    assert!(
        state
            .set_sidebar_section_collapsed("channels", true)
            .is_some()
    );
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('k'), Modifiers::CONTROL)),
    );
    for ch in "dev".chars() {
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), Modifiers::NONE)),
        );
    }
    let switcher_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_expanded(&state, &switcher_fx);
    Ok(())
}

#[test]
fn custom_status_commands_and_status_picker_clear_emit_expected_effects()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;

    let set_fx = type_and_enter(&mut state, "/status :rocket: Deep work");
    assert!(set_fx.iter().any(|fx| matches!(
        fx,
        Effect::Status(StatusEffect::SetCustom { status, .. })
            if status.emoji == "rocket" && status.text == "Deep work"
    )));

    let text_fx = type_and_enter(&mut state, "/status custom In a meeting");
    assert!(text_fx.iter().any(|fx| matches!(
        fx,
        Effect::Status(StatusEffect::SetCustom { status, .. })
            if status.emoji == "speech_balloon" && status.text == "In a meeting"
    )));

    let clear_fx = type_and_enter(&mut state, "/status clear");
    assert!(
        clear_fx
            .iter()
            .any(|fx| matches!(fx, Effect::Status(StatusEffect::ClearCustom { .. })))
    );

    // Apply custom status, open /status picker, press `x` -> emits ClearCustomStatus.
    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CustomStatusUpdated {
            generation,
            status: Some(kerm_chat_api::models::user::CustomStatus {
                emoji: "rocket".to_owned(),
                text: "Deep work".to_owned(),
            }),
        }),
    );
    assert!(state.my_custom_status.is_some());
    type_and_enter(&mut state, "/status");
    let modal_clear = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('x'), Modifiers::NONE)),
    );
    assert!(matches!(
        modal_clear.as_slice(),
        [Effect::Status(StatusEffect::ClearCustom { .. })]
    ));
    Ok(())
}

#[test]
fn status_unset_and_long_custom_status_delegate_to_core_parser()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;

    let unset_fx = type_and_enter(&mut state, "/status unset");
    assert!(
        unset_fx
            .iter()
            .any(|fx| matches!(fx, Effect::Status(StatusEffect::ClearCustom { .. })))
    );

    let long_cmd = format!(
        "/status :rocket: {}",
        "a".repeat(kerm_chat_core::lookup::CUSTOM_STATUS_MAX_CHARS + 20)
    );
    let clamped_fx = type_and_enter(&mut state, &long_cmd);
    assert!(clamped_fx.iter().any(|fx| matches!(
        fx,
        Effect::Status(StatusEffect::SetCustom { status, .. })
            if status.emoji == "rocket"
                && status.text.chars().count()
                    == kerm_chat_core::lookup::CUSTOM_STATUS_MAX_CHARS
    )));
    Ok(())
}

#[test]
fn drag_and_drop_and_empty_submit_emit_send_with_attachments()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let dir = tempfile::tempdir()?;
    let tmp = dir.path().join("attach-test.txt");
    std::fs::write(&tmp, b"hello attachment")?;

    let quoted = format!("\"{}\"", tmp.display());
    reduce(&mut state, Action::Paste(quoted));
    assert_eq!(state.pending_attachments.len(), 1);
    assert_eq!(state.composer.lines().join("\n"), "");

    let send_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(send_fx.iter().any(|fx| matches!(
        fx,
        Effect::Post(PostEffect::SendMessageWithAttachments(p))
            if p.message.is_empty() && p.attachments.len() == 1 && p.root_post_id.is_none()
    )));
    assert_eq!(state.pending_attachments.len(), 0);
    Ok(())
}

#[test]
fn attach_clipboard_and_ctrl_v_queue_and_clear_png() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let expected_target = ClipboardTarget {
        generation: state.workspace_generation,
        channel_id: gen_id,
        root_post_id: None,
    };

    let clip_fx = type_and_enter(&mut state, "/attach clipboard");
    assert!(
        clip_fx
            .iter()
            .any(|fx| matches!(fx, Effect::Media(MediaEffect::ReadClipboardImage(t)) if *t == expected_target))
    );
    let ctrl_v_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('v'), Modifiers::CONTROL)),
    );
    assert_eq!(
        ctrl_v_fx,
        vec![Effect::Media(MediaEffect::ReadClipboardImage(
            expected_target
        ))]
    );

    let png = kerm_chat_core::attachments::PendingAttachment::from_bytes(
        "clipboard-test.png".to_owned(),
        b"\x89PNG\r\n\x1a\n1234".to_vec(),
    );
    reduce(
        &mut state,
        Action::Media(MediaAction::ClipboardImageRead {
            target: expected_target,
            result: Ok(Some(png)),
        }),
    );
    assert_eq!(state.pending_attachments.len(), 1);
    state.clear_banner();
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(state.pending_attachments.len(), 0);
    Ok(())
}

#[test]
fn open_and_save_keys_on_selected_post_emit_download_and_open_url_effects()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let ch_id = state.active_channel_id.ok_or("active channel")?;
    let file_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(501), "channel_id": ch_id, "user_id": Uuid::from_u128(10),
        "message": "pic", "create_at": 100_u64,
        "metadata": { "files": [{ "id": "f-99", "name": "shot.png", "size": 2048, "mime_type": "image/png" }] }
    }))?;
    let link_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(502), "channel_id": ch_id, "user_id": Uuid::from_u128(10),
        "message": "https://github.com/ratatui/ratatui", "create_at": 200_u64,
        "metadata": { "embeds": [{ "type": "opengraph", "url": "https://github.com/ratatui/ratatui", "data": { "title": "Ratatui" } }] }
    }))?;
    state.stream.buffer.posts = vec![file_post.clone(), link_post.clone()];
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(file_post.id);

    let open_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('o'), Modifiers::NONE)),
    );
    assert!(matches!(
        open_fx.as_slice(),
        [Effect::Media(MediaEffect::DownloadAttachment(p))]
            if p.file_id == "f-99" && p.filename == "shot.png" && p.open_after
    ));

    let save_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('s'), Modifiers::NONE)),
    );
    assert!(matches!(
        save_fx.as_slice(),
        [Effect::Media(MediaEffect::DownloadAttachment(p))] if p.file_id == "f-99" && !p.open_after
    ));

    state.stream.selected_post_id = Some(link_post.id);
    let url_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('o'), Modifiers::NONE)),
    );
    assert_eq!(
        url_fx,
        vec![Effect::Media(MediaEffect::OpenUrl(
            "https://github.com/ratatui/ratatui".to_owned()
        ))]
    );
    Ok(())
}

fn sample_animated_preview_image() -> crate::state::MediaPreviewContent {
    let f1 = kerm_chat_core::attachments::DecodedImageFrame {
        frame: kerm_tui::RgbaFrame {
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        },
        delay: kerm_tui::UI_TICK_INTERVAL,
    };
    crate::state::MediaPreviewContent::Image {
        frames: vec![f1.clone(), f1],
        frame_idx: 0,
        width: 2,
        height: 2,
    }
}

#[test]
fn media_preview_key_loads_animates_gif_on_frame_advance_and_closes_on_esc()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let ch_id = state.active_channel_id.ok_or("active channel")?;
    let post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(701), "channel_id": ch_id, "user_id": Uuid::from_u128(10),
        "message": "anim", "create_at": 100_u64,
        "metadata": { "files": [{ "id": "f-gif", "name": "anim.gif", "size": 128, "mime_type": "image/gif" }] }
    }))?;
    state.load_status = crate::state::LoadStatus::Ready;
    state.stream.buffer.posts = vec![post.clone()];
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(post.id);

    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('v'), Modifiers::NONE)),
    );
    let req_id = state.preview_request_id;
    assert!(matches!(
        fx.as_slice(),
        [Effect::Media(MediaEffect::LoadPreview { request_id, .. })] if *request_id == req_id
    ));
    assert!(matches!(state.overlay, Overlay::MediaPreview(_)));

    reduce(
        &mut state,
        Action::Media(MediaAction::PreviewLoaded {
            request_id: req_id,
            content: sample_animated_preview_image(),
        }),
    );
    assert!(!state.needs_tick());
    assert_eq!(
        state.animated_preview_frame(),
        Some((req_id, 0, kerm_tui::UI_TICK_INTERVAL))
    );
    reduce(&mut state, Action::Tick);
    assert_eq!(
        state.animated_preview_frame(),
        Some((req_id, 0, kerm_tui::UI_TICK_INTERVAL))
    );
    reduce(&mut state, Action::Media(MediaAction::AdvancePreviewFrame));
    assert!(matches!(
        &state.overlay,
        Overlay::MediaPreview(p)
            if matches!(p.content, crate::state::MediaPreviewContent::Image { frame_idx: 1, .. })
    ));

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn embed_preview_uses_localized_fallback_title() -> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ..) = seeded_chat_state()?;
    let ch_id = state.active_channel_id.ok_or("active channel")?;
    let post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(702), "channel_id": ch_id, "user_id": Uuid::from_u128(10),
        "message": "https://example.com", "create_at": 100_u64,
        "metadata": {
            "embeds": [{
                "type": "opengraph",
                "url": "https://example.com",
                "data": { "images": [{ "url": "https://example.com/thumb.png" }] }
            }]
        }
    }))?;
    state.load_status = crate::state::LoadStatus::Ready;
    state.stream.buffer.posts = vec![post.clone()];
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(post.id);

    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('v'), Modifiers::NONE)),
    );
    assert!(matches!(
        fx.as_slice(),
        [Effect::Media(MediaEffect::LoadPreview {
            source: crate::state::PreviewSource::ExternalImage { url },
            ..
        })] if url == "https://example.com/thumb.png"
    ));
    assert!(matches!(
        &state.overlay,
        Overlay::MediaPreview(preview)
            if preview.title == "Preview" && preview.subtitle == "https://example.com"
    ));
    Ok(())
}

fn seed_gallery_preview_state() -> Result<AppState, Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let ch_id = state.active_channel_id.ok_or("active channel")?;
    let post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(703), "channel_id": ch_id, "user_id": Uuid::from_u128(10),
        "message": "mixed files", "create_at": 100_u64,
        "metadata": {
            "files": [
                { "id": "f-pdf", "name": "report.pdf", "size": 5000, "mime_type": "application/pdf" },
                { "id": "f-img", "name": "img1.png", "size": 2048, "mime_type": "image/png" },
                { "id": "f-md", "name": "notes.md", "size": 256, "mime_type": "text/markdown" }
            ]
        }
    }))?;
    state.load_status = crate::state::LoadStatus::Ready;
    state.stream.buffer.posts = vec![post.clone()];
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(post.id);
    Ok(state)
}

fn assert_load_attachment(fx: &[Effect], expected_req: u64, expected_file_id: &str, is_text: bool) {
    assert!(matches!(
        fx,
        [Effect::Media(MediaEffect::LoadPreview {
            request_id,
            source: crate::state::PreviewSource::Attachment { file_id, is_text: text, .. },
            ..
        })] if *request_id == expected_req && file_id == expected_file_id && *text == is_text
    ));
}

#[test]
fn media_preview_gallery_steps_wraps_and_fences_stale_loads()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = seed_gallery_preview_state()?;
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('v'), Modifiers::NONE)),
    );
    let first_req = state.preview_request_id;
    assert_load_attachment(&fx, first_req, "f-img", false);
    assert!(matches!(
        &state.overlay,
        Overlay::MediaPreview(p)
            if p.gallery.len() == 2 && p.gallery_index == 0 && p.title == "img1.png"
    ));

    let fx_next = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Right, Modifiers::NONE)),
    );
    let second_req = state.preview_request_id;
    assert_ne!(second_req, first_req);
    assert_load_attachment(&fx_next, second_req, "f-md", true);

    reduce(
        &mut state,
        Action::Media(MediaAction::PreviewLoaded {
            request_id: first_req,
            content: sample_animated_preview_image(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::MediaPreview(p) if matches!(p.content, crate::state::MediaPreviewContent::Loading)
    ));

    let fx_prev = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Left, Modifiers::NONE)),
    );
    assert_load_attachment(&fx_prev, state.preview_request_id, "f-img", false);
    assert!(matches!(
        &state.overlay,
        Overlay::MediaPreview(p) if p.gallery_index == 0 && p.title == "img1.png"
    ));

    // Explicit wrap-around from index 0 -> Left -> last index (1).
    let fx_wrap = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Left, Modifiers::NONE)),
    );
    assert_load_attachment(&fx_wrap, state.preview_request_id, "f-md", true);
    assert!(matches!(
        &state.overlay,
        Overlay::MediaPreview(p) if p.gallery_index == 1 && p.title == "notes.md"
    ));
    Ok(())
}

#[test]
fn media_preview_gallery_open_and_save_target_active_item() -> Result<(), Box<dyn std::error::Error>>
{
    let mut state = seed_gallery_preview_state()?;
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('v'), Modifiers::NONE)),
    );
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Right, Modifiers::NONE)),
    );
    let fx_open = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('o'), Modifiers::NONE)),
    );
    assert!(matches!(
        fx_open.as_slice(),
        [Effect::Media(MediaEffect::DownloadAttachment(params))]
            if params.file_id == "f-md" && params.filename == "notes.md" && params.open_after
    ));
    let fx_save = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('s'), Modifiers::NONE)),
    );
    assert!(matches!(
        fx_save.as_slice(),
        [Effect::Media(MediaEffect::DownloadAttachment(params))]
            if params.file_id == "f-md" && params.filename == "notes.md" && !params.open_after
    ));
    Ok(())
}

fn open_text_media_preview(
    state: &mut AppState,
    title: &str,
    raw: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::state::{MediaPreviewContent, MediaPreviewState};

    state.open_overlay(Overlay::MediaPreview(Box::new(MediaPreviewState {
        request_id: 1,
        subdomain: kerm_chat_api::Subdomain::parse("acme")?,
        gallery: Vec::new(),
        gallery_index: 0,
        title: title.to_owned(),
        subtitle: String::new(),
        content: MediaPreviewContent::Text {
            raw: raw.to_owned(),
            scroll: 0,
            scroll_x: 0,
            is_markdown: false,
            truncated: false,
        },
        open_file: Some(("f1".to_owned(), title.to_owned())),
        open_url: None,
        text_cache: crate::state::MediaPreviewTextCache::default(),
    })));
    Ok(())
}

#[test]
fn media_preview_copy_emits_clipboard_effect_and_handles_empty_text()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::BannerKind;

    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = seed_gallery_preview_state()?;
    open_text_media_preview(&mut state, "main.rs", "fn main() {}\n")?;

    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('y'), Modifiers::NONE)),
    );
    assert!(matches!(
        fx.as_slice(),
        [Effect::Media(MediaEffect::CopyToClipboard {
            text,
            kind: super::params::CopyKind::PreviewContent,
        })] if text == "fn main() {}\n"
    ));
    assert!(matches!(state.overlay, Overlay::MediaPreview(_)));

    // Empty text shows an info notice without emitting a clipboard effect.
    open_text_media_preview(&mut state, "empty.txt", "")?;
    let fx_empty = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('y'), Modifiers::NONE)),
    );
    assert_eq!(fx_empty, Vec::new());
    assert!(matches!(state.overlay, Overlay::MediaPreview(_)));
    let banner = state
        .banner
        .as_ref()
        .ok_or("expected empty-copy info banner")?;
    assert_eq!(banner.kind, BannerKind::Info);
    assert_eq!(banner.text, rust_i18n::t!("media.preview_copy_empty"));
    Ok(())
}

#[test]
fn media_preview_copy_ignores_non_text_states_and_respects_custom_keymap()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::MediaPreviewContent;

    let mut state = seed_gallery_preview_state()?;
    open_text_media_preview(&mut state, "main.rs", "hello preview")?;
    for content in [
        MediaPreviewContent::Loading,
        sample_animated_preview_image(),
        MediaPreviewContent::Error("decode failed".to_owned()),
    ] {
        state.banner = None;
        if let Overlay::MediaPreview(ref mut preview) = state.overlay {
            preview.content = content;
        }
        let fx_noop = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char('y'), Modifiers::NONE)),
        );
        assert_eq!(fx_noop, Vec::new());
        assert!(state.banner.is_none());
        assert!(matches!(state.overlay, Overlay::MediaPreview(_)));
    }

    // Rebinding `[chat.messages].copy` to `c` disables `y` and activates `c` in preview.
    state.reload_keymap(&kerm_tui::KeymapFile::parse_toml(
        "[chat.messages]\ncopy = \"c\"\n",
    ));
    open_text_media_preview(&mut state, "notes.txt", "hello preview")?;
    assert_eq!(
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char('y'), Modifiers::NONE)),
        ),
        Vec::new()
    );
    let fx_custom = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('c'), Modifiers::NONE)),
    );
    assert!(matches!(
        fx_custom.as_slice(),
        [Effect::Media(MediaEffect::CopyToClipboard {
            text,
            kind: super::params::CopyKind::PreviewContent,
        })] if text == "hello preview"
    ));
    assert!(matches!(state.overlay, Overlay::MediaPreview(_)));
    Ok(())
}

#[test]
fn main_composer_enter_preserves_thread_edit_and_channel_switch_clears_edit()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, _dev_id, dm_id) = seeded_chat_state()?;
    let reply_id = Uuid::from_u128(777);
    state.editing_post = Some(crate::state::EditingPost {
        post_id: reply_id,
        channel_id: gen_id,
        in_thread: true,
    });
    state.focus = FocusPane::Composer;

    let fx = type_and_enter(&mut state, "hello channel");
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage { channel_id, message, .. })
            if *channel_id == gen_id && message == "hello channel"
    )));
    assert_eq!(
        state.editing_post.as_ref().map(|e| e.post_id),
        Some(reply_id)
    );

    // Non-thread edit + selection must clear when switching channels (e.g. via Alt+Down).
    state.editing_post = Some(crate::state::EditingPost {
        post_id: Uuid::from_u128(888),
        channel_id: gen_id,
        in_thread: false,
    });
    state.stream.selected_post_id = Some(Uuid::from_u128(888));
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::ALT)),
    );
    assert_eq!(state.active_channel_id, Some(dm_id));
    assert!(state.editing_post.is_none());
    assert!(state.stream.selected_post_id.is_none());
    Ok(())
}

#[test]
fn stale_generation_auth_failed_and_thread_reply_sent_are_ignored()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let stale_gen = state.workspace_generation;
    state.next_workspace_generation();

    let auth_fx = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::AuthFailed {
            generation: stale_gen,
            reason: "stale 401".to_owned(),
            env_path_display: "/tmp/.env".to_owned(),
        }),
    );
    assert_eq!(auth_fx, Vec::new());
    assert!(matches!(state.screen, Screen::Chat));

    let reply: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(901),
        "channel_id": gen_id,
        "user_id": Uuid::from_u128(10),
        "root_id": Uuid::from_u128(900),
        "message": "late reply",
        "create_at": 1_700_000_000_000_u64
    }))?;
    let reply_fx = reduce(
        &mut state,
        Action::Thread(ThreadAction::ReplySent {
            origin: ReplyOrigin {
                generation: stale_gen,
                subdomain: kerm_chat_api::Subdomain::parse("beta")?,
                sender_user_id: Uuid::from_u128(10),
            },
            sent: Box::new(SentPost {
                post: reply,
                draft_policy: DraftClearPolicy::IfUnchanged(None),
            }),
        }),
    );
    assert_eq!(reply_fx, Vec::new());
    Ok(())
}

#[test]
fn thread_load_failed_restores_pagination_and_fences_root_and_request()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root_a = Uuid::from_u128(910);
    let root_b = Uuid::from_u128(911);
    let root_post = make_thread_post(910, gen_id, None, "root", 1_700_000_000_000)?;
    let req_id = state.open_thread(gen_id, root_post);
    if let Some(t) = state.thread.as_deref_mut() {
        (
            t.session.loading,
            t.session.older_request_id,
            t.session.pagination,
        ) = (false, req_id, PaginationState::Loading);
    }

    // Wrong root_post_id must be ignored.
    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::Thread(ThreadAction::LoadFailed {
            generation,
            channel_id: gen_id,
            root_post_id: root_b,
            request_id: req_id,
            is_older_page: true,
            message: "wrong thread".to_owned(),
        }),
    );
    assert!(state.banner.is_none());
    assert_eq!(
        state.thread.as_ref().map(|t| t.session.pagination),
        Some(PaginationState::Loading)
    );

    // Matching thread failure resets loading and restores HasMore.
    reduce(
        &mut state,
        Action::Thread(ThreadAction::LoadFailed {
            generation,
            channel_id: gen_id,
            root_post_id: root_a,
            request_id: req_id,
            is_older_page: true,
            message: "network error".to_owned(),
        }),
    );
    assert_eq!(
        state
            .thread
            .as_ref()
            .map(|t| (t.session.loading, t.session.pagination)),
        Some((false, PaginationState::HasMore))
    );
    assert!(state.banner.is_some());
    Ok(())
}

fn make_loaded_thread_page(
    root_post_id: Uuid,
    request_id: u64,
    is_older_page: bool,
    posts: Vec<kerm_chat_api::models::post::Post>,
    has_next: bool,
) -> crate::state::LoadedThreadPage {
    let channel_id = posts.first().map_or(Uuid::nil(), |p| p.channel_id);
    let order = posts.iter().map(|p| p.id).collect();
    let map = posts.into_iter().map(|p| (p.id, p)).collect();
    crate::state::LoadedThreadPage {
        channel_id,
        root_post_id,
        request_id,
        is_older_page,
        posts: kerm_chat_api::models::post::PostList {
            order,
            posts: map,
            next_post_id: None,
            prev_post_id: None,
            has_next,
            has_limitation: false,
        },
        users: Vec::new(),
    }
}

fn find_thread_load_req(effects: &[Effect], want_older: bool) -> Option<u64> {
    effects.iter().find_map(|fx| match fx {
        Effect::Query(QueryEffect::LoadPostThread(p)) if p.from_post.is_some() == want_older => {
            Some(p.request_id)
        }
        _ => None,
    })
}

#[test]
fn thread_realtime_refresh_merges_paginated_replies_and_preserves_reply_count()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let mut root = make_thread_post(920, gen_id, None, "root", 1_000)?;
    root.reply_count = 42;
    let r_old = make_thread_post(921, gen_id, Some(root.id), "older", 2_000)?;
    let r_mid = make_thread_post(922, gen_id, Some(root.id), "mid", 3_000)?;
    let r_new = make_thread_post(923, gen_id, Some(root.id), "newest", 4_000)?;
    state.stream.buffer.posts = vec![root.clone()];

    // Initial load with has_next = true must preserve server reply_count (42).
    let req1 = state.open_thread(gen_id, root.clone());
    let posts1 = vec![root.clone(), r_mid.clone()];
    state.apply_thread_posts(make_loaded_thread_page(root.id, req1, false, posts1, true));
    assert_eq!(state.stream.buffer.posts[0].reply_count, 42);

    // Load older page reaching Exhausted -> reply_count becomes exact (2).
    let req2 = state.next_thread_request_id();
    if let Some(t) = state.thread.as_deref_mut() {
        t.session.older_request_id = req2;
        t.session.pagination = PaginationState::Loading;
    }
    let posts2 = vec![r_old.clone()];
    state.apply_thread_posts(make_loaded_thread_page(root.id, req2, true, posts2, false));
    assert_eq!(state.stream.buffer.posts[0].reply_count, 2);

    // Realtime refresh of latest page must keep r_old and keep Exhausted pagination.
    let req3 = state.next_thread_request_id();
    if let Some(t) = state.thread.as_deref_mut() {
        t.session.request_id = req3;
    }
    let posts3 = vec![root.clone(), r_mid.clone(), r_new.clone()];
    state.apply_thread_posts(make_loaded_thread_page(root.id, req3, false, posts3, true));
    let ids: Vec<Uuid> = state
        .thread
        .as_ref()
        .map_or_default(|t| t.stream.buffer.posts.iter().map(|p| p.id).collect());
    assert_eq!(ids, vec![root.id, r_old.id, r_mid.id, r_new.id]);
    assert_eq!(
        state.thread.as_ref().map(|t| t.session.pagination),
        Some(PaginationState::Exhausted)
    );
    Ok(())
}

#[test]
fn thread_older_pagination_not_deadlocked_by_concurrent_refresh_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(930, gen_id, None, "root", 1_000)?;
    let r1 = make_thread_post(931, gen_id, Some(root.id), "reply", 2_000)?;
    state.stream.buffer.posts = vec![root.clone()];
    let req1 = state.open_thread(gen_id, root.clone());
    let init = make_loaded_thread_page(root.id, req1, false, vec![root.clone(), r1], true);
    state.apply_thread_posts(init);

    state.focus = FocusPane::ThreadMessages;
    let rev_before = state.thread.as_ref().map_or(0, |t| t.stream.posts_revision);
    let key = KeyEvent::new(KeyCode::Up, Modifiers::NONE);
    let older_req =
        find_thread_load_req(&reduce(&mut state, Action::Key(key)), true).ok_or("older")?;
    assert!(state.thread.as_ref().map_or(0, |t| t.stream.posts_revision) > rev_before);

    let generation = state.workspace_generation;
    let event = kerm_chat_rt::RealtimeEvent::Domain {
        scope: kerm_chat_rt::EventScope::Posts,
        event_name: "posted".to_owned(),
        channel: None,
        data: Some(serde_json::json!({ "channel_id": gen_id.to_string() })),
    };
    let rt_fx = reduce(&mut state, Action::Realtime { generation, event });
    let rt_req = find_thread_load_req(&rt_fx, false).ok_or("rt")?;
    for (request_id, is_older_page) in [(rt_req, false), (older_req, true)] {
        let action = Action::Thread(ThreadAction::LoadFailed {
            generation,
            channel_id: gen_id,
            root_post_id: root.id,
            request_id,
            is_older_page,
            message: "err".to_owned(),
        });
        reduce(&mut state, action);
    }
    assert_eq!(
        state.thread.as_ref().map(|t| t.session.pagination),
        Some(PaginationState::HasMore)
    );
    Ok(())
}

#[test]
fn stale_post_and_thread_responses_do_not_insert_users_or_bump_revision()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let stale_user: User = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(9999),
        "username": "ghost"
    }))?;
    let rev_before = state.stream.posts_revision;

    state.apply_post_list(
        crate::state::LoadedPostPage {
            channel_id: gen_id,
            request_id: state.posts_request_id.wrapping_add(99),
            posts: kerm_chat_api::models::post::PostList {
                order: Vec::new(),
                posts: std::collections::BTreeMap::new(),
                next_post_id: None,
                prev_post_id: None,
                has_next: false,
                has_limitation: false,
            },
            users: vec![stale_user.clone()],
            is_around: false,
        },
        false,
    );
    assert!(!state.users.contains_key(&stale_user.id));
    assert_eq!(state.stream.posts_revision, rev_before);

    let root = make_thread_post(940, gen_id, None, "root", 1_000)?;
    let _ = state.open_thread(gen_id, root.clone());
    let thread_rev_before = state.thread.as_ref().map_or(0, |t| t.stream.posts_revision);
    state.apply_thread_posts(crate::state::LoadedThreadPage {
        channel_id: gen_id,
        root_post_id: root.id,
        request_id: 999_999,
        is_older_page: false,
        posts: kerm_chat_api::models::post::PostList {
            order: Vec::new(),
            posts: std::collections::BTreeMap::new(),
            next_post_id: None,
            prev_post_id: None,
            has_next: false,
            has_limitation: false,
        },
        users: vec![stale_user.clone()],
    });
    assert!(!state.users.contains_key(&stale_user.id));
    assert_eq!(
        state.thread.as_ref().map_or(0, |t| t.stream.posts_revision),
        thread_rev_before
    );
    Ok(())
}

#[test]
fn esc_in_thread_panes_dismisses_banner_before_closing_or_clearing()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(950, gen_id, None, "root", 1_000)?;
    let _ = state.open_thread(gen_id, root);

    // Esc in ThreadMessages dismisses banner without closing thread.
    state.focus = FocusPane::ThreadMessages;
    state.set_error("Reply failed".to_owned());
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert!(state.banner.is_none());
    assert!(state.thread.is_some());

    // Esc in ThreadComposer dismisses banner without closing thread or clearing draft.
    state.focus = FocusPane::ThreadComposer;
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.composer.insert_str("draft reply");
    }
    state.set_error("Reply failed again".to_owned());
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert!(state.banner.is_none());
    assert!(state.thread.is_some());
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.composer.lines().join("\n")),
        Some("draft reply".to_owned())
    );
    Ok(())
}

fn render_chat_screen(state: &AppState) -> Result<Vec<String>, std::convert::Infallible> {
    use ratatui::{Terminal, backend::TestBackend};
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let backend = TestBackend::new(80, 24);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| crate::ui::draw(frame, state))?;
    Ok((0..24)
        .map(|y| {
            (0..80)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                .collect::<String>()
        })
        .collect())
}

fn top_visible_message(screen: &[String]) -> Option<u128> {
    screen.iter().find_map(|row| {
        row.split_whitespace()
            .find_map(|word| word.strip_prefix("msg-")?.parse::<u128>().ok())
    })
}

fn make_older_page(
    gen_id: Uuid,
    start: u128,
    count: u128,
    prev: Option<Uuid>,
) -> Result<kerm_chat_api::models::post::PostList, serde_json::Error> {
    let mut order = Vec::new();
    let mut posts = std::collections::BTreeMap::new();
    for i in 0..count {
        let id_num = start - i;
        let id = Uuid::from_u128(id_num);
        order.push(id);
        let filler = "🚀 lorem ipsum dolor sit amet ".repeat(6);
        let post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
            "id": id,
            "channel_id": gen_id,
            "user_id": Uuid::from_u128(99),
            "message": format!("msg-{id_num} {filler}"),
            "create_at": 1_700_000_000_000 + id_num * 1_000,
        }))?;
        posts.insert(id, post);
    }
    Ok(kerm_chat_api::models::post::PostList {
        order,
        posts,
        next_post_id: prev,
        prev_post_id: None,
        has_next: false,
        has_limitation: false,
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "end-to-end scroll/fetch scenario covering four prepend cycles plus realtime merges"
)]
#[test]
fn older_posts_prepend_keeps_viewport_pinned_and_is_idempotent()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{MouseEvent, MouseEventKind};

    let (mut state, gen_id, _dev_id, _dm_id) = seeded_chat_state()?;

    // Initial page: 50 newest posts (ids 1050..1001), then render once to lay out regions.
    let initial_request = state.next_posts_request_id();
    reduce(
        &mut state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id: gen_id,
            request_id: initial_request,
            posts: make_older_page(gen_id, 1050, 50, Some(Uuid::from_u128(1000)))?,
            users: Vec::new(),
            reset_scroll: true,
            is_around: false,
        }),
    );
    state.focus = FocusPane::Messages;
    let _ = render_chat_screen(&state)?;

    for cycle in 0..4_u128 {
        // Scroll up until a prefetch fires (≤15 lines from top), like a real user.
        let mut effects = Vec::new();
        for _ in 0..200 {
            effects = reduce(
                &mut state,
                Action::Mouse(MouseEvent {
                    kind: MouseEventKind::ScrollUp,
                    column: 40,
                    row: 10,
                    modifiers: Modifiers::NONE,
                }),
            );
            if !effects.is_empty() {
                break;
            }
        }
        let (req, before) = match effects.first() {
            Some(Effect::Query(QueryEffect::LoadOlderPosts(p))) => (p.request_id, p.before),
            other => {
                return Err(
                    format!("cycle {cycle}: expected prefetch effect, got {other:?}").into(),
                );
            }
        };
        assert_eq!(before, Uuid::from_u128(1001 - cycle * 50));

        let before_screen = render_chat_screen(&state)?;
        let before_top = top_visible_message(&before_screen)
            .ok_or("expected messages visible right before prepend")?;

        // The API answers with 50 older posts.
        reduce(
            &mut state,
            Action::Post(PostAction::OlderLoaded {
                channel_id: gen_id,
                request_id: req,
                posts: make_older_page(
                    gen_id,
                    1000 - cycle * 50,
                    50,
                    Some(Uuid::from_u128(950 - cycle * 50)),
                )?,
                users: Vec::new(),
            }),
        );
        let after_screen = render_chat_screen(&state)?;
        let after_top = top_visible_message(&after_screen)
            .ok_or("expected messages visible right after prepend")?;

        // Bottom-anchored scrolling: the top-of-viewport message must be pinned across the prepend.
        assert_eq!(
            before_top, after_top,
            "cycle {cycle}: viewport jumped across older-posts prepend"
        );

        // Idempotence: rendering twice without input must not change the screen.
        let again = render_chat_screen(&state)?;
        assert_eq!(
            after_screen, again,
            "cycle {cycle}: render is not idempotent"
        );

        // A realtime posts event triggers a full latest-page reload (reset_scroll: false) while
        // the user is deep in history: the viewport must stay pinned through the merge.
        let reload_request = state.next_posts_request_id();
        let pinned_screen = render_chat_screen(&state)?;
        let pinned_top = top_visible_message(&pinned_screen)
            .ok_or("expected messages visible before realtime merge")?;
        reduce(
            &mut state,
            Action::Post(PostAction::ChannelLoaded {
                channel_id: gen_id,
                request_id: reload_request,
                posts: make_older_page(
                    gen_id,
                    1050,
                    50,
                    Some(Uuid::from_u128(1001 - cycle * 50 - 1)),
                )?,
                users: Vec::new(),
                reset_scroll: false,
                is_around: false,
            }),
        );
        let merged_screen = render_chat_screen(&state)?;
        let merged_top = top_visible_message(&merged_screen)
            .ok_or("expected messages visible after realtime merge")?;
        assert_eq!(
            pinned_top, merged_top,
            "cycle {cycle}: realtime latest-page merge moved the viewport"
        );
    }
    Ok(())
}

#[test]
fn main_composer_alt_and_ctrl_backspace_delete_previous_word() -> Result<(), serde_json::Error> {
    let (mut state, ..) = seeded_chat_state()?;
    state.focus = FocusPane::Composer;
    state.composer.insert_str("hello world again");

    let fx_alt = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, Modifiers::ALT)),
    );
    assert_eq!(fx_alt, Vec::new());
    assert_eq!(state.composer.lines(), &["hello world "]);

    let fx_ctrl = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, Modifiers::CONTROL)),
    );
    assert_eq!(fx_ctrl, Vec::new());
    assert_eq!(state.composer.lines(), &["hello "]);

    // Plain Backspace still deletes a single character.
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &["hello"]);
    Ok(())
}

#[test]
fn thread_composer_alt_and_ctrl_backspace_delete_previous_word()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(960, gen_id, None, "root", 1_000)?;
    let _ = state.open_thread(gen_id, root);
    state.focus = FocusPane::ThreadComposer;
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.composer.insert_str("first second third");
    }

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, Modifiers::ALT)),
    );
    assert_eq!(
        state.thread.as_deref().map(|t| t.composer.lines().to_vec()),
        Some(vec!["first second ".to_owned()])
    );

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, Modifiers::CONTROL)),
    );
    assert_eq!(
        state.thread.as_deref().map(|t| t.composer.lines().to_vec()),
        Some(vec!["first ".to_owned()])
    );
    Ok(())
}

#[test]
fn quick_switcher_alt_and_ctrl_backspace_delete_previous_word() -> Result<(), serde_json::Error> {
    let (mut state, ..) = seeded_chat_state()?;
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('k'), Modifiers::CONTROL)),
    );
    for ch in "dev ops".chars() {
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), Modifiers::NONE)),
        );
    }
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, Modifiers::ALT)),
    );
    let query = match &state.overlay {
        Overlay::QuickSwitcher(sw) => sw.query.as_str(),
        _ => "",
    };
    assert_eq!(query, "dev ");

    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, Modifiers::CONTROL)),
    );
    let query = match &state.overlay {
        Overlay::QuickSwitcher(sw) => sw.query.as_str(),
        _ => "",
    };
    assert_eq!(query, "");
    Ok(())
}

fn send_alt_del_and_guarded_chars(state: &mut AppState) {
    for key in [
        KeyEvent::new(KeyCode::Char('\x7f'), Modifiers::ALT),
        KeyEvent::new(KeyCode::Backspace, Modifiers::ALT),
        KeyEvent::new(KeyCode::Char('x'), Modifiers::ALT),
        KeyEvent::new(KeyCode::Char('\x01'), Modifiers::NONE),
    ] {
        reduce(state, Action::Key(key));
    }
}

#[test]
fn single_line_inputs_handle_alt_del_and_reject_alt_or_control_chars()
-> Result<(), serde_json::Error> {
    let mut onboarding_state =
        AppState::onboarding(ThemePreset::Kerm, "/tmp/.env".to_owned(), None);
    if let Screen::Onboarding(ob) = &mut onboarding_state.screen {
        ob.token_input = "alpha beta gamma".to_owned();
        ob.feedback = Some(kerm_chat_core::onboarding::OnboardingFeedback::Error(
            "invalid".to_owned(),
        ));
    }
    send_alt_del_and_guarded_chars(&mut onboarding_state);
    assert!(matches!(
        &onboarding_state.screen,
        Screen::Onboarding(ob) if ob.token_input == "alpha " && ob.feedback.is_none()
    ));

    let (mut state, ..) = seeded_chat_state()?;
    state.overlay = Overlay::QuickSwitcher(crate::state::QuickSwitcherState {
        query: "dev ops team".to_owned(),
        selected: 2,
        ..crate::state::QuickSwitcherState::default()
    });
    send_alt_del_and_guarded_chars(&mut state);
    assert!(matches!(
        &state.overlay,
        Overlay::QuickSwitcher(sw) if sw.query == "dev " && sw.selected == 0
    ));

    state.overlay = Overlay::ReactionPicker(crate::state::ReactionPickerState {
        post_id: Uuid::from_u128(1),
        query: "thumbs up heart".to_owned(),
        selected: 3,
    });
    send_alt_del_and_guarded_chars(&mut state);
    assert!(matches!(
        &state.overlay,
        Overlay::ReactionPicker(rp) if rp.query == "thumbs " && rp.selected == 0
    ));
    Ok(())
}

#[test]
fn thread_scroll_down_clamps_and_shares_page_step() -> Result<(), Box<dyn std::error::Error>> {
    use crate::state::MessageStreamState;

    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(501),
        "channel_id": gen_id,
        "user_id": Uuid::from_u128(99),
        "message": "root",
        "create_at": 1_700_000_000_000_u64,
    }))?;
    state.stream.buffer.posts = vec![root.clone()];
    state.open_thread(gen_id, root);

    state.stream.last_max_scroll.set(12);
    state.stream.scroll_from_bottom.set(50);
    state.stream.scroll_down(3);
    assert_eq!(state.stream.scroll_from_bottom.get(), 9);

    let thread_scroll = |s: &AppState| {
        s.thread
            .as_deref()
            .map(|t| t.stream.scroll_from_bottom.get())
    };
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.last_max_scroll.set(12);
        thread.stream.scroll_from_bottom.set(50);
    }
    state.scroll_thread_down(3);
    assert_eq!(thread_scroll(&state), Some(9));

    assert_eq!(MessageStreamState::page_step(0), 10);
    assert_eq!(MessageStreamState::page_step(1), 1);
    assert_eq!(MessageStreamState::page_step(20), 18);

    state.stream.last_max_scroll.set(30);
    state.stream.scroll_from_bottom.set(0);
    state.focus = FocusPane::Messages;
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::PageUp, Modifiers::NONE)),
    );
    assert_eq!(state.stream.scroll_from_bottom.get(), 10);

    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.last_max_scroll.set(30);
        thread.stream.scroll_from_bottom.set(0);
    }
    state.focus = FocusPane::ThreadMessages;
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::PageUp, Modifiers::NONE)),
    );
    assert_eq!(thread_scroll(&state), Some(10));
    Ok(())
}

#[test]
fn channel_and_thread_share_prefetch_threshold() -> Result<(), Box<dyn std::error::Error>> {
    use crate::state::{PREFETCH_THRESHOLD_LINES, PaginationState};

    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(501),
        "channel_id": gen_id,
        "user_id": Uuid::from_u128(99),
        "message": "root",
        "create_at": 1_700_000_000_000_u64,
    }))?;
    state.stream.buffer.posts = vec![root.clone()];
    state.open_thread(gen_id, root);

    state.pagination = PaginationState::HasMore;
    state.oldest_post_id = Some(Uuid::from_u128(501));
    state.stream.last_max_scroll.set(100);
    state
        .stream
        .scroll_from_bottom
        .set(100 - (PREFETCH_THRESHOLD_LINES + 1));
    assert!(!state.stream.should_prefetch_older(state.pagination));
    state
        .stream
        .scroll_from_bottom
        .set(100 - PREFETCH_THRESHOLD_LINES);
    assert!(state.stream.should_prefetch_older(state.pagination));

    if let Some(thread) = state.thread.as_deref_mut() {
        thread.session.pagination = PaginationState::HasMore;
        thread.session.oldest_reply_id = Some(Uuid::from_u128(502));
        thread.stream.last_max_scroll.set(100);
        thread
            .stream
            .scroll_from_bottom
            .set(100 - (PREFETCH_THRESHOLD_LINES + 1));
        assert!(
            !thread
                .stream
                .should_prefetch_older(thread.session.pagination)
        );
        thread
            .stream
            .scroll_from_bottom
            .set(100 - PREFETCH_THRESHOLD_LINES);
        assert!(
            thread
                .stream
                .should_prefetch_older(thread.session.pagination)
        );
    }
    Ok(())
}

#[test]
fn reset_active_channel_state_clears_all_channel_scoped_fields()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::{EditingPost, PaginationState};

    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(601),
        "channel_id": gen_id,
        "user_id": Uuid::from_u128(99),
        "message": "hello",
        "create_at": 1_700_000_000_000_u64,
    }))?;
    state.stream.buffer.posts = vec![post.clone()];
    state.stream.selected_post_id = Some(post.id);
    state.stream.scroll_from_bottom.set(14);
    state.stream.last_max_scroll.set(40);
    state.oldest_post_id = Some(post.id);
    state.unread_divider_at = Some(1_700_000_000_000);
    state.pagination = PaginationState::HasMore;
    state.has_limitation = true;
    state.editing_post = Some(EditingPost {
        post_id: post.id,
        channel_id: gen_id,
        in_thread: false,
    });
    state
        .pending_attachments
        .push(kerm_chat_core::attachments::PendingAttachment {
            source: kerm_chat_core::attachments::AttachmentSource::Bytes(vec![1, 2, 3]),
            filename: "clip.png".to_owned(),
            size: 3,
        });
    state.record_typing(gen_id, None, Uuid::from_u128(77));
    state.open_thread(gen_id, post);

    let prev_rev = state.stream.posts_revision;
    let prev_older_req = state.older_posts_request_id;
    state.reset_active_channel_state();

    assert!(state.thread.is_none());
    assert!(state.editing_post.is_none());
    assert_eq!(state.pending_attachments.len(), 0);
    assert_eq!(state.stream.buffer.posts.len(), 0);
    assert!(state.stream.selected_post_id.is_none());
    assert_eq!(state.stream.scroll_from_bottom.get(), 0);
    assert_eq!(state.stream.last_max_scroll.get(), 0);
    assert_ne!(state.stream.posts_revision, prev_rev);
    assert!(state.oldest_post_id.is_none());
    assert!(state.unread_divider_at.is_none());
    assert_eq!(state.pagination, PaginationState::Exhausted);
    assert_ne!(state.older_posts_request_id, prev_older_req);
    assert_eq!(state.typing.len(), 0);
    assert!(!state.has_limitation);
    Ok(())
}

#[test]
fn upsert_post_soft_deleted_reply_and_root_remove_cleanly() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(701, gen_id, None, "root", 1_000)?;
    let reply_a = make_thread_post(702, gen_id, Some(root.id), "reply a", 1_100)?;
    let reply_b = make_thread_post(703, gen_id, Some(root.id), "reply b", 1_200)?;

    state.stream.buffer.posts = vec![root.clone()];
    let _ = state.open_thread(gen_id, root.clone());
    state.upsert_post(reply_a.clone());
    state.upsert_post(reply_b);

    assert_eq!(
        state
            .thread
            .as_deref()
            .map(crate::state::ThreadState::reply_count),
        Some(2)
    );
    assert_eq!(state.stream.buffer.posts[0].reply_count, 2);

    let mut deleted_reply = reply_a;
    deleted_reply.delete_at = Some(2_000);
    state.upsert_post(deleted_reply);

    let thread = state.thread.as_deref().ok_or("thread should remain open")?;
    assert_eq!(thread.reply_count(), 1);
    assert_eq!(thread.stream.buffer.posts.len(), 2);
    assert!(
        thread
            .stream
            .buffer
            .posts
            .iter()
            .all(|p| p.id != Uuid::from_u128(702))
    );
    assert_eq!(state.stream.buffer.posts[0].reply_count, 1);

    let mut deleted_root = root;
    deleted_root.delete_at = Some(3_000);
    state.upsert_post(deleted_root);

    assert!(state.thread.is_none());
    assert!(state.stream.buffer.posts.is_empty());
    Ok(())
}

#[test]
fn reaction_picker_click_below_last_row_keeps_modal_open() -> Result<(), Box<dyn std::error::Error>>
{
    use kerm_tui::event::{MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;

    let (mut state, ..) = seeded_chat_state()?;
    let post_id = Uuid::from_u128(801);
    let query = "rocket".to_owned();
    let count = crate::state::filtered_reactions_for_post(&query, &[], &state.custom_emojis).len();
    assert!(
        (1..10).contains(&count),
        "expected 1..10 matches for '{query}', got {count}"
    );

    state.layout.set(crate::state::LayoutRegions {
        overlay_modal: Rect::new(10, 4, 40, 16),
        overlay_list: Rect::new(12, 7, 36, 12),
        overlay_list_offset: 0,
        ..crate::state::LayoutRegions::default()
    });
    state.overlay = Overlay::ReactionPicker(crate::state::ReactionPickerState {
        post_id,
        query,
        selected: 0,
    });

    let empty_row = 7 + u16::try_from(count)?;
    let effects = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 15,
            row: empty_row,
            modifiers: Modifiers::NONE,
        }),
    );
    assert_eq!(effects, []);
    assert!(matches!(state.overlay, Overlay::ReactionPicker(_)));

    let effects = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 15,
            row: 7,
            modifiers: Modifiers::NONE,
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Post(PostEffect::AddReaction(p))] if p.post_id == post_id
    ));
    Ok(())
}

#[test]
fn ctrl_u_clears_composer_and_resets_history_without_emitting_typing()
-> Result<(), serde_json::Error> {
    let (mut state, _gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
    state.input_history.push("previous message".to_owned());
    let _ = state.input_history.older("");
    assert!(state.input_history.is_browsing());
    state.composer.insert_str("draft to clear");
    state.completion_visibility = crate::state::CompletionVisibility::Dismissed;

    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('u'), Modifiers::CONTROL)),
    );
    assert_eq!(effects, []);
    assert_eq!(state.composer.lines(), &[""]);
    assert!(!state.input_history.is_browsing());
    assert_eq!(
        state.completion_visibility,
        crate::state::CompletionVisibility::Visible
    );
    Ok(())
}

#[test]
fn thread_composer_page_keys_use_viewport_step_and_prefetch_older_posts()
-> Result<(), Box<dyn std::error::Error>> {
    use ratatui::layout::Rect;

    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(901, gen_id, None, "root", 1_000)?;
    let oldest_reply = Uuid::from_u128(902);
    state.stream.buffer.posts = vec![root.clone()];
    let _ = state.open_thread(gen_id, root.clone());
    assert_eq!(state.focus, FocusPane::ThreadComposer);

    state.layout.set(crate::state::LayoutRegions {
        thread_stream: Rect::new(0, 0, 40, 20),
        ..crate::state::LayoutRegions::default()
    });
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.session.pagination = PaginationState::HasMore;
        thread.session.oldest_reply_id = Some(oldest_reply);
        thread.stream.last_max_scroll.set(20);
        thread.stream.scroll_from_bottom.set(0);
    }

    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::PageUp, Modifiers::NONE)),
    );
    let thread = state.thread.as_deref().ok_or("missing thread")?;
    assert_eq!(thread.stream.scroll_from_bottom.get(), 18);
    assert_eq!(thread.session.pagination, PaginationState::Loading);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Query(QueryEffect::LoadPostThread(p))]
            if p.channel_id == gen_id
                && p.root_post_id == root.id
                && p.from_post == Some(oldest_reply)
                && p.request_id == thread.session.older_request_id
    ));

    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::PageDown, Modifiers::NONE)),
    );
    assert_eq!(effects, []);
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.stream.scroll_from_bottom.get()),
        Some(0)
    );
    Ok(())
}

#[test]
fn help_modal_mouse_dismissal_resets_help_scroll() -> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;

    let (mut state, ..) = seeded_chat_state()?;
    state.layout.set(crate::state::LayoutRegions {
        overlay_modal: Rect::new(10, 4, 60, 14),
        modal_cancel_btn: Rect::new(60, 16, 8, 1),
        ..crate::state::LayoutRegions::default()
    });
    let click = |col, row| {
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: col,
            row,
            modifiers: Modifiers::NONE,
        })
    };

    // Dismiss via mouse click outside overlay_modal resets help_scroll.
    state.open_overlay(Overlay::Help);
    state.help_scroll = 5;
    let effects = reduce(&mut state, click(2, 1));
    assert_eq!(effects, []);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.help_scroll, 0);

    // Dismiss via [Esc] button hit-rect also resets help_scroll.
    state.open_overlay(Overlay::Help);
    state.help_scroll = 5;
    let effects = reduce(&mut state, click(62, 16));
    assert_eq!(effects, []);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.help_scroll, 0);
    Ok(())
}

#[test]
fn switching_channel_while_editing_post_clears_composer() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, gen_id, _dev_id, dm_id) = seeded_chat_state()?;
    let me_id = state.me.as_ref().map(|m| m.id).ok_or("missing me")?;
    let own: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(701),
        "channel_id": gen_id,
        "user_id": me_id,
        "message": "channel A edit body",
        "create_at": 1_000_u64,
    }))?;
    state.stream.buffer.posts = vec![own.clone()];
    state.focus = FocusPane::Composer;

    // Enter edit mode on own post in Channel A.
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('e'), Modifiers::CONTROL)),
    );
    assert_eq!(state.editing_post.map(|e| e.post_id), Some(own.id));
    assert_eq!(state.composer.lines(), ["channel A edit body"]);

    // Switch to Channel B (Alt+Down) cancels edit mode and clears the edited post body.
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::ALT)),
    );
    assert_eq!(state.active_channel_id, Some(dm_id));
    assert!(state.editing_post.is_none());
    assert_eq!(state.composer.lines(), [""]);

    // Switching channels with a normal non-edit draft saves it per-channel and restores on return.
    state.composer.insert_str("unsent draft");
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, Modifiers::ALT)),
    );
    assert_eq!(state.active_channel_id, Some(gen_id));
    assert_eq!(state.composer.lines(), [""]);
    assert_eq!(state.draft_message(dm_id, None), Some("unsent draft"));
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::ALT)),
    );
    assert_eq!(state.active_channel_id, Some(dm_id));
    assert_eq!(state.composer.lines(), ["unsent draft"]);
    Ok(())
}

fn sample_clipboard_png() -> kerm_chat_core::attachments::PendingAttachment {
    kerm_chat_core::attachments::PendingAttachment::from_bytes(
        "shot.png".to_owned(),
        b"\x89PNG\r\n\x1a\n1234".to_vec(),
    )
}

#[test]
fn stale_thread_clipboard_image_read_is_dropped_without_channel_fallback()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root_a = make_thread_post(910, gen_id, None, "root A", 1_000)?;
    let root_b = make_thread_post(911, gen_id, None, "root B", 2_000)?;
    state.stream.buffer.posts = vec![root_a.clone(), root_b.clone()];
    let _ = state.open_thread(gen_id, root_a.clone());

    let thread_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('v'), Modifiers::CONTROL)),
    );
    let thread_target = ClipboardTarget {
        generation: state.workspace_generation,
        channel_id: gen_id,
        root_post_id: Some(root_a.id),
    };
    assert_eq!(
        thread_fx,
        vec![Effect::Media(MediaEffect::ReadClipboardImage(
            thread_target
        ))]
    );

    // Closing the thread before ClipboardImageRead arrives drops it cleanly (no fallback to channel).
    state.close_thread();
    state.clear_banner();
    reduce(
        &mut state,
        Action::Media(MediaAction::ClipboardImageRead {
            target: thread_target,
            result: Ok(Some(sample_clipboard_png())),
        }),
    );
    assert_eq!(state.pending_attachments.len(), 0);
    assert!(state.banner.is_none());

    // Opening a different thread before the old thread's completion arrives also drops it cleanly.
    let _ = state.open_thread(gen_id, root_b);
    state.clear_banner();
    reduce(
        &mut state,
        Action::Media(MediaAction::ClipboardImageRead {
            target: thread_target,
            result: Ok(Some(sample_clipboard_png())),
        }),
    );
    assert_eq!(state.pending_attachments.len(), 0);
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.session.pending_attachments.len()),
        Some(0)
    );
    assert!(state.banner.is_none());
    Ok(())
}

#[test]
fn stale_channel_clipboard_image_read_is_dropped_on_channel_switch_and_generation_change()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    let channel_target = ClipboardTarget {
        generation: state.workspace_generation,
        channel_id: gen_id,
        root_post_id: None,
    };

    // Switching channels before a main-composer clipboard read arrives drops it cleanly.
    state.active_channel_id = Some(dev_id);
    state.clear_banner();
    reduce(
        &mut state,
        Action::Media(MediaAction::ClipboardImageRead {
            target: channel_target,
            result: Ok(Some(sample_clipboard_png())),
        }),
    );
    assert_eq!(state.pending_attachments.len(), 0);
    assert!(state.banner.is_none());

    // Workspace generation bump also drops stale completions (even if channel_id matches).
    state.active_channel_id = Some(gen_id);
    let _ = state.next_workspace_generation();
    state.clear_banner();
    reduce(
        &mut state,
        Action::Media(MediaAction::ClipboardImageRead {
            target: channel_target,
            result: Ok(Some(sample_clipboard_png())),
        }),
    );
    assert_eq!(state.pending_attachments.len(), 0);
    assert!(state.banner.is_none());
    Ok(())
}

#[derive(Clone, Copy)]
struct PermalinkTarget {
    post_id: Uuid,
    channel_id: Uuid,
    root_id: Option<Uuid>,
    delete_at: u64,
}

fn press_g(state: &mut AppState) -> Vec<Effect> {
    reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Char('g'), Modifiers::NONE)),
    )
}

fn make_permalink_post(
    post_id: u128,
    channel_id: Uuid,
    target: PermalinkTarget,
) -> Result<kerm_chat_api::models::post::Post, serde_json::Error> {
    let root_str = target.root_id.map_or_else(String::new, |id| id.to_string());
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(post_id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(99),
        "message": format!("See https://acme.kchat.infomaniak.com/acme/pl/{}", target.post_id),
        "create_at": 1_765_026_100_000_u64,
        "metadata": {
            "embeds": [{
                "type": "permalink",
                "data": {
                    "post_id": target.post_id,
                    "team_name": "acme",
                    "channel_id": target.channel_id,
                    "channel_display_name": "Target",
                    "channel_type": "O",
                    "post": {
                        "id": target.post_id,
                        "channel_id": target.channel_id,
                        "user_id": Uuid::from_u128(99),
                        "root_id": root_str,
                        "message": "Original quoted message",
                        "create_at": 1_765_026_000_000_u64,
                        "delete_at": target.delete_at,
                    }
                }
            }]
        }
    }))
}

fn seed_detached_around_window(
    state: &mut AppState,
    channel_id: Uuid,
) -> Result<(), serde_json::Error> {
    let req_id = state.next_posts_request_id();
    let mut around = make_post_list(channel_id, &[(852, 2_000), (851, 1_000)], None, false)?;
    around.prev_post_id = Some(Uuid::from_u128(853));
    reduce(
        state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id,
            request_id: req_id,
            posts: around,
            users: Vec::new(),
            reset_scroll: true,
            is_around: true,
        }),
    );
    Ok(())
}

#[test]
fn jump_to_permalink_case_1_same_channel_is_instant_with_zero_effects()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let target = make_thread_post(801, gen_id, None, "Original message", 1_000)?;
    let linker = make_permalink_post(
        802,
        gen_id,
        PermalinkTarget {
            post_id: target.id,
            channel_id: gen_id,
            root_id: None,
            delete_at: 0,
        },
    )?;
    state.stream.buffer.posts = vec![target.clone(), linker.clone()];
    state.stream.selected_post_id = Some(linker.id);
    state.focus = FocusPane::Messages;

    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('g'), Modifiers::NONE)),
    );
    assert_eq!(effects, Vec::new());
    assert_eq!(state.active_channel_id, Some(gen_id));
    assert_eq!(state.focus, FocusPane::Messages);
    assert_eq!(state.stream.selected_post_id, Some(target.id));
    assert!(state.stream.pending_scroll_to_selected.get());
    Ok(())
}

fn load_around_page(
    state: &mut AppState,
    channel_id: Uuid,
    request_id: u64,
    posts: kerm_chat_api::models::post::PostList,
) -> Vec<Effect> {
    reduce(
        state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id,
            request_id,
            posts,
            users: Vec::new(),
            reset_scroll: true,
            is_around: true,
        }),
    )
}

#[test]
fn jump_to_permalink_case_2_cross_channel_expands_section_and_loads_around()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    let target_id = Uuid::from_u128(811);
    let target = PermalinkTarget {
        post_id: target_id,
        channel_id: dev_id,
        root_id: None,
        delete_at: 0,
    };
    let linker = make_permalink_post(812, gen_id, target)?;
    seed_channels_category(&mut state, "ch_cat_1", &[gen_id, dev_id], true)?;
    state.stream.buffer.posts = vec![linker.clone()];
    state.stream.selected_post_id = Some(linker.id);
    state.focus = FocusPane::Messages;

    let effects = press_g(&mut state);
    assert!(!state.is_section_collapsed("channels"));
    assert_eq!(state.active_channel_id, Some(dev_id));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateCategory(p))
            if p.category.id == "ch_cat_1" && !p.category.collapsed
    )));
    let req_id = effects
        .iter()
        .find_map(|e| match e {
            Effect::Query(QueryEffect::LoadChannelPosts(p))
                if p.channel_id == dev_id
                    && p.cursor == kerm_chat_api::PostPageCursor::Around(target_id) =>
            {
                Some(p.request_id)
            }
            _ => None,
        })
        .ok_or("expected LoadChannelPosts with Around cursor")?;

    let stale_page = make_post_list(dev_id, &[(811, 1_000)], None, false)?;
    load_around_page(&mut state, dev_id, req_id + 99, stale_page);
    assert!(state.stream.buffer.posts.is_empty());

    let mut around = make_post_list(
        dev_id,
        &[(813, 3_000), (811, 2_000), (810, 1_000)],
        Some(Uuid::from_u128(809)),
        false,
    )?;
    around.prev_post_id = Some(Uuid::from_u128(814));
    assert_eq!(load_around_page(&mut state, dev_id, req_id, around), vec![]);
    assert_eq!(state.stream.selected_post_id, Some(target_id));
    assert!(state.stream.pending_scroll_to_selected.get());
    assert_eq!(state.newer_pagination, PaginationState::HasMore);
    assert_eq!(state.pagination, PaginationState::HasMore);
    Ok(())
}

#[test]
fn jump_to_permalink_case_3_thread_reply_opens_thread_and_selects_reply()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    let (root_id, reply_id) = (Uuid::from_u128(820), Uuid::from_u128(821));
    let target = PermalinkTarget {
        post_id: reply_id,
        channel_id: dev_id,
        root_id: Some(root_id),
        delete_at: 0,
    };
    let linker = make_permalink_post(822, gen_id, target)?;
    state.stream.selected_post_id = Some(linker.id);
    state.stream.buffer.posts = vec![linker];
    state.focus = FocusPane::Messages;

    let effects = press_g(&mut state);
    assert_eq!(state.active_channel_id, Some(dev_id));
    assert_eq!(state.focus, FocusPane::ThreadMessages);
    let thread_req = effects
        .iter()
        .find_map(|e| match e {
            Effect::Query(QueryEffect::LoadPostThread(p)) if p.root_post_id == root_id => {
                Some(p.request_id)
            }
            _ => None,
        })
        .ok_or("expected LoadPostThread effect")?;

    let root = make_thread_post(820, dev_id, None, "Thread root", 1_000)?;
    let reply = make_thread_post(821, dev_id, Some(root_id), "Target reply", 2_000)?;
    let page = crate::state::LoadedThreadPage {
        channel_id: dev_id,
        root_post_id: root_id,
        request_id: thread_req,
        is_older_page: false,
        posts: kerm_chat_api::models::post::PostList {
            order: vec![reply_id, root_id],
            posts: std::collections::BTreeMap::from([(root.id, root), (reply.id, reply)]),
            next_post_id: None,
            prev_post_id: None,
            has_next: false,
            has_limitation: false,
        },
        users: Vec::new(),
    };
    reduce(
        &mut state,
        Action::Thread(ThreadAction::Loaded(Box::new(page))),
    );
    let thread = state.thread.as_deref().ok_or("thread should stay open")?;
    assert_eq!(thread.stream.selected_post_id, Some(reply_id));
    assert!(thread.stream.pending_scroll_to_selected.get());
    Ok(())
}

fn dispatch_loaded_thread(
    state: &mut AppState,
    root_id: Uuid,
    (req_id, is_older, has_next): (u64, bool, bool),
    posts: Vec<kerm_chat_api::models::post::Post>,
) -> Vec<Effect> {
    reduce(
        state,
        Action::Thread(ThreadAction::Loaded(Box::new(make_loaded_thread_page(
            root_id, req_id, is_older, posts, has_next,
        )))),
    )
}

#[test]
fn jump_to_permalink_older_thread_reply_paginates_until_selected_and_scrolled()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    let (root_id, older_id, latest_id) = (
        Uuid::from_u128(825),
        Uuid::from_u128(826),
        Uuid::from_u128(827),
    );
    let linker = make_permalink_post(
        828,
        gen_id,
        PermalinkTarget {
            post_id: older_id,
            channel_id: dev_id,
            root_id: Some(root_id),
            delete_at: 0,
        },
    )?;
    state.stream.selected_post_id = Some(linker.id);
    state.stream.buffer.posts = vec![linker];
    state.focus = FocusPane::Messages;

    let effects = press_g(&mut state);
    let req1 = find_thread_load_req(&effects, false).ok_or("expected initial LoadPostThread")?;
    let root = make_thread_post(825, dev_id, None, "Thread root", 1_000)?;
    let latest = make_thread_post(827, dev_id, Some(root_id), "Latest reply", 3_000)?;
    let page1_fx =
        dispatch_loaded_thread(&mut state, root_id, (req1, false, true), vec![latest, root]);
    let req2 = page1_fx
        .iter()
        .find_map(|e| match e {
            Effect::Query(QueryEffect::LoadPostThread(p))
                if p.root_post_id == root_id && p.from_post == Some(latest_id) =>
            {
                Some(p.request_id)
            }
            _ => None,
        })
        .ok_or("expected automatic older LoadPostThread")?;

    let older = make_thread_post(826, dev_id, Some(root_id), "Older target reply", 2_000)?;
    let _ = dispatch_loaded_thread(&mut state, root_id, (req2, true, false), vec![older]);
    let thread = state.thread.as_deref().ok_or("thread should stay open")?;
    assert_eq!(thread.stream.selected_post_id, Some(older_id));
    assert!(thread.stream.pending_scroll_to_selected.get());
    assert_eq!(thread.session.pending_select_post_id, None);
    Ok(())
}

#[test]
fn jump_to_missing_thread_reply_clears_pending_when_exhausted_and_reuses_open_thread()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _, dev_id, _) = seeded_chat_state()?;
    let (root_id, missing_id, latest_id) = (
        Uuid::from_u128(835),
        Uuid::from_u128(836),
        Uuid::from_u128(837),
    );

    let fx = super::jump::jump_to_post(&mut state, dev_id, missing_id, Some(root_id));
    let req1 = find_thread_load_req(&fx, false).ok_or("expected initial LoadPostThread")?;
    let root = make_thread_post(835, dev_id, None, "Root", 1_000)?;
    let latest = make_thread_post(837, dev_id, Some(root_id), "Latest", 2_000)?;
    state.stream.buffer.posts = vec![root.clone()];
    let exhausted_fx = dispatch_loaded_thread(
        &mut state,
        root_id,
        (req1, false, false),
        vec![latest, root],
    );
    assert!(find_thread_load_req(&exhausted_fx, true).is_none());
    let thread = state.thread.as_deref().ok_or("thread open")?;
    assert_eq!(thread.session.pending_select_post_id, None);
    assert_eq!(thread.stream.selected_post_id, None);

    // Jumping to an already-loaded reply in the open thread selects it with zero effects
    assert_eq!(
        super::jump::jump_to_post(&mut state, dev_id, latest_id, Some(root_id)),
        Vec::new()
    );
    let thread = state.thread.as_deref().ok_or("thread open")?;
    assert_eq!(thread.stream.selected_post_id, Some(latest_id));
    assert!(thread.stream.pending_scroll_to_selected.get());
    Ok(())
}

#[test]
fn jump_to_older_thread_reply_clears_pending_on_older_page_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _, dev_id, _) = seeded_chat_state()?;
    let generation = state.workspace_generation;
    let (root_id, missing_id) = (Uuid::from_u128(835), Uuid::from_u128(836));

    let fx = super::jump::jump_to_post(&mut state, dev_id, missing_id, Some(root_id));
    let req1 = find_thread_load_req(&fx, false).ok_or("expected initial LoadPostThread")?;
    let root = make_thread_post(835, dev_id, None, "Root", 1_000)?;
    let latest = make_thread_post(837, dev_id, Some(root_id), "Latest", 2_000)?;
    let page_fx =
        dispatch_loaded_thread(&mut state, root_id, (req1, false, true), vec![latest, root]);
    let older_req = find_thread_load_req(&page_fx, true).ok_or("expected older LoadPostThread")?;
    reduce(
        &mut state,
        Action::Thread(ThreadAction::LoadFailed {
            generation,
            channel_id: dev_id,
            root_post_id: root_id,
            request_id: older_req,
            is_older_page: true,
            message: "timeout".to_owned(),
        }),
    );
    let thread = state.thread.as_deref().ok_or("thread open")?;
    assert_eq!(thread.session.pending_select_post_id, None);
    assert_eq!(thread.session.pagination, PaginationState::HasMore);
    Ok(())
}

#[test]
fn jump_to_permalink_case_4_deleted_and_inaccessible_show_localized_toasts()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let deleted = make_permalink_post(
        831,
        gen_id,
        PermalinkTarget {
            post_id: Uuid::from_u128(830),
            channel_id: gen_id,
            root_id: None,
            delete_at: 1_700_000,
        },
    )?;
    let unavail = make_permalink_post(
        833,
        gen_id,
        PermalinkTarget {
            post_id: Uuid::from_u128(832),
            channel_id: Uuid::from_u128(9999),
            root_id: None,
            delete_at: 0,
        },
    )?;
    state.stream.buffer.posts = vec![deleted.clone(), unavail.clone()];
    state.focus = FocusPane::Messages;

    state.stream.selected_post_id = Some(deleted.id);
    assert_eq!(press_g(&mut state), Vec::new());
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );

    state.clear_banner();
    state.stream.selected_post_id = Some(unavail.id);
    assert_eq!(press_g(&mut state), Vec::new());
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    Ok(())
}

#[test]
fn detached_around_window_guards_realtime_and_end_reloads_latest()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    seed_detached_around_window(&mut state, gen_id)?;
    assert_eq!(state.newer_pagination, PaginationState::HasMore);
    assert!(state.take_pending_read_receipt().is_none());

    let generation = state.workspace_generation;
    let rt_effects = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: kerm_chat_rt::RealtimeEvent::Domain {
                event_name: "posted".to_owned(),
                channel: None,
                scope: kerm_chat_rt::EventScope::Posts,
                data: Some(serde_json::json!({ "channel_id": gen_id.to_string() })),
            },
        },
    );
    assert!(
        !rt_effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(_))))
    );

    state.focus = FocusPane::Messages;
    let end_effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::End, Modifiers::NONE)),
    );
    assert_eq!(state.newer_pagination, PaginationState::Exhausted);
    assert!(end_effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p))
            if p.channel_id == gen_id && p.cursor == kerm_chat_api::PostPageCursor::Latest
    )));
    Ok(())
}

#[test]
fn detached_around_window_prefetches_newer_and_handles_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    seed_detached_around_window(&mut state, gen_id)?;
    state.focus = FocusPane::Messages;
    state.stream.scroll_from_bottom.set(0);

    let down_effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::PageDown, Modifiers::NONE)),
    );
    let newer_req = down_effects
        .iter()
        .find_map(|e| match e {
            Effect::Query(QueryEffect::LoadNewerPosts(p))
                if p.channel_id == gen_id && p.after == Uuid::from_u128(852) =>
            {
                Some(p.request_id)
            }
            _ => None,
        })
        .ok_or("expected LoadNewerPosts effect")?;
    assert_eq!(state.newer_pagination, PaginationState::Loading);

    reduce(
        &mut state,
        Action::Post(PostAction::NewerFailed {
            channel_id: gen_id,
            request_id: newer_req + 5,
            message: "stale".to_owned(),
        }),
    );
    assert_eq!(state.newer_pagination, PaginationState::Loading);
    reduce(
        &mut state,
        Action::Post(PostAction::NewerFailed {
            channel_id: gen_id,
            request_id: newer_req,
            message: "network".to_owned(),
        }),
    );
    assert_eq!(state.newer_pagination, PaginationState::HasMore);
    Ok(())
}

#[test]
fn detached_around_window_merges_newer_without_premature_receipt()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    seed_detached_around_window(&mut state, gen_id)?;
    state.newer_pagination = PaginationState::Loading;
    let merge_req = state.next_newer_posts_request_id();
    let newer_page = make_post_list(gen_id, &[(854, 4_000), (853, 3_000)], None, false)?;
    let merged_effects = reduce(
        &mut state,
        Action::Post(PostAction::NewerLoaded {
            channel_id: gen_id,
            request_id: merge_req,
            posts: newer_page,
            users: Vec::new(),
        }),
    );
    assert_eq!(state.newer_pagination, PaginationState::Exhausted);
    assert_eq!(merged_effects, Vec::new());
    assert!(state.stream.pending_anchor.get().is_some());
    assert!(state.take_pending_read_receipt().is_none());
    let ids: Vec<Uuid> = state.stream.buffer.posts.iter().map(|p| p.id).collect();
    assert_eq!(
        ids,
        vec![
            Uuid::from_u128(851),
            Uuid::from_u128(852),
            Uuid::from_u128(853),
            Uuid::from_u128(854)
        ]
    );
    Ok(())
}

#[test]
fn end_from_detached_window_replaces_buffer_with_live_tail_and_fences_older()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    seed_detached_around_window(&mut state, gen_id)?;
    let prev_older_req = state.older_posts_request_id;
    state.focus = FocusPane::Messages;

    let end_effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::End, Modifiers::NONE)),
    );
    assert!(state.stream.buffer.posts.is_empty());
    assert_ne!(state.older_posts_request_id, prev_older_req);
    let latest_req = end_effects
        .iter()
        .find_map(|e| match e {
            Effect::Query(QueryEffect::LoadChannelPosts(p))
                if p.channel_id == gen_id && p.cursor == kerm_chat_api::PostPageCursor::Latest =>
            {
                Some(p.request_id)
            }
            _ => None,
        })
        .ok_or("expected LoadChannelPosts(Latest)")?;

    let live_tail = make_post_list(gen_id, &[(900, 9_000)], None, false)?;
    reduce(
        &mut state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id: gen_id,
            request_id: latest_req,
            posts: live_tail,
            users: Vec::new(),
            reset_scroll: true,
            is_around: false,
        }),
    );
    let ids: Vec<Uuid> = state.stream.buffer.posts.iter().map(|p| p.id).collect();
    assert_eq!(ids, vec![Uuid::from_u128(900)]);
    Ok(())
}

#[test]
fn realtime_posts_event_does_not_cancel_inflight_around_jump()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    let target_id = Uuid::from_u128(861);
    let target = PermalinkTarget {
        post_id: target_id,
        channel_id: dev_id,
        root_id: None,
        delete_at: 0,
    };
    let linker = make_permalink_post(862, gen_id, target)?;
    state.stream.selected_post_id = Some(linker.id);
    state.stream.buffer.posts = vec![linker];
    state.focus = FocusPane::Messages;

    let _ = press_g(&mut state);
    let jump_req = state.posts_request_id;
    let generation = state.workspace_generation;
    let rt_effects = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: kerm_chat_rt::RealtimeEvent::Domain {
                event_name: "posted".to_owned(),
                channel: None,
                scope: kerm_chat_rt::EventScope::Posts,
                data: Some(serde_json::json!({ "channel_id": dev_id.to_string() })),
            },
        },
    );
    assert!(
        !rt_effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(_))))
    );
    assert_eq!(state.posts_request_id, jump_req);
    assert_eq!(state.pending_jump_post_id, Some(target_id));
    Ok(())
}

#[test]
fn jump_from_thread_messages_to_root_post_closes_thread_and_focuses_messages()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root_target = make_thread_post(870, gen_id, None, "Root target", 1_000)?;
    let thread_root = make_thread_post(871, gen_id, None, "Thread root", 2_000)?;
    let linker_reply = make_permalink_post(
        872,
        gen_id,
        PermalinkTarget {
            post_id: root_target.id,
            channel_id: gen_id,
            root_id: None,
            delete_at: 0,
        },
    )?;
    state.stream.buffer.posts = vec![root_target.clone(), thread_root.clone()];
    let _ = state.open_thread(gen_id, thread_root);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts.push(linker_reply.clone());
        thread.stream.selected_post_id = Some(linker_reply.id);
    }
    state.focus = FocusPane::ThreadMessages;

    assert_eq!(press_g(&mut state), Vec::new());
    assert!(state.thread.is_none());
    assert_eq!(state.focus, FocusPane::Messages);
    assert_eq!(state.stream.selected_post_id, Some(root_target.id));
    Ok(())
}

#[test]
fn sending_message_while_detached_reloads_live_tail_and_shows_sent_post()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    seed_detached_around_window(&mut state, gen_id)?;
    state.focus = FocusPane::Composer;
    state.replace_composer_text("hello live");

    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(!state.is_detached_from_live_tail());
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p))
            if p.channel_id == gen_id && p.cursor == kerm_chat_api::PostPageCursor::Latest
    )));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage { channel_id, message, .. })
            if *channel_id == gen_id && message == "hello live"
    )));

    let sent = make_thread_post(880, gen_id, None, "hello live", 9_000)?;
    post_sent(&mut state, sent.clone());
    assert!(state.stream.buffer.posts.iter().any(|p| p.id == sent.id));
    Ok(())
}

#[test]
fn api_error_clears_pending_jump_and_re_enables_realtime_refresh()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    let target = PermalinkTarget {
        post_id: Uuid::from_u128(891),
        channel_id: dev_id,
        root_id: None,
        delete_at: 0,
    };
    let linker = make_permalink_post(892, gen_id, target)?;
    state.stream.selected_post_id = Some(linker.id);
    state.stream.buffer.posts = vec![linker];
    state.focus = FocusPane::Messages;

    let _ = press_g(&mut state);
    let jump_req = state.posts_request_id;
    let generation = state.workspace_generation;
    assert_eq!(state.pending_jump_post_id, Some(Uuid::from_u128(891)));

    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ApiError {
            generation,
            channel_id: Some(dev_id),
            request_id: Some(jump_req),
            message: "jump failed".to_owned(),
        }),
    );
    assert_eq!(state.pending_jump_post_id, None);

    let rt_effects = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: kerm_chat_rt::RealtimeEvent::Domain {
                event_name: "posted".to_owned(),
                channel: None,
                scope: kerm_chat_rt::EventScope::Posts,
                data: Some(serde_json::json!({ "channel_id": dev_id.to_string() })),
            },
        },
    );
    assert!(rt_effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p))
            if p.channel_id == dev_id && p.cursor == kerm_chat_api::PostPageCursor::Latest
    )));
    Ok(())
}

#[test]
fn around_jump_covering_live_tail_defers_read_receipt_until_scroll_to_bottom()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    let target_id = Uuid::from_u128(895);
    let target = PermalinkTarget {
        post_id: target_id,
        channel_id: dev_id,
        root_id: None,
        delete_at: 0,
    };
    let linker = make_permalink_post(896, gen_id, target)?;
    state.stream.selected_post_id = Some(linker.id);
    state.stream.buffer.posts = vec![linker];
    state.focus = FocusPane::Messages;

    let _ = press_g(&mut state);
    let jump_req = state.posts_request_id;
    let around_tail = make_post_list(dev_id, &[(897, 3_000), (895, 2_000)], None, false)?;
    let load_effects = load_around_page(&mut state, dev_id, jump_req, around_tail);
    assert!(state.stream.pending_scroll_to_selected.get());
    assert_eq!(load_effects, Vec::new());

    let end_effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::End, Modifiers::NONE)),
    );
    assert!(end_effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::MarkChannelViewed { channel_id, post_id, .. })
            if *channel_id == dev_id && *post_id == Uuid::from_u128(897)
    )));
    Ok(())
}

#[test]
fn around_jump_missing_target_shows_deleted_toast() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    let target = PermalinkTarget {
        post_id: Uuid::from_u128(898),
        channel_id: dev_id,
        root_id: None,
        delete_at: 0,
    };
    let linker = make_permalink_post(899, gen_id, target)?;
    state.stream.selected_post_id = Some(linker.id);
    state.stream.buffer.posts = vec![linker];
    state.focus = FocusPane::Messages;

    let _ = press_g(&mut state);
    let jump_req = state.posts_request_id;
    let without_target = make_post_list(dev_id, &[(897, 3_000)], None, false)?;
    load_around_page(&mut state, dev_id, jump_req, without_target);

    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );
    assert_eq!(state.stream.selected_post_id, None);
    Ok(())
}

fn make_copy_test_post(
    id: u128,
    channel_id: Uuid,
    message: &str,
    attachment_title: Option<&str>,
) -> Result<kerm_chat_api::models::post::Post, serde_json::Error> {
    let mut val = serde_json::json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(20),
        "message": message,
        "create_at": 1_700_000_000_000_u64 + u64::try_from(id).unwrap_or(0),
    });
    if let Some(title) = attachment_title {
        val["props"] = serde_json::json!({
            "attachments": [{ "title": title, "text": "Build green" }]
        });
    }
    serde_json::from_value(val)
}

#[test]
fn yank_copies_selected_post_in_messages_and_thread_with_attachment_fallback()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let plain = make_copy_test_post(910, gen_id, "Hello 🚀", None)?;
    let webhook = make_copy_test_post(911, gen_id, "   ", Some("Deploy #42"))?;
    let empty = make_copy_test_post(912, gen_id, "   ", None)?;

    state.stream.buffer.posts = vec![plain.clone(), webhook.clone(), empty.clone()];
    state.focus = FocusPane::Messages;
    let press_y = |s: &mut AppState| {
        reduce(
            s,
            Action::Key(KeyEvent::new(KeyCode::Char('y'), Modifiers::NONE)),
        )
    };

    state.stream.selected_post_id = Some(plain.id);
    assert_eq!(
        press_y(&mut state),
        vec![Effect::Media(MediaEffect::CopyToClipboard {
            text: "Hello 🚀".to_owned(),
            kind: super::params::CopyKind::Text,
        })]
    );

    state.stream.selected_post_id = Some(webhook.id);
    let summary = webhook.attachment_summary().unwrap_or_default();
    assert_ne!(summary, "");
    assert_eq!(
        press_y(&mut state),
        vec![Effect::Media(MediaEffect::CopyToClipboard {
            text: summary,
            kind: super::params::CopyKind::Text,
        })]
    );

    state.stream.selected_post_id = Some(empty.id);
    assert_eq!(press_y(&mut state), Vec::new());
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );

    let _ = state.open_thread(gen_id, plain.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.selected_post_id = Some(plain.id);
    }
    state.focus = FocusPane::ThreadMessages;
    assert_eq!(
        press_y(&mut state),
        vec![Effect::Media(MediaEffect::CopyToClipboard {
            text: "Hello 🚀".to_owned(),
            kind: super::params::CopyKind::Text,
        })]
    );
    Ok(())
}

#[test]
fn mouse_command_toggles_sets_autocompletes_and_rejects_invalid_args()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    state.focus = FocusPane::Composer;
    assert!(state.mouse_capture.is_enabled());

    let fx_toggle_off = type_and_enter(&mut state, "/mouse");
    assert!(!state.mouse_capture.is_enabled());
    assert!(fx_toggle_off.contains(&Effect::Session(SessionEffect::SetMouseCapture(false))));
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );

    let fx_toggle_on = type_and_enter(&mut state, "/mouse");
    assert!(state.mouse_capture.is_enabled());
    assert!(fx_toggle_on.contains(&Effect::Session(SessionEffect::SetMouseCapture(true))));

    let fx_off = type_and_enter(&mut state, "/mouse off");
    assert!(!state.mouse_capture.is_enabled());
    assert!(fx_off.contains(&Effect::Session(SessionEffect::SetMouseCapture(false))));

    let fx_on = type_and_enter(&mut state, "/mouse ON");
    assert!(state.mouse_capture.is_enabled());
    assert!(fx_on.contains(&Effect::Session(SessionEffect::SetMouseCapture(true))));

    let fx_bad = type_and_enter(&mut state, "/mouse maybe");
    assert!(state.mouse_capture.is_enabled());
    assert!(
        !fx_bad
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::SetMouseCapture(_))))
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );

    let ctx = crate::command::CompletionContext {
        channels: &[],
        dm_users: &[],
        categories: &[],
        workspaces: &[],
        themes: &[],
        keymaps: &[],
        server_commands: &[],
    };
    let completions = crate::command::complete_slash("/mouse ", &ctx);
    let labels: Vec<&str> = completions.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, vec!["on", "off"]);
    Ok(())
}

fn test_channel_with_totals(
    id: u128,
    display_name: &str,
    name: &str,
    total_msgs: u64,
) -> Result<Channel, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(id),
        "team_id": Uuid::from_u128(1),
        "type": "O",
        "display_name": display_name,
        "name": name,
        "total_msg_count": total_msgs,
        "total_msg_count_root": total_msgs
    }))
}

fn test_member(
    channel_id: Uuid,
    msg_count: u64,
    mentions: u64,
    muted: bool,
) -> Result<kerm_chat_api::models::channel::ChannelMember, serde_json::Error> {
    let props = if muted {
        serde_json::json!({ "mark_unread": "mention" })
    } else {
        serde_json::json!({})
    };
    serde_json::from_value(serde_json::json!({
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(1),
        "msg_count": msg_count,
        "msg_count_root": msg_count,
        "mention_count": mentions,
        "mention_count_root": mentions,
        "notify_props": props
    }))
}

#[test]
fn custom_categories_respect_order_channel_ids_and_persist_collapse_with_auto_expand()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::{SidebarRow, SidebarSectionTitle as T};
    let (mut state, ..) = seeded_chat_state()?;
    let ch_z = test_channel_with_totals(101, "Zeta", "zeta", 0)?;
    let ch_a = test_channel_with_totals(102, "Alpha", "alpha", 0)?;
    let ch_uncat = test_channel_with_totals(103, "Orphan", "orphan", 0)?;
    state.channels = vec![ch_z.clone(), ch_a.clone(), ch_uncat.clone()];
    state.categories = serde_json::from_value(serde_json::json!([
        {"id": "cat-team", "type": "custom", "display_name": "Team \x1b[31mCore\x1b[0m", "channel_ids": [ch_z.id, ch_a.id]},
        {"id": "cat-blank", "type": "custom", "display_name": "   ", "channel_ids": [ch_a.id]}
    ]))?;
    state.category_order = vec!["cat-team".to_owned()];
    state.rebuild_sidebar();

    let mut headers = Vec::new();
    let mut visible_ids = Vec::new();
    for row in &state.sidebar_rows {
        match row {
            SidebarRow::Header(h) => headers.push((h.id.as_str(), h.title.clone())),
            SidebarRow::Channel(e) => visible_ids.push(e.channel.id),
            _ => {}
        }
    }
    assert_eq!(
        headers,
        [
            ("cat:cat-team", T::Custom("TEAM CORE".to_owned())),
            ("cat:cat-blank", T::Custom("CAT-BLANK".to_owned())),
            ("channels", T::Channels),
        ]
    );
    assert_eq!(visible_ids, [ch_z.id, ch_a.id, ch_uncat.id]);

    assert!(state.toggle_sidebar_section("cat:cat-team").is_some());
    state.focus = FocusPane::Composer;
    let fx = type_and_enter(&mut state, "/join zeta");
    assert!(
        !state.is_section_collapsed("cat:cat-team") && state.active_channel_id == Some(ch_z.id)
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateCategory(p))
            if p.category.id == "cat-team" && !p.category.collapsed && p.rollback_collapsed == Some(true)
    )));
    Ok(())
}

fn setup_muted_channels_state() -> Result<(AppState, Uuid, Uuid), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let ch_active = test_channel_with_totals(201, "General", "general", 0)?;
    let ch_noisy = test_channel_with_totals(202, "Noisy", "noisy", 10)?;
    let ch_alerts = test_channel_with_totals(203, "Alerts", "alerts", 5)?;
    state
        .members
        .insert(ch_noisy.id, test_member(ch_noisy.id, 2, 0, true)?);
    state
        .members
        .insert(ch_alerts.id, test_member(ch_alerts.id, 2, 2, false)?);
    let (noisy_id, alerts_id) = (ch_noisy.id, ch_alerts.id);
    state.channels = vec![ch_active, ch_noisy, ch_alerts];
    state.categories = serde_json::from_value(serde_json::json!([
        {"id": "cat-muted", "type": "custom", "display_name": "Muted Cat", "channel_ids": [alerts_id], "muted": true}
    ]))?;
    state.rebuild_sidebar();
    Ok((state, noisy_id, alerts_id))
}

#[test]
fn muted_channels_group_collapsed_by_default_and_hide_muted_keeps_quick_switcher_access()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, noisy_id, alerts_id) = setup_muted_channels_state()?;

    let cat_muted_header = state.sidebar_rows.iter().find_map(|r| match r {
        crate::state::SidebarRow::Header(h) if h.id == "cat:cat-muted" => Some(h),
        _ => None,
    });
    assert!(matches!(
        cat_muted_header,
        Some(h) if h.muted && !h.collapsed && h.item_count == 1 && h.unread_count == 0 && h.unread_mentions == 2
    ));

    let muted_header = state.sidebar_rows.iter().find_map(|r| match r {
        crate::state::SidebarRow::Header(h) if h.id == "muted" => Some(h),
        _ => None,
    });
    assert!(matches!(
        muted_header,
        Some(h) if h.collapsed && h.item_count == 1 && h.unread_count == 0 && h.unread_mentions == 0
    ));

    let sel = state.select_channel_by_id(noisy_id);
    assert!(sel.selected && sel.expanded_category.is_none());
    let muted_ids: Vec<Uuid> = state
        .sidebar_rows
        .iter()
        .filter_map(|r| match r {
            crate::state::SidebarRow::Channel(e) if e.muted => Some(e.channel.id),
            _ => None,
        })
        .collect();
    assert_eq!(muted_ids, vec![alerts_id, noisy_id]);

    state.muted_visibility = crate::state::MutedVisibility::Hidden;
    state.rebuild_sidebar();
    assert!(
        !state
            .sidebar_rows
            .iter()
            .any(|r| matches!(r, crate::state::SidebarRow::Header(h) if h.id == "muted"))
    );
    assert!(
        kerm_chat_core::lookup::filtered_switcher_entries(&state.channel_entries, "noisy")
            .iter()
            .any(|e| e.channel.id == noisy_id)
    );
    state.focus = FocusPane::Composer;
    let fx = type_and_enter(&mut state, "/join noisy");
    assert_eq!(state.active_channel_id, Some(noisy_id));
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == noisy_id
    )));
    Ok(())
}

#[test]
fn toggling_muted_section_updates_visibility_without_emitting_save_collapsed_sections()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = setup_muted_channels_state()?;
    let muted_row = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::Header(h) if h.id == "muted"))
        .ok_or("missing muted header")?;
    state.focus = FocusPane::Sidebar;
    state.selected_row = muted_row;

    let fx_expand = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(
        state.muted_visibility,
        crate::state::MutedVisibility::Expanded
    );
    assert_eq!(fx_expand, Vec::new());

    let fx_collapse = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Left, Modifiers::NONE)),
    );
    assert_eq!(
        state.muted_visibility,
        crate::state::MutedVisibility::Collapsed
    );
    assert_eq!(fx_collapse, Vec::new());
    Ok(())
}

#[test]
fn uncategorized_dms_with_equal_timestamps_keep_deterministic_order()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let dm_z: Channel = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(401), "type": "D", "display_name": "Zoe", "name": "zoe", "last_post_at": 0
    }))?;
    let dm_a: Channel = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(402), "type": "D", "display_name": "Ada", "name": "ada", "last_post_at": 0
    }))?;
    state.channels = vec![dm_z.clone(), dm_a.clone()];
    state.categories.clear();
    state.category_order.clear();

    for _ in 0..8 {
        state.rebuild_sidebar();
        let dm_ids: Vec<Uuid> = state
            .sidebar_rows
            .iter()
            .filter_map(|r| match r {
                crate::state::SidebarRow::Channel(e) => Some(e.channel.id),
                _ => None,
            })
            .collect();
        assert_eq!(dm_ids, vec![dm_a.id, dm_z.id]);
    }
    Ok(())
}

#[test]
fn slash_mute_and_unmute_resolve_active_and_named_channels()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _) = seeded_chat_state()?;
    let me_id = state.me.as_ref().map(|m| m.id).ok_or("missing me")?;

    let fx = type_and_enter(&mut state, "/mute");
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateChannelNotifyProps(p))
            if p.request.channel_id == gen_id
                && p.request.user_id == me_id
                && p.request.mark_unread == Some(kerm_chat_api::ChannelMarkUnread::Mention)
    )));

    let muted_member: kerm_chat_api::models::channel::ChannelMember =
        serde_json::from_value(serde_json::json!({
            "channel_id": dev_id,
            "user_id": me_id,
            "notify_props": { "mark_unread": "mention" }
        }))?;
    state.members.insert(dev_id, muted_member);
    state.rebuild_sidebar();

    let fx = type_and_enter(&mut state, "/unmute devops");
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateChannelNotifyProps(p))
            if p.request.channel_id == dev_id
                && p.request.mark_unread == Some(kerm_chat_api::ChannelMarkUnread::All)
    )));
    Ok(())
}

fn test_draft_json(
    id: u128,
    user_id: Uuid,
    channel_id: Uuid,
    root_id: &str,
    message: &str,
) -> serde_json::Value {
    serde_json::json!({
        "id": Uuid::from_u128(id), "user_id": user_id, "channel_id": channel_id,
        "root_id": root_id, "message": message, "create_at": 100, "update_at": 200,
        "delete_at": 0, "scheduled_at": null, "props": [], "file_ids": []
    })
}

fn select_draft_in_drafts_view(
    state: &mut AppState,
    channel_id: Uuid,
    root_id: Option<Uuid>,
) -> Option<()> {
    let idx = state
        .sorted_draft_entries()
        .iter()
        .position(|d| d.channel_id == channel_id && d.root_id == root_id)?;
    state.main_view = crate::state::MainView::Drafts;
    state.drafts_view.tab = crate::state::DraftsTab::Drafts;
    state.drafts_view.selected_index = idx;
    state.focus = FocusPane::DraftsList;
    Some(())
}

#[test]
fn workspace_drafts_restore_on_open_and_ignore_scheduled_or_deleted()
-> Result<(), Box<dyn std::error::Error>> {
    let ch_a = test_channel_with_totals(501, "General", "general", 1)?;
    let ch_b = test_channel_with_totals(502, "Random", "random", 1)?;
    let root_id = Uuid::from_u128(510);
    let server: Server = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme", "team_id": Uuid::from_u128(2)
    }))?;
    let mut snapshot = empty_workspace_snapshot(vec![server], 0)?;
    let me_id = snapshot.me.id;
    snapshot.channels = vec![ch_a.clone(), ch_b.clone()];
    let mut sched = test_draft_json(522, me_id, ch_b.id, "", "scheduled msg");
    sched["scheduled_at"] = serde_json::json!(999_999);
    let mut deleted = test_draft_json(523, me_id, ch_b.id, "", "deleted draft");
    deleted["delete_at"] = serde_json::json!(123);
    snapshot.drafts = serde_json::from_value(serde_json::json!([
        test_draft_json(520, me_id, ch_a.id, "", "hello general draft"),
        test_draft_json(
            521,
            me_id,
            ch_b.id,
            &root_id.to_string(),
            "thread reply draft"
        ),
        sched,
        deleted,
    ]))?;

    let mut state = AppState::new(ThemePreset::Kerm);
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation,
            snapshot: Box::new(snapshot),
        }),
    );

    assert_eq!(state.drafts.len(), 2);
    assert_eq!(state.active_channel_id, Some(ch_a.id));
    assert_eq!(state.composer.lines().join("\n"), "hello general draft");
    assert!(state.has_channel_draft(ch_a.id));
    assert!(!state.has_channel_draft(ch_b.id));

    let root_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": root_id, "channel_id": ch_b.id, "user_id": me_id, "message": "root", "create_at": 100_u64
    }))?;
    let _ = state.open_thread(ch_b.id, root_post);
    let reply = state
        .thread
        .as_deref()
        .map(|t| t.composer.lines().join("\n"));
    assert_eq!(reply.as_deref(), Some("thread reply draft"));
    Ok(())
}

#[test]
fn channel_drafts_autosave_and_clear_on_ctrl_u() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, _, dm_id) = seeded_chat_state()?;
    state.focus = FocusPane::Composer;
    state.replace_composer_text("unsent general note");

    let fx_switch = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::ALT)),
    );
    assert_eq!(state.active_channel_id, Some(dm_id));
    assert_eq!(state.composer.lines().join("\n"), "");
    assert_eq!(
        state.draft_message(gen_id, None),
        Some("unsent general note")
    );
    assert!(fx_switch.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpsertDraft(p))
            if p.channel_id == gen_id && p.root_id.is_none() && p.message == "unsent general note"
    )));

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, Modifiers::ALT)),
    );
    assert_eq!(state.composer.lines().join("\n"), "unsent general note");

    let fx_clear = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('u'), Modifiers::CONTROL)),
    );
    assert!(state.draft_message(gen_id, None).is_none());
    assert!(fx_clear.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::DeleteDraft(p))
            if p.channel_id == gen_id && p.root_id.is_none()
    )));
    Ok(())
}

#[test]
fn slash_mute_and_unmute_resolve_category_inherited_mute_and_unknown()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _, dev_id, _) = seeded_chat_state()?;
    let me_id = state.me.as_ref().map(|m| m.id).ok_or("missing me")?;
    let team_id = state
        .active_server()
        .map(Server::effective_team_id)
        .ok_or("missing server")?;
    state.categories = vec![serde_json::from_value(serde_json::json!({
        "id": "custom_1", "user_id": me_id, "team_id": team_id, "type": "custom",
        "display_name": "Projects", "channel_ids": [dev_id], "muted": false, "collapsed": true
    }))?];
    state.rebuild_sidebar();

    let fx = type_and_enter(&mut state, "/mute Projects");
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateCategory(p))
            if p.team_id == team_id && p.category.id == "custom_1" && p.category.muted && p.category.collapsed
    )));

    state.categories[0].muted = true;
    state.rebuild_sidebar();
    let fx = type_and_enter(&mut state, "/unmute devops");
    assert!(!fx.iter().any(|e| matches!(e, Effect::Post(_))));
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );

    let fx = type_and_enter(&mut state, "/mute does-not-exist");
    assert!(!fx.iter().any(|e| matches!(e, Effect::Post(_))));
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    Ok(())
}

#[test]
fn edit_mode_never_overwrites_or_deletes_saved_draft() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    state.upsert_local_draft(gen_id, None, "unsent general note".to_owned());
    state.replace_composer_text("unsent general note");
    let me_id = state.me.as_ref().ok_or("me")?.id;
    let own_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(601), "channel_id": gen_id, "user_id": me_id,
        "message": "existing post", "create_at": 100_u64
    }))?;
    state.stream.buffer.posts = vec![own_post];
    state.focus = FocusPane::Composer;

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('e'), Modifiers::CONTROL)),
    );
    let fx_switch = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::ALT)),
    );
    assert!(!fx_switch.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpsertDraft(_) | PostEffect::DeleteDraft(_))
    )));
    assert_eq!(
        state.draft_message(gen_id, None),
        Some("unsent general note")
    );
    Ok(())
}

#[test]
fn thread_drafts_autosave_on_close_restore_and_clear_on_send()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let me_id = state.me.as_ref().ok_or("me")?.id;
    let own_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(602), "channel_id": gen_id, "user_id": me_id,
        "message": "root post", "create_at": 100_u64
    }))?;
    let _ = state.open_thread(gen_id, own_post.clone());
    state.replace_thread_composer_text("wip thread reply");
    state.focus = FocusPane::ThreadMessages;

    let fx_close = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('t'), Modifiers::NONE)),
    );
    assert!(state.thread.is_none());
    assert_eq!(
        state.draft_message(gen_id, Some(own_post.id)),
        Some("wip thread reply")
    );
    assert!(fx_close.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpsertDraft(p))
            if p.channel_id == gen_id && p.root_id == Some(own_post.id)
    )));

    let _ = state.open_thread(gen_id, own_post.clone());
    assert_eq!(
        thread_composer_text(&state).as_deref(),
        Some("wip thread reply")
    );
    let fx_send = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(
        !fx_send
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::DeleteDraft(_))))
    );
    assert_eq!(
        state.draft_message(gen_id, Some(own_post.id)),
        Some("wip thread reply")
    );
    let reply = make_thread_post(603, gen_id, Some(own_post.id), "wip thread reply", 200)?;
    let fx_after = reply_sent(&mut state, reply);
    assert!(state.draft_message(gen_id, Some(own_post.id)).is_none());
    assert!(fx_after.iter().any(|e| matches!(
        e, Effect::Post(PostEffect::DeleteDraft(p)) if p.channel_id == gen_id && p.root_id == Some(own_post.id)
    )));
    Ok(())
}

#[test]
fn sidebar_draft_enter_opens_and_d_deletes_and_clears_active_composer()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, rand_id, _) = seeded_chat_state()?;
    let root_id = Uuid::from_u128(620);
    state.upsert_local_draft(gen_id, None, "draft in general".to_owned());
    state.replace_composer_text("draft in general");
    state.upsert_local_draft(rand_id, Some(root_id), "draft in random thread".to_owned());

    select_draft_in_drafts_view(&mut state, rand_id, Some(root_id)).ok_or("thread draft row")?;
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(state.active_channel_id, Some(rand_id));
    assert_eq!(state.focus, FocusPane::ThreadComposer);
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.composer.lines().join("\n")),
        Some("draft in random thread".to_owned())
    );

    select_draft_in_drafts_view(&mut state, gen_id, None).ok_or("channel draft row")?;
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(state.active_channel_id, Some(gen_id));
    assert_eq!(state.focus, FocusPane::Composer);
    assert_eq!(state.composer.lines().join("\n"), "draft in general");

    select_draft_in_drafts_view(&mut state, gen_id, None).ok_or("channel draft row 2")?;
    let fx_del = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('d'), Modifiers::NONE)),
    );
    assert!(!state.has_channel_draft(gen_id));
    assert_eq!(state.composer.lines().join("\n"), "");
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );
    assert!(fx_del.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::DeleteDraft(p))
            if p.channel_id == gen_id && p.root_id.is_none()
    )));
    Ok(())
}

#[test]
fn exiting_or_submitting_channel_edit_restores_saved_draft()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    state.upsert_local_draft(gen_id, None, "keep my channel draft".to_owned());
    state.replace_composer_text("keep my channel draft");
    let me_id = state.me.as_ref().ok_or("me")?.id;
    let own_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(630), "channel_id": gen_id, "user_id": me_id,
        "message": "original post", "create_at": 100_u64
    }))?;
    state.stream.buffer.posts = vec![own_post.clone()];
    state.focus = FocusPane::Composer;

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('e'), Modifiers::CONTROL)),
    );
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines().join("\n"), "keep my channel draft");
    let fx_switch = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::ALT)),
    );
    assert!(
        !fx_switch
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::DeleteDraft(_))))
    );
    assert_eq!(
        state.draft_message(gen_id, None),
        Some("keep my channel draft")
    );

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, Modifiers::ALT)),
    );
    state.stream.buffer.posts = vec![own_post];
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('e'), Modifiers::CONTROL)),
    );
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines().join("\n"), "keep my channel draft");
    Ok(())
}

#[test]
fn exiting_thread_edit_restores_saved_thread_draft() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let me_id = state.me.as_ref().ok_or("me")?.id;
    let own_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(631), "channel_id": gen_id, "user_id": me_id,
        "message": "original root", "create_at": 100_u64
    }))?;
    state.upsert_local_draft(gen_id, Some(own_post.id), "keep thread draft".to_owned());
    let _ = state.open_thread(gen_id, own_post.clone());
    state.focus = FocusPane::ThreadMessages;
    if let Some(t) = state.thread.as_deref_mut() {
        t.stream.selected_post_id = Some(own_post.id);
    }

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('e'), Modifiers::NONE)),
    );
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.composer.lines().join("\n")),
        Some("keep thread draft".to_owned())
    );
    state.focus = FocusPane::ThreadMessages;
    let fx_close = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('t'), Modifiers::NONE)),
    );
    assert!(
        !fx_close
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::DeleteDraft(_))))
    );
    assert_eq!(
        state.draft_message(gen_id, Some(own_post.id)),
        Some("keep thread draft")
    );
    Ok(())
}

#[test]
fn consecutive_sidebar_draft_deletions_stay_in_drafts_section_until_empty()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, rand_id, dm_id) = seeded_chat_state()?;
    state.upsert_local_draft(gen_id, None, "draft one".to_owned());
    state.upsert_local_draft(rand_id, None, "draft two".to_owned());
    state.upsert_local_draft(dm_id, None, "draft three".to_owned());

    state.main_view = crate::state::MainView::Drafts;
    state.drafts_view.tab = crate::state::DraftsTab::Drafts;
    state.drafts_view.selected_index = 0;
    state.focus = FocusPane::DraftsList;

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('d'), Modifiers::NONE)),
    );
    assert_eq!(state.drafts.len(), 2);
    assert!(state.selected_drafts_view_draft().is_some());

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('d'), Modifiers::NONE)),
    );
    assert_eq!(state.drafts.len(), 1);
    assert!(state.selected_drafts_view_draft().is_some());

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('d'), Modifiers::NONE)),
    );
    assert!(state.drafts.is_empty());
    assert!(state.selected_drafts_view_draft().is_none());
    Ok(())
}

#[test]
fn workspace_switch_and_clear_command_flush_open_drafts() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let second_ws: Server = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(90), "name": "beta", "display_name": "Beta", "team_id": Uuid::from_u128(91)
    }))?;
    state.servers.push(second_ws);
    let me_id = state.me.as_ref().ok_or("me")?.id;
    let root: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(640), "channel_id": gen_id, "user_id": me_id,
        "message": "root", "create_at": 100_u64
    }))?;

    assert_clear_flushes_open_thread_draft(&mut state, &root, gen_id);

    // Workspace switch flushes both channel and thread drafts with pre-switch generation.
    let pre_gen = state.workspace_generation;
    let _ = state.open_thread(gen_id, root.clone());
    state.replace_thread_composer_text("thread draft before ws");
    state.replace_composer_text("channel draft before ws");
    let switch = super::workspace::switch_to_workspace(
        &mut state,
        kerm_chat_api::Subdomain::parse("beta")?,
        "Beta",
    );
    assert!(
        !switch
            .iter()
            .any(|effect| matches!(effect, Effect::Post(_)))
    );
    assert_eq!(state.workspace_generation, pre_gen);
    state.replace_composer_text("channel draft edited while loading");
    state.replace_thread_composer_text("thread draft edited while loading");
    let fx_ws = complete_workspace_switch(&mut state, workspace_switch_request(&switch)?)?;
    assert!(state.composer.lines().iter().all(String::is_empty));
    assert!(fx_ws.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpsertDraft(p))
            if p.generation == pre_gen
                && p.channel_id == gen_id
                && p.root_id.is_none()
                && p.message == "channel draft edited while loading"
    )));
    assert!(fx_ws.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpsertDraft(p))
            if p.generation == pre_gen
                && p.channel_id == gen_id
                && p.root_id == Some(root.id)
                && p.message == "thread draft edited while loading"
    )));
    Ok(())
}

fn assert_clear_flushes_open_thread_draft(
    state: &mut AppState,
    root: &kerm_chat_api::models::post::Post,
    gen_id: Uuid,
) {
    // /clear flushes open thread draft before reset_active_channel_state().
    let _ = state.open_thread(gen_id, root.clone());
    state.replace_thread_composer_text("thread draft before clear");
    state.focus = FocusPane::Composer;
    let fx_clear = type_and_enter(state, "/clear");
    assert!(fx_clear.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpsertDraft(p))
            if p.channel_id == gen_id
                && p.root_id == Some(root.id)
                && p.message == "thread draft before clear"
    )));
}

#[test]
fn ctrl_c_and_quit_command_flush_active_drafts() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let me_id = state.me.as_ref().ok_or("me")?.id;
    let root: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(650), "channel_id": gen_id, "user_id": me_id,
        "message": "root", "create_at": 100_u64
    }))?;

    let _ = state.open_thread(gen_id, root.clone());
    state.replace_thread_composer_text("unsaved thread on ctrl+c");
    state.replace_composer_text("unsaved channel on ctrl+c");
    let fx_ctrl_c = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('c'), Modifiers::CONTROL)),
    );
    assert!(state.should_quit);
    assert!(fx_ctrl_c.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpsertDraft(p))
            if p.channel_id == gen_id && p.root_id.is_none() && p.message == "unsaved channel on ctrl+c"
    )));
    assert!(fx_ctrl_c.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpsertDraft(p))
            if p.channel_id == gen_id && p.root_id == Some(root.id) && p.message == "unsaved thread on ctrl+c"
    )));

    state.should_quit = false;
    state.clear_composer();
    state.replace_thread_composer_text("unsaved thread on /quit");
    state.focus = FocusPane::Composer;
    let fx_quit = type_and_enter(&mut state, "/quit");
    assert!(state.should_quit);
    assert!(fx_quit.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpsertDraft(p))
            if p.channel_id == gen_id && p.root_id == Some(root.id) && p.message == "unsaved thread on /quit"
    )));
    Ok(())
}

#[test]
fn entering_channel_edit_flushes_unsaved_text_and_restores_on_exit()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let me_id = state.me.as_ref().ok_or("me")?.id;
    let own_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(651), "channel_id": gen_id, "user_id": me_id,
        "message": "own post", "create_at": 100_u64
    }))?;
    state.stream.buffer.posts = vec![own_post];
    state.focus = FocusPane::Composer;
    state.replace_composer_text("brand new unsaved channel text");

    let fx_enter = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('e'), Modifiers::CONTROL)),
    );
    assert!(fx_enter.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpsertDraft(p))
            if p.channel_id == gen_id && p.root_id.is_none() && p.message == "brand new unsaved channel text"
    )));
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(
        state.composer.lines().join("\n"),
        "brand new unsaved channel text"
    );
    Ok(())
}

#[test]
fn entering_thread_edit_flushes_unsaved_reply_and_restores_on_exit()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let me_id = state.me.as_ref().ok_or("me")?.id;
    let own_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(652), "channel_id": gen_id, "user_id": me_id,
        "message": "own root", "create_at": 100_u64
    }))?;
    let _ = state.open_thread(gen_id, own_post.clone());
    state.replace_thread_composer_text("brand new unsaved thread reply");
    state.focus = FocusPane::ThreadMessages;
    state
        .thread
        .as_deref_mut()
        .ok_or("thread")?
        .stream
        .selected_post_id = Some(own_post.id);

    let fx_thread = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('e'), Modifiers::NONE)),
    );
    assert!(fx_thread.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpsertDraft(p))
            if p.channel_id == gen_id && p.root_id == Some(own_post.id) && p.message == "brand new unsaved thread reply"
    )));
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    let restored = state
        .thread
        .as_deref()
        .map(|t| t.composer.lines().join("\n"));
    assert_eq!(restored.as_deref(), Some("brand new unsaved thread reply"));
    Ok(())
}

#[test]
fn opening_draft_for_unavailable_channel_shows_error_without_mutating_active_channel()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let missing_ch = Uuid::from_u128(9999);
    state.upsert_local_draft(missing_ch, None, "orphan draft".to_owned());

    select_draft_in_drafts_view(&mut state, missing_ch, None).ok_or("orphan draft row")?;
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );

    assert_eq!(fx, Vec::new());
    assert_eq!(state.active_channel_id, Some(gen_id));
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    Ok(())
}

#[test]
fn slash_mute_and_unmute_autocomplete_suggests_channels_and_custom_categories()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _) = seeded_chat_state()?;
    state.categories = serde_json::from_value(serde_json::json!([
        {"id": "favs", "type": "favorites", "display_name": "Favorites", "channel_ids": [gen_id]},
        {"id": "custom_1", "type": "custom", "display_name": "Projects", "channel_ids": [dev_id]}
    ]))?;
    state.rebuild_sidebar();

    state.replace_composer_text("/mute ");
    let all = state.slash_completions_for(&state.composer);
    let labels: Vec<&str> = all.iter().map(|c| c.label.as_str()).collect();
    assert!(labels.contains(&"general"));
    assert!(labels.contains(&"devops"));
    assert!(labels.contains(&"Projects"));
    assert!(!labels.contains(&"Favorites"));

    state.replace_composer_text("/unmute pr");
    let matched = state.slash_completions_for(&state.composer);
    assert_eq!(
        matched.first().map(|c| c.insert.as_str()),
        Some("/unmute Projects")
    );
    Ok(())
}

#[test]
fn sidebar_m_keybinding_toggles_channel_and_custom_category_and_ignores_other_rows()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _) = seeded_chat_state()?;
    let me_id = state.me.as_ref().map(|m| m.id).ok_or("missing me")?;
    state.categories = serde_json::from_value(serde_json::json!([
        {"id": "favs", "type": "favorites", "display_name": "Favorites", "channel_ids": [gen_id]},
        {"id": "custom_1", "type": "custom", "display_name": "Projects", "channel_ids": [dev_id], "muted": false, "collapsed": false}
    ]))?;
    state.rebuild_sidebar();
    state.focus = FocusPane::Sidebar;

    // Select channel row -> m emits mute
    let gen_row = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::Channel(e) if e.channel.id == gen_id))
        .ok_or("missing gen row")?;
    state.selected_row = gen_row;
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('m'), Modifiers::NONE)),
    );
    let exp = kerm_chat_api::UpdateChannelNotifyPropsRequest::for_mute(gen_id, me_id, true);
    assert!(fx.iter().any(
        |e| matches!(e, Effect::Post(PostEffect::UpdateChannelNotifyProps(p)) if p.request == exp)
    ));

    // Select custom category header -> m emits category mute
    let cat_row = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::Header(h) if h.id == "cat:custom_1"))
        .ok_or("missing custom category row")?;
    state.selected_row = cat_row;
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('m'), Modifiers::NONE)),
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateCategory(p))
            if p.category.id == "custom_1" && p.category.muted
    )));

    // Select FAVORITES header -> m is no-op
    let fav_row = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::Header(h) if h.id == "favorites"))
        .ok_or("missing favorites header")?;
    state.selected_row = fav_row;
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('m'), Modifiers::NONE)),
    );
    assert_eq!(fx, Vec::new());
    Ok(())
}

#[test]
fn channel_mute_updated_rebuilds_sidebar_and_fences_stale_generation()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::models::channel::ChannelMember;

    let (mut state, gen_id, _, _) = seeded_chat_state()?;
    let active_gen = state.workspace_generation;
    let apply = |state: &mut AppState, generation: u64, muted: bool| {
        let user_id = state.me.as_ref().map_or_else(Uuid::nil, |m| m.id);
        reduce(
            state,
            Action::Workspace(WorkspaceAction::ChannelNotifyPropsUpdated {
                generation,
                request: kerm_chat_api::UpdateChannelNotifyPropsRequest::for_mute(
                    gen_id, user_id, muted,
                ),
                origin: crate::action::params::ChannelNotifyOrigin::MuteToggle,
            }),
        );
    };

    apply(&mut state, active_gen + 99, true);
    assert!(
        !state
            .members
            .get(&gen_id)
            .is_some_and(ChannelMember::is_muted)
    );

    apply(&mut state, active_gen, true);
    assert!(
        state
            .members
            .get(&gen_id)
            .is_some_and(ChannelMember::is_muted)
    );
    assert_eq!(state.active_channel_id, Some(gen_id));
    assert!(
        state
            .sidebar_rows
            .iter()
            .any(|r| matches!(r, crate::state::SidebarRow::Header(h) if h.id == "muted"))
    );

    apply(&mut state, active_gen, false);
    assert!(
        !state
            .members
            .get(&gen_id)
            .is_some_and(ChannelMember::is_muted)
    );
    Ok(())
}

#[test]
fn category_mute_updated_rebuilds_sidebar_and_fences_stale_generation()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::models::channel::ChannelCategory;

    let (mut state, _, dev_id, _) = seeded_chat_state()?;
    state.categories = serde_json::from_value(serde_json::json!([
        {"id": "custom_1", "type": "custom", "display_name": "Projects", "channel_ids": [dev_id], "muted": false, "collapsed": false}
    ]))?;
    state.rebuild_sidebar();
    let active_gen = state.workspace_generation;

    let updated_cat: ChannelCategory = serde_json::from_value(serde_json::json!({
        "id": "custom_1", "type": "custom", "display_name": "Projects",
        "channel_ids": [dev_id], "muted": true, "collapsed": false
    }))?;
    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryUpdated {
            generation: active_gen + 99,
            category: updated_cat.clone(),
            origin: super::params::CategoryUpdateOrigin::Mute,
        }),
    );
    assert!(!state.categories[0].muted);

    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryUpdated {
            generation: active_gen,
            category: updated_cat,
            origin: super::params::CategoryUpdateOrigin::Mute,
        }),
    );
    assert!(state.categories[0].muted);
    assert!(
        state
            .channel_entries
            .iter()
            .any(|e| e.channel.id == dev_id && e.muted)
    );
    Ok(())
}

#[test]
fn muting_custom_category_keeps_header_visible_and_m_unmutes_it()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::models::channel::ChannelCategory;

    let (mut state, _, dev_id, _) = seeded_chat_state()?;
    state.categories = serde_json::from_value(serde_json::json!([
        {"id": "custom_1", "type": "custom", "display_name": "Projects", "channel_ids": [dev_id], "muted": false, "collapsed": false}
    ]))?;
    state.rebuild_sidebar();
    let active_gen = state.workspace_generation;

    let muted_cat: ChannelCategory = serde_json::from_value(serde_json::json!({
        "id": "custom_1", "type": "custom", "display_name": "Projects",
        "channel_ids": [dev_id], "muted": true, "collapsed": false
    }))?;
    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryUpdated {
            generation: active_gen,
            category: muted_cat,
            origin: super::params::CategoryUpdateOrigin::Mute,
        }),
    );

    let header_idx = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::Header(h) if h.id == "cat:custom_1" && h.muted))
        .ok_or("muted custom category header vanished from sidebar")?;
    assert!(
        !state
            .sidebar_rows
            .iter()
            .any(|r| matches!(r, crate::state::SidebarRow::Header(h) if h.id == "muted"))
    );

    state.focus = FocusPane::Sidebar;
    state.selected_row = header_idx;
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('m'), Modifiers::NONE)),
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateCategory(p))
            if p.category.id == "custom_1"
                && !p.category.muted
                && p.rollback_collapsed.is_none()
                && p.origin == super::params::CategoryUpdateOrigin::Mute
    )));
    Ok(())
}

#[test]
fn server_collapsed_category_renders_collapsed_and_rolls_back_on_put_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _) = seeded_chat_state()?;
    seed_channels_category(&mut state, "cat_ch", &[gen_id, dev_id], true)?;
    assert!(state.is_section_collapsed("channels"));
    let has_gen = |s: &AppState| {
        s.sidebar_rows
            .iter()
            .any(|r| matches!(r, crate::state::SidebarRow::Channel(c) if c.channel.id == gen_id))
    };
    assert!(!has_gen(&state));

    let header_idx = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::Header(h) if h.id == "channels" && h.collapsed))
        .ok_or("missing collapsed channels header")?;
    state.focus = FocusPane::Sidebar;
    state.selected_row = header_idx;

    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char(' '), Modifiers::NONE)),
    );
    assert!(!state.categories[0].collapsed && has_gen(&state));
    assert!(matches!(
        fx.as_slice(),
        [Effect::Post(PostEffect::UpdateCategory(p))]
            if p.category.id == "cat_ch" && !p.category.collapsed && p.rollback_collapsed == Some(true)
    ));

    let active_gen = state.workspace_generation;
    let fail = |generation| {
        Action::Workspace(WorkspaceAction::CategoryUpdateFailed {
            generation,
            category_id: "cat_ch".to_owned(),
            rollback_collapsed: Some(true),
            rollback_display_name: None,
            rollback_sorting: None,
            message: "network error".to_owned(),
        })
    };
    reduce(&mut state, fail(active_gen + 99));
    assert!(!state.categories[0].collapsed);
    reduce(&mut state, fail(active_gen));
    assert!(state.categories[0].collapsed && !has_gen(&state));
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    Ok(())
}

#[test]
fn category_update_failure_does_not_clobber_concurrent_field()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _, dev_id, _) = seeded_chat_state()?;
    state.categories = serde_json::from_value(serde_json::json!([
        {"id": "custom_1", "type": "custom", "display_name": "Projects", "channel_ids": [dev_id], "muted": true, "collapsed": true}
    ]))?;
    state.rebuild_sidebar();
    let generation = state.workspace_generation;

    // A failed Mute (rollback_collapsed: None) must not clobber collapsed or muted.
    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryUpdateFailed {
            generation,
            category_id: "custom_1".to_owned(),
            rollback_collapsed: None,
            rollback_display_name: None,
            rollback_sorting: None,
            message: "mute failed".to_owned(),
        }),
    );
    assert!(state.categories[0].collapsed && state.categories[0].muted);

    // A failed Collapse (rollback_collapsed: Some(false)) restores collapsed without clobbering muted.
    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryUpdateFailed {
            generation,
            category_id: "custom_1".to_owned(),
            rollback_collapsed: Some(false),
            rollback_display_name: None,
            rollback_sorting: None,
            message: "collapse failed".to_owned(),
        }),
    );
    assert!(!state.categories[0].collapsed && state.categories[0].muted);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    Ok(())
}

#[test]
fn slash_mute_prefers_exact_unicode_category_over_prefix_matching_channel()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let ch_ops: Channel = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(501),
        "team_id": Uuid::from_u128(1),
        "type": "O",
        "display_name": "Équipe Ops",
        "name": "équipe-ops"
    }))?;
    state.channels.push(ch_ops.clone());
    state.categories = vec![serde_json::from_value(serde_json::json!({
        "id": "cat_equipe",
        "type": "custom",
        "display_name": "Équipe",
        "channel_ids": [ch_ops.id],
        "muted": false,
        "collapsed": false
    }))?];
    state.rebuild_sidebar();

    let fx = type_and_enter(&mut state, "/mute équipe");
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateCategory(p))
            if p.category.id == "cat_equipe" && p.category.muted
    )));
    Ok(())
}

fn seed_channel_unread(
    state: &mut AppState,
    channel_id: Uuid,
    total_msgs: u64,
    read_msgs: u64,
    last_viewed_at: u64,
) -> Result<(), serde_json::Error> {
    if let Some(ch) = state.channels.iter_mut().find(|c| c.id == channel_id) {
        ch.total_msg_count = total_msgs;
        ch.total_msg_count_root = total_msgs;
    }
    let user_id = state.me.as_ref().map_or(Uuid::nil(), |m| m.id);
    let member: kerm_chat_api::models::channel::ChannelMember =
        serde_json::from_value(serde_json::json!({
            "channel_id": channel_id,
            "user_id": user_id,
            "last_viewed_at": last_viewed_at,
            "msg_count": read_msgs,
            "msg_count_root": read_msgs,
        }))?;
    state.members.insert(channel_id, member);
    state.rebuild_sidebar();
    Ok(())
}

#[test]
fn opening_unread_channel_captures_divider_and_survives_channels_refresh()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    let watermark = 1_765_026_000_000_u64;
    seed_channel_unread(&mut state, dev_id, 10, 7, watermark)?;

    let _effects = type_and_enter(&mut state, "/join devops");
    assert_eq!(state.active_channel_id, Some(dev_id));
    assert_eq!(state.unread_divider_at, Some(watermark));

    let refreshed_member: kerm_chat_api::models::channel::ChannelMember =
        serde_json::from_value(serde_json::json!({
            "channel_id": dev_id,
            "user_id": state.me.as_ref().map_or(Uuid::nil(), |m| m.id),
            "last_viewed_at": watermark + 60_000,
            "msg_count": 10,
            "msg_count_root": 10,
        }))?;
    let snapshot = kerm_chat_core::loader::ChannelsRefreshSnapshot {
        channels: state.channels.clone(),
        members: vec![refreshed_member],
        categories: state.categories.clone(),
        category_order: state.category_order.clone(),
        unread_threads_totals: kerm_chat_core::loader::UnreadThreadsTotals::default(),
        users: Vec::new(),
        statuses: std::collections::HashMap::new(),
    };
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ChannelsRefreshed {
            generation,
            snapshot: Box::new(snapshot),
        }),
    );
    assert_eq!(
        state.unread_divider_at,
        Some(watermark),
        "unread divider must persist across ChannelsRefreshed during the visit"
    );
    Ok(())
}

#[test]
fn opening_read_or_never_viewed_channel_omits_unread_divider()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    seed_channel_unread(&mut state, dev_id, 10, 10, 1_765_026_000_000)?;
    let _ = type_and_enter(&mut state, "/join devops");
    assert_eq!(state.unread_divider_at, None);

    seed_channel_unread(&mut state, gen_id, 10, 5, 0)?;
    let _ = type_and_enter(&mut state, "/join general");
    assert_eq!(state.unread_divider_at, None);
    Ok(())
}

#[test]
fn unread_divider_clears_on_send_clear_and_channel_switch() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    let watermark = 1_765_026_000_000_u64;
    seed_channel_unread(&mut state, dev_id, 10, 7, watermark)?;

    // Sending a message clears the divider and invalidates the render cache.
    let _ = type_and_enter(&mut state, "/join devops");
    assert_eq!(state.unread_divider_at, Some(watermark));
    let rev_before = state.stream.posts_revision;
    let fx = type_and_enter(&mut state, "caught up!");
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::SendMessage { .. })))
    );
    assert_eq!(state.unread_divider_at, None);
    assert_ne!(state.stream.posts_revision, rev_before);

    // /clear clears the divider.
    let _ = type_and_enter(&mut state, "/join devops");
    assert_eq!(state.unread_divider_at, Some(watermark));
    let _ = type_and_enter(&mut state, "/clear");
    assert_eq!(state.unread_divider_at, None);

    // Switching to another read channel clears the divider.
    let _ = type_and_enter(&mut state, "/join devops");
    assert_eq!(state.unread_divider_at, Some(watermark));
    seed_channel_unread(&mut state, gen_id, 5, 5, watermark)?;
    let _ = type_and_enter(&mut state, "/join general");
    assert_eq!(state.unread_divider_at, None);
    Ok(())
}

#[test]
fn text_only_thread_reply_blocks_duplicate_send_and_retries_after_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(910, gen_id, None, "root topic", 1_000)?;
    state.upsert_local_draft(gen_id, Some(root.id), "plain reply".to_owned());
    let _ = state.open_thread(gen_id, root.clone());
    let press_enter = |s: &mut AppState| {
        reduce(
            s,
            Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
        )
    };

    let first = press_enter(&mut state);
    assert!(matches!(
        first.as_slice(),
        [Effect::Post(PostEffect::SendThreadReply(p))]
            if p.channel_id == gen_id && p.root_post_id == root.id && p.message == "plain reply"
    ));
    assert_eq!(press_enter(&mut state), Vec::new());

    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::Thread(ThreadAction::ReplyFailed {
            generation,
            channel_id: gen_id,
            root_post_id: root.id,
            message: "server rejected".to_owned(),
        }),
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    assert_eq!(
        state.draft_message(gen_id, Some(root.id)),
        Some("plain reply")
    );

    let retry = press_enter(&mut state);
    assert!(matches!(
        retry.as_slice(),
        [Effect::Post(PostEffect::SendThreadReply(p))] if p.message == "plain reply"
    ));
    let sent = make_thread_post(911, gen_id, Some(root.id), "plain reply", 2_000)?;
    let fx = reply_sent(&mut state, sent);
    assert!(fx.iter().any(|e| matches!(
        e, Effect::Post(PostEffect::DeleteDraft(p)) if p.channel_id == gen_id && p.root_id == Some(root.id)
    )));
    assert_eq!(state.draft_message(gen_id, Some(root.id)), None);
    assert_eq!(thread_composer_text(&state).as_deref(), Some(""));
    Ok(())
}

#[test]
fn stale_generation_post_sent_and_reply_failed_do_not_mutate_active_workspace()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(920, gen_id, None, "root", 1_000)?;
    state.upsert_local_draft(gen_id, None, "keep channel draft".to_owned());
    state.upsert_local_draft(gen_id, Some(root.id), "keep thread draft".to_owned());
    let _ = state.open_thread(gen_id, root.clone());
    let stale_gen = state.workspace_generation.wrapping_add(99);

    let stale_post = make_thread_post(921, gen_id, None, "stale", 2_000)?;
    let fx = reduce(
        &mut state,
        Action::Post(PostAction::Sent {
            generation: stale_gen,
            sent: Box::new(SentPost {
                post: stale_post,
                draft_policy: DraftClearPolicy::IfUnchanged(Some("keep channel draft".to_owned())),
            }),
        }),
    );
    assert_eq!(fx, Vec::new());
    assert_eq!(
        state.draft_message(gen_id, None),
        Some("keep channel draft")
    );

    reduce(
        &mut state,
        Action::Thread(ThreadAction::ReplyFailed {
            generation: stale_gen,
            channel_id: gen_id,
            root_post_id: root.id,
            message: "stale failure".to_owned(),
        }),
    );
    assert!(state.banner.is_none());
    assert_eq!(
        state.draft_message(gen_id, Some(root.id)),
        Some("keep thread draft")
    );
    Ok(())
}

#[test]
fn in_flight_and_failed_channel_send_preserves_draft_across_flush_and_switch()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, _, dm_id) = seeded_chat_state()?;
    state.upsert_local_draft(gen_id, None, "channel draft".to_owned());
    state.replace_composer_text("channel draft");

    // Submit channel message: while in flight, flushing drafts must not delete it.
    let send_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(
        send_fx
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::SendMessage { .. })))
    );
    let flush_in_flight = super::flush_active_drafts(&mut state);
    assert!(
        !flush_in_flight
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::DeleteDraft(_))))
    );
    assert_eq!(state.draft_message(gen_id, None), Some("channel draft"));

    // After send fails, switching channels must still preserve the saved draft.
    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ApiError {
            generation,
            channel_id: Some(gen_id),
            request_id: None,
            message: "rejected".to_owned(),
        }),
    );
    let switch_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::ALT)),
    );
    assert!(
        !switch_fx
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::DeleteDraft(_))))
    );
    assert_eq!(state.draft_message(gen_id, None), Some("channel draft"));
    assert_eq!(state.active_channel_id, Some(dm_id));
    Ok(())
}

#[test]
fn slash_msg_sent_preserves_target_dm_draft() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _, _, dm_id) = seeded_chat_state()?;
    state.upsert_local_draft(dm_id, None, "hi".to_owned());

    let fx = type_and_enter(&mut state, "/msg @alice hi");
    let policy = fx
        .iter()
        .find_map(|e| match e {
            Effect::Post(PostEffect::SendMessage {
                channel_id,
                draft_policy,
                ..
            }) if *channel_id == dm_id => Some(draft_policy.clone()),
            _ => None,
        })
        .ok_or("missing /msg SendMessage effect")?;
    assert_eq!(policy, DraftClearPolicy::Keep);

    let generation = state.workspace_generation;
    let sent = make_thread_post(930, dm_id, None, "hi", 3_000)?;
    let after = reduce(
        &mut state,
        Action::Post(PostAction::Sent {
            generation,
            sent: Box::new(SentPost {
                post: sent,
                draft_policy: policy,
            }),
        }),
    );
    assert!(
        !after
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::DeleteDraft(_))))
    );
    assert_eq!(state.draft_message(dm_id, None), Some("hi"));
    Ok(())
}

#[test]
fn newer_channel_and_thread_drafts_survive_earlier_in_flight_send_completion()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(940, gen_id, None, "root", 1_000)?;
    let enter = || Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE));
    let policy = || DraftClearPolicy::IfUnchanged(Some("first".to_owned()));
    let no_delete = |fx: &[Effect]| {
        !fx.iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::DeleteDraft(_))))
    };

    state.upsert_local_draft(gen_id, None, "first".to_owned());
    state.replace_composer_text("first");
    let _ = reduce(&mut state, enter());
    state.replace_composer_text("second");
    let _ = super::flush_active_drafts(&mut state);
    let generation = state.workspace_generation;
    let ch_post = make_thread_post(941, gen_id, None, "first", 2_000)?;
    let ch_fx = reduce(
        &mut state,
        Action::Post(PostAction::Sent {
            generation,
            sent: Box::new(SentPost {
                post: ch_post,
                draft_policy: policy(),
            }),
        }),
    );
    assert!(no_delete(&ch_fx));
    assert_eq!(state.draft_message(gen_id, None), Some("second"));

    state.upsert_local_draft(gen_id, Some(root.id), "first".to_owned());
    let _ = state.open_thread(gen_id, root.clone());
    let _ = reduce(&mut state, enter());
    state.replace_thread_composer_text("second");
    let _ = super::flush_active_drafts(&mut state);
    let reply_origin = active_reply_origin(&state);
    let reply = make_thread_post(942, gen_id, Some(root.id), "first", 3_000)?;
    let th_fx = reduce(
        &mut state,
        Action::Thread(ThreadAction::ReplySent {
            origin: reply_origin,
            sent: Box::new(SentPost {
                post: reply,
                draft_policy: policy(),
            }),
        }),
    );
    assert!(no_delete(&th_fx));
    assert_eq!(state.draft_message(gen_id, Some(root.id)), Some("second"));
    Ok(())
}

#[test]
fn reply_sent_during_thread_edit_preserves_edit_composer_text()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let me_id = state.me.as_ref().ok_or("me")?.id;
    let own_root: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(950), "channel_id": gen_id, "user_id": me_id,
        "message": "ok", "create_at": 1_000_u64
    }))?;
    let _ = state.open_thread(gen_id, own_root.clone());
    state.replace_thread_composer_text("ok");
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );

    // Enter thread edit mode on own root post whose body also equals "ok".
    state.focus = FocusPane::ThreadMessages;
    state
        .thread
        .as_deref_mut()
        .ok_or("thread")?
        .stream
        .selected_post_id = Some(own_root.id);
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('e'), Modifiers::NONE)),
    );
    assert!(state.editing_post.is_some_and(|e| e.in_thread));

    let reply_origin = active_reply_origin(&state);
    let sent = make_thread_post(951, gen_id, Some(own_root.id), "ok", 2_000)?;
    let _ = reduce(
        &mut state,
        Action::Thread(ThreadAction::ReplySent {
            origin: reply_origin,
            sent: Box::new(SentPost {
                post: sent,
                draft_policy: DraftClearPolicy::IfUnchanged(None),
            }),
        }),
    );
    assert!(state.editing_post.is_some_and(|e| e.in_thread));
    assert_eq!(thread_composer_text(&state).as_deref(), Some("ok"));
    assert!(
        state
            .thread
            .as_deref()
            .is_some_and(|t| t.session.in_flight_reply.is_none())
    );
    Ok(())
}

fn recall_composer_history(state: &mut AppState) -> Vec<String> {
    let mut recalled = Vec::new();
    for _ in 0..8 {
        let before = state.composer.lines().join("\n");
        let _ = reduce(
            state,
            Action::Key(KeyEvent::new(KeyCode::Up, Modifiers::NONE)),
        );
        let after = state.composer.lines().join("\n");
        if after == before {
            break;
        }
        recalled.push(after);
    }
    recalled
}

#[test]
fn switching_accounts_in_app_isolates_composer_input_history()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let servers = state.servers.clone();

    let _ = type_and_enter(&mut state, "/theme tokyo");
    let _ = type_and_enter(&mut state, "account-a secret note");
    let me_effects = type_and_enter(&mut state, "/me account-a secret action");
    let msg_effects = type_and_enter(&mut state, "/msg @alice account-a private dm");
    for effect in me_effects.iter().chain(&msg_effects) {
        if let Effect::Session(SessionEffect::SaveCommandHistory(commands)) = effect {
            assert!(
                commands.iter().all(|cmd| !cmd.contains("account-a")),
                "message-bearing slash commands must not be persisted: {commands:?}"
            );
        }
    }

    // Switch to account B within the running application via auth failure -> onboarding -> load.
    let gen_a = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::AuthFailed {
            generation: gen_a,
            reason: "token expired".to_owned(),
            env_path_display: "/tmp/.env".to_owned(),
        }),
    );
    let _ = reduce(&mut state, Action::Paste("ik_account_b_token".to_owned()));
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    let gen_b = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation: gen_b,
            snapshot: Box::new(empty_workspace_snapshot(servers, 0)?),
        }),
    );

    let recalled = recall_composer_history(&mut state);
    assert!(
        recalled.iter().all(|entry| !entry.contains("account-a")),
        "account B must not recall account A's composer history: {recalled:?}"
    );

    // Ordinary non-message command history should still work for account B.
    state.clear_composer();
    let _ = type_and_enter(&mut state, "/status away");
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, Modifiers::NONE)),
    );
    assert_eq!(state.composer.lines(), &["/status away"]);
    Ok(())
}

fn dispatch_realtime_post_event(
    state: &mut AppState,
    event_name: &str,
    post_payload: &serde_json::Value,
    double_encoded: bool,
) -> Result<Vec<Effect>, serde_json::Error> {
    let post_field = if double_encoded {
        serde_json::Value::String(serde_json::to_string(post_payload)?)
    } else {
        post_payload.clone()
    };
    let generation = state.workspace_generation;
    Ok(reduce(
        state,
        Action::Realtime {
            generation,
            event: kerm_chat_rt::RealtimeEvent::Domain {
                scope: kerm_chat_rt::EventScope::Posts,
                event_name: event_name.to_owned(),
                channel: None,
                data: Some(serde_json::json!({ "post": post_field })),
            },
        },
    ))
}

fn reply_latest_channel_refresh(
    state: &mut AppState,
    channel_id: Uuid,
    effects: &[Effect],
) -> Result<(), serde_json::Error> {
    let Some(refresh_req) = effects.iter().find_map(|e| match e {
        Effect::Query(QueryEffect::LoadChannelPosts(p)) => Some(p.request_id),
        _ => None,
    }) else {
        return Ok(());
    };
    let latest_again = make_post_list(
        channel_id,
        &[(200, 2_000), (199, 1_900)],
        Some(Uuid::from_u128(198)),
        false,
    )?;
    reduce(
        state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id,
            request_id: refresh_req,
            posts: latest_again,
            users: Vec::new(),
            reset_scroll: false,
            is_around: false,
        }),
    );
    Ok(())
}

fn load_thread_page(
    state: &mut AppState,
    (channel_id, root_post_id): (Uuid, Uuid),
    (request_id, is_older_page, has_next): (u64, bool, bool),
    posts: &[kerm_chat_api::models::post::Post],
) {
    let order = posts.iter().rev().map(|p| p.id).collect();
    let map = posts.iter().cloned().map(|p| (p.id, p)).collect();
    reduce(
        state,
        Action::Thread(ThreadAction::Loaded(Box::new(
            crate::state::LoadedThreadPage {
                channel_id,
                root_post_id,
                request_id,
                is_older_page,
                posts: kerm_chat_api::models::post::PostList {
                    order,
                    posts: map,
                    next_post_id: None,
                    prev_post_id: None,
                    has_next,
                    has_limitation: false,
                },
                users: Vec::new(),
            },
        ))),
    );
}

fn seed_paginated_channel_posts(
    state: &mut AppState,
    channel_id: Uuid,
) -> Result<(), serde_json::Error> {
    let req_id = state.next_posts_request_id();
    let latest = make_post_list(
        channel_id,
        &[(200, 2_000), (199, 1_900)],
        Some(Uuid::from_u128(198)),
        false,
    )?;
    reduce(
        state,
        Action::Post(PostAction::ChannelLoaded {
            channel_id,
            request_id: req_id,
            posts: latest,
            users: Vec::new(),
            reset_scroll: true,
            is_around: false,
        }),
    );
    let older_req = state.next_older_posts_request_id();
    let older = make_post_list(channel_id, &[(198, 1_800), (197, 1_700)], None, false)?;
    reduce(
        state,
        Action::Post(PostAction::OlderLoaded {
            channel_id,
            request_id: older_req,
            posts: older,
            users: Vec::new(),
        }),
    );
    state.stream.scroll_from_bottom.set(14);
    state.stream.selected_post_id = Some(Uuid::from_u128(198));
    Ok(())
}

#[test]
fn realtime_edit_and_delete_update_older_paginated_channel_posts_preserving_scroll()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    seed_paginated_channel_posts(&mut state, gen_id)?;

    let edited_payload = serde_json::json!({
        "id": Uuid::from_u128(198), "channel_id": gen_id, "user_id": Uuid::from_u128(99),
        "message": "edited older post", "create_at": 1_800_u64, "edit_at": 2_500_u64,
    });
    let edit_fx = dispatch_realtime_post_event(&mut state, "post_edited", &edited_payload, true)?;
    reply_latest_channel_refresh(&mut state, gen_id, &edit_fx)?;
    let edited = state
        .stream
        .buffer
        .posts
        .iter()
        .find(|p| p.id == Uuid::from_u128(198))
        .ok_or("older post 198 missing")?;
    assert_eq!(edited.message, "edited older post");
    assert_eq!(edited.edit_at, Some(2_500));
    assert_eq!(state.stream.scroll_from_bottom.get(), 14);

    let deleted_payload = serde_json::json!({
        "id": Uuid::from_u128(197), "channel_id": gen_id, "user_id": Uuid::from_u128(99),
        "message": "msg-197", "create_at": 1_700_u64, "delete_at": 2_600_u64,
    });
    let del_fx = dispatch_realtime_post_event(&mut state, "post_deleted", &deleted_payload, true)?;
    reply_latest_channel_refresh(&mut state, gen_id, &del_fx)?;
    assert!(
        !state
            .stream
            .buffer
            .posts
            .iter()
            .any(|p| p.id == Uuid::from_u128(197))
    );
    assert_eq!(state.stream.scroll_from_bottom.get(), 14);
    Ok(())
}

#[test]
fn realtime_edit_and_delete_update_detached_channel_posts_preserving_scroll()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    seed_detached_around_window(&mut state, gen_id)?;
    state.stream.scroll_from_bottom.set(7);

    let edited_payload = serde_json::json!({
        "id": Uuid::from_u128(851), "channel_id": gen_id, "user_id": Uuid::from_u128(99),
        "message": "edited in detached view", "create_at": 1_000_u64, "edit_at": 3_000_u64,
    });
    let _ = dispatch_realtime_post_event(&mut state, "post_edited", &edited_payload, false)?;
    let edited = state
        .stream
        .buffer
        .posts
        .iter()
        .find(|p| p.id == Uuid::from_u128(851))
        .ok_or("detached post 851 missing")?;
    assert_eq!(edited.message, "edited in detached view");
    assert!(state.is_detached_from_live_tail());
    assert_eq!(state.stream.scroll_from_bottom.get(), 7);

    let deleted_payload = serde_json::json!({
        "id": Uuid::from_u128(852), "channel_id": gen_id, "user_id": Uuid::from_u128(99),
        "message": "msg-852", "create_at": 2_000_u64, "delete_at": 3_100_u64,
    });
    let _ = dispatch_realtime_post_event(&mut state, "post_deleted", &deleted_payload, false)?;
    assert!(
        !state
            .stream
            .buffer
            .posts
            .iter()
            .any(|p| p.id == Uuid::from_u128(852))
    );
    assert!(state.is_detached_from_live_tail());
    assert_eq!(state.stream.scroll_from_bottom.get(), 7);
    Ok(())
}

fn seed_paginated_thread(
    state: &mut AppState,
    channel_id: Uuid,
) -> Result<[kerm_chat_api::models::post::Post; 4], serde_json::Error> {
    let root = make_thread_post(901, channel_id, None, "root topic", 1_000)?;
    let reply_old_a = make_thread_post(902, channel_id, Some(root.id), "older reply A", 2_000)?;
    let reply_old_b = make_thread_post(903, channel_id, Some(root.id), "older reply B", 3_000)?;
    let reply_latest = make_thread_post(904, channel_id, Some(root.id), "latest reply", 4_000)?;

    state.stream.buffer.posts = vec![root.clone()];
    let initial_req = state.open_thread(channel_id, root.clone());
    load_thread_page(
        state,
        (channel_id, root.id),
        (initial_req, false, true),
        &[root.clone(), reply_latest.clone()],
    );
    let older_req = state.next_thread_request_id();
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.session.older_request_id = older_req;
    }
    load_thread_page(
        state,
        (channel_id, root.id),
        (older_req, true, false),
        &[reply_old_a.clone(), reply_old_b.clone()],
    );
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.scroll_from_bottom.set(11);
    }
    Ok([root, reply_old_a, reply_old_b, reply_latest])
}

#[test]
fn realtime_edit_and_delete_update_older_paginated_thread_replies_preserving_scroll()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let [root, reply_old_a, reply_old_b, reply_latest] = seed_paginated_thread(&mut state, gen_id)?;
    let newest_slice = [root.clone(), reply_latest];

    let edited_reply = serde_json::json!({
        "id": reply_old_a.id, "channel_id": gen_id, "user_id": Uuid::from_u128(999),
        "root_id": root.id, "message": "edited older reply A", "create_at": 2_000_u64, "edit_at": 4_500_u64,
    });
    let edit_fx = dispatch_realtime_post_event(&mut state, "post_edited", &edited_reply, true)?;
    if let Some(req) = find_thread_load_req(&edit_fx, false) {
        load_thread_page(
            &mut state,
            (gen_id, root.id),
            (req, false, true),
            &newest_slice,
        );
    }
    let thread = state.thread.as_deref().ok_or("thread should stay open")?;
    let posts = &thread.stream.buffer.posts;
    let edited = posts
        .iter()
        .find(|p| p.id == reply_old_a.id)
        .ok_or("older reply A missing")?;
    assert_eq!(edited.message, "edited older reply A");
    assert_eq!(edited.edit_at, Some(4_500));
    assert_eq!(thread.stream.scroll_from_bottom.get(), 11);

    let deleted_reply = serde_json::json!({
        "id": reply_old_b.id, "channel_id": gen_id, "user_id": Uuid::from_u128(999),
        "root_id": root.id, "message": "older reply B", "create_at": 3_000_u64, "delete_at": 4_600_u64,
    });
    let del_fx = dispatch_realtime_post_event(&mut state, "post_deleted", &deleted_reply, true)?;
    if let Some(req) = find_thread_load_req(&del_fx, false) {
        load_thread_page(
            &mut state,
            (gen_id, root.id),
            (req, false, true),
            &newest_slice,
        );
    }
    let thread = state.thread.as_deref().ok_or("thread should stay open")?;
    assert!(
        !thread
            .stream
            .buffer
            .posts
            .iter()
            .any(|p| p.id == reply_old_b.id)
    );
    assert_eq!(thread.stream.scroll_from_bottom.get(), 11);
    assert_eq!(state.stream.buffer.posts[0].reply_count, 2);
    Ok(())
}

#[test]
fn realtime_delete_of_open_thread_root_closes_thread_cleanly()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(910, gen_id, None, "root to delete", 1_000)?;
    let reply = make_thread_post(911, gen_id, Some(root.id), "reply", 2_000)?;
    state.stream.buffer.posts = vec![root.clone()];
    let _ = state.open_thread(gen_id, root.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts.push(reply);
    }

    let generation = state.workspace_generation;
    let deleted_root = serde_json::json!({
        "id": root.id,
        "channel_id": gen_id,
        "user_id": Uuid::from_u128(999),
        "message": "root to delete",
        "create_at": 1_000_u64,
        "delete_at": 3_000_u64,
    });
    let effects = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: kerm_chat_rt::RealtimeEvent::Domain {
                scope: kerm_chat_rt::EventScope::Posts,
                event_name: "post_deleted".to_owned(),
                channel: None,
                data: Some(serde_json::json!({
                    "post": serde_json::to_string(&deleted_root)?,
                })),
            },
        },
    );

    assert!(state.thread.is_none(), "thread should close on root delete");
    assert_eq!(state.focus, FocusPane::Messages);
    assert!(state.stream.buffer.posts.is_empty());
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadPostThread(_)))),
        "closed thread must not emit LoadPostThread refresh"
    );
    Ok(())
}

#[test]
fn delete_post_in_open_thread_of_different_channel_removes_reply()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let other_ch = Uuid::from_u128(0xABCD);
    assert_ne!(gen_id, other_ch);
    let root = make_thread_post(920, other_ch, None, "other root", 1_000)?;
    let r_rt = make_thread_post(921, other_ch, Some(root.id), "rt", 2_000)?;
    let r_http = make_thread_post(922, other_ch, Some(root.id), "http", 3_000)?;
    let _ = state.open_thread(other_ch, root.clone());
    if let Some(t) = state.thread.as_deref_mut() {
        t.stream.buffer.posts.extend([r_rt.clone(), r_http.clone()]);
    }
    let payload = serde_json::json!({
        "id": r_rt.id, "channel_id": other_ch, "user_id": Uuid::from_u128(999),
        "root_id": root.id, "message": "rt", "create_at": 2_000_u64, "delete_at": 4_000_u64,
    });
    let _ = dispatch_realtime_post_event(&mut state, "post_deleted", &payload, true)?;
    let has = |s: &AppState, id| {
        s.thread
            .as_deref()
            .is_some_and(|t| t.stream.buffer.posts.iter().any(|p| p.id == id))
    };
    assert!(!has(&state, r_rt.id) && has(&state, r_http.id));

    let _ = reduce(
        &mut state,
        Action::Post(PostAction::Deleted {
            channel_id: other_ch,
            post_id: r_http.id,
        }),
    );
    assert!(!has(&state, r_http.id));
    Ok(())
}

#[test]
fn realtime_edit_outside_detached_window_does_not_inject_post()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    seed_detached_around_window(&mut state, gen_id)?;
    state.stream.scroll_from_bottom.set(5);
    let before_ids: Vec<Uuid> = state.stream.buffer.posts.iter().map(|p| p.id).collect();

    let generation = state.workspace_generation;
    let outside_post = serde_json::json!({
        "id": Uuid::from_u128(999),
        "channel_id": gen_id,
        "user_id": Uuid::from_u128(99),
        "message": "edited outside window",
        "create_at": 9_000_u64,
        "edit_at": 9_500_u64,
    });
    reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: kerm_chat_rt::RealtimeEvent::Domain {
                scope: kerm_chat_rt::EventScope::Posts,
                event_name: "post_edited".to_owned(),
                channel: None,
                data: Some(serde_json::json!({ "post": outside_post })),
            },
        },
    );

    let after_ids: Vec<Uuid> = state.stream.buffer.posts.iter().map(|p| p.id).collect();
    assert_eq!(after_ids, before_ids);
    assert!(state.is_detached_from_live_tail());
    assert_eq!(state.stream.scroll_from_bottom.get(), 5);
    Ok(())
}

struct UnreadThreadFixture {
    state: AppState,
    channel_id: Uuid,
    root: kerm_chat_api::models::post::Post,
    reply: kerm_chat_api::models::post::Post,
}

fn seed_unread_thread_fixture(
    root_num: u128,
    reply_num: u128,
) -> Result<UnreadThreadFixture, Box<dyn std::error::Error>> {
    let (mut state, channel_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(root_num, channel_id, None, "unread root", 1_000)?;
    let reply = make_thread_post(reply_num, channel_id, Some(root.id), "first reply", 2_000)?;
    state.stream.buffer.posts = vec![root.clone()];
    state.threads_view.inbox.filter = crate::state::ThreadsFilter::Unread;
    state.threads_view.inbox.threads = vec![serde_json::from_value(serde_json::json!({
        "id": root.id, "reply_count": 1, "last_reply_at": 2_000, "last_viewed_at": 1_000,
        "unread_replies": 1, "unread_mentions": 0,
        "post": { "id": root.id, "channel_id": channel_id, "user_id": root.user_id, "message": "unread root", "create_at": 1_000 }
    }))?];
    state.threads_view.inbox.unread_threads_count = 1;
    state.rebuild_sidebar();
    Ok(UnreadThreadFixture {
        state,
        channel_id,
        root,
        reply,
    })
}

fn open_thread_and_capture_req(state: &mut AppState, root_id: Uuid) -> Result<u64, &'static str> {
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(root_id);
    let fx = reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    fx.iter()
        .find_map(|e| match e {
            Effect::Query(QueryEffect::LoadPostThread(p)) if p.root_post_id == root_id => {
                Some(p.request_id)
            }
            _ => None,
        })
        .ok_or("expected LoadPostThread")
}

fn unread_thread_page(
    channel_id: Uuid,
    root: &kerm_chat_api::models::post::Post,
    reply: &kerm_chat_api::models::post::Post,
    request_id: u64,
) -> crate::state::LoadedThreadPage {
    crate::state::LoadedThreadPage {
        channel_id,
        root_post_id: root.id,
        request_id,
        is_older_page: false,
        posts: kerm_chat_api::models::post::PostList {
            order: vec![reply.id, root.id],
            posts: std::collections::BTreeMap::from([
                (root.id, root.clone()),
                (reply.id, reply.clone()),
            ]),
            next_post_id: None,
            prev_post_id: None,
            has_next: false,
            has_limitation: false,
        },
        users: Vec::new(),
    }
}

#[test]
fn late_initial_thread_load_after_close_keeps_thread_unread()
-> Result<(), Box<dyn std::error::Error>> {
    let UnreadThreadFixture {
        mut state,
        channel_id,
        root,
        reply,
    } = seed_unread_thread_fixture(961, 962)?;
    let req_id = open_thread_and_capture_req(&mut state, root.id)?;
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert!(state.thread.is_none());

    let page = unread_thread_page(channel_id, &root, &reply, req_id);
    let load_fx = reduce(
        &mut state,
        Action::Thread(ThreadAction::Loaded(Box::new(page))),
    );

    assert!(
        state
            .threads_view
            .inbox
            .threads
            .iter()
            .any(|t| t.id == root.id),
        "closing a thread before its first load arrives must keep the unread entry"
    );
    assert_eq!(
        state.threads_view.inbox.unread_threads_count, 1,
        "closing a thread before its first load arrives must keep unread_threads_count"
    );
    assert!(
        !load_fx
            .iter()
            .any(|fx| matches!(fx, Effect::Post(PostEffect::MarkThreadRead(_)))),
        "late thread load after close must not emit MarkThreadRead"
    );
    Ok(())
}

#[test]
fn stale_thread_load_request_id_keeps_reopened_thread_unread_until_active_response()
-> Result<(), Box<dyn std::error::Error>> {
    let UnreadThreadFixture {
        mut state,
        channel_id,
        root,
        reply,
    } = seed_unread_thread_fixture(963, 964)?;
    let req1 = open_thread_and_capture_req(&mut state, root.id)?;
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    let req2 = open_thread_and_capture_req(&mut state, root.id)?;
    assert_ne!(req1, req2);

    let stale_page = unread_thread_page(channel_id, &root, &reply, req1);
    let stale_fx = reduce(
        &mut state,
        Action::Thread(ThreadAction::Loaded(Box::new(stale_page))),
    );
    let has_root = |s: &AppState| s.threads_view.inbox.threads.iter().any(|t| t.id == root.id);
    assert!(has_root(&state));
    assert!(
        !stale_fx
            .iter()
            .any(|fx| matches!(fx, Effect::Post(PostEffect::MarkThreadRead(_))))
    );

    let active_page = unread_thread_page(channel_id, &root, &reply, req2);
    let active_fx = reduce(
        &mut state,
        Action::Thread(ThreadAction::Loaded(Box::new(active_page))),
    );
    assert!(!has_root(&state));
    assert_eq!(state.threads_view.inbox.unread_threads_count, 0);
    assert!(active_fx.iter().any(|fx| matches!(
        fx,
        Effect::Post(PostEffect::MarkThreadRead(p))
            if p.thread_id == root.id && p.timestamp_ms == 2_000
    )));
    Ok(())
}

fn apply_workspace_switch_snapshot(state: &mut AppState, snapshot: super::WorkspaceSnapshot) {
    let request_id = state.workspace_switch_request_id.wrapping_add(1);
    state.workspace_switch_request_id = request_id;
    let _ = reduce(
        state,
        Action::Workspace(WorkspaceAction::SwitchCompleted(
            super::WorkspaceSwitchOutcome {
                request_id,
                result: Ok(Box::new(snapshot)),
                env_path_display: "/tmp/.env".to_owned(),
            },
        )),
    );
}

fn clone_workspace_snapshot(state: &AppState) -> Result<super::WorkspaceSnapshot, &'static str> {
    Ok(super::WorkspaceSnapshot {
        servers: state.servers.clone(),
        active_server_idx: state.active_server_idx,
        me: state.me.clone().ok_or("missing me")?,
        channels: state.channels.clone(),
        members: Vec::new(),
        categories: Vec::new(),
        category_order: Vec::new(),
        users: Vec::new(),
        statuses: std::collections::HashMap::new(),
        unread_threads_totals: kerm_chat_core::loader::UnreadThreadsTotals::default(),
        drafts: Vec::new(),
        scheduled_posts: Vec::new(),
        flagged_post_ids: std::collections::HashSet::new(),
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

fn dispatch_reply_sent(
    state: &mut AppState,
    origin: ReplyOrigin,
    post: kerm_chat_api::models::post::Post,
    draft_policy: DraftClearPolicy,
) -> Vec<Effect> {
    reduce(
        state,
        Action::Thread(ThreadAction::ReplySent {
            origin,
            sent: Box::new(SentPost { post, draft_policy }),
        }),
    )
}

fn submit_plain_thread_reply(
    state: &mut AppState,
    text: &str,
) -> Result<crate::action::params::ThreadReplyParams, &'static str> {
    state.replace_thread_composer_text(text);
    reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    )
    .into_iter()
    .find_map(|e| match e {
        Effect::Post(PostEffect::SendThreadReply(p)) => Some(p),
        _ => None,
    })
    .ok_or("expected SendThreadReply effect")
}

fn roundtrip_workspace_and_reopen_thread(
    state: &mut AppState,
    acme_snapshot: super::WorkspaceSnapshot,
    gen_id: Uuid,
    root: &kerm_chat_api::models::post::Post,
) -> Result<u64, Box<dyn std::error::Error>> {
    apply_workspace_switch_snapshot(
        state,
        beta_workspace_snapshot(Uuid::from_u128(990), Uuid::from_u128(991))?,
    );
    assert!(state.thread.is_none());
    apply_workspace_switch_snapshot(state, acme_snapshot);
    state.active_channel_id = Some(gen_id);
    state.stream.buffer.posts = vec![root.clone()];
    Ok(open_thread_and_capture_req(state, root.id)?)
}

fn reply_origin_from_params(params: &crate::action::params::ThreadReplyParams) -> ReplyOrigin {
    ReplyOrigin {
        generation: params.generation,
        subdomain: params.subdomain.clone(),
        sender_user_id: params.sender_user_id,
    }
}

#[test]
fn confirmed_thread_reply_appears_after_returning_to_workspace()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let acme_snapshot = clone_workspace_snapshot(&state)?;
    let root = make_thread_post(970, gen_id, None, "thread root", 1_000)?;
    state.stream.buffer.posts = vec![root.clone()];

    // Open thread in workspace A and submit a reply, holding its HTTP response.
    let _req1 = open_thread_and_capture_req(&mut state, root.id)?;
    let send_params = submit_plain_thread_reply(&mut state, "delayed reply")?;
    let original_gen = send_params.generation;

    // Switch A -> B -> A and reopen the same thread with a history snapshot predating the reply.
    let req2 = roundtrip_workspace_and_reopen_thread(&mut state, acme_snapshot, gen_id, &root)?;
    assert_ne!(state.workspace_generation, original_gen);
    load_thread_page(
        &mut state,
        (gen_id, root.id),
        (req2, false, false),
        std::slice::from_ref(&root),
    );

    // Release the accepted HTTP reply without injecting any realtime event.
    let reply = make_thread_post(971, gen_id, Some(root.id), &send_params.message, 2_000)?;
    let origin = reply_origin_from_params(&send_params);
    let _ = dispatch_reply_sent(&mut state, origin, reply.clone(), send_params.draft_policy);

    let thread = state.thread.as_deref().ok_or("thread should remain open")?;
    assert_eq!(
        thread
            .stream
            .buffer
            .posts
            .iter()
            .filter(|p| p.id == reply.id)
            .count(),
        1
    );
    Ok(())
}

#[test]
fn confirmed_thread_reply_cannot_insert_into_other_workspace_thread_or_account()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let acme_origin = active_reply_origin(&state);
    let root_a = make_thread_post(980, gen_id, None, "root A", 1_000)?;
    let root_b = make_thread_post(981, gen_id, None, "root B", 1_100)?;
    let reply_a = make_thread_post(982, gen_id, Some(root_a.id), "reply for A", 2_000)?;
    let policy = || DraftClearPolicy::IfUnchanged(None);

    // 1. Unrelated thread open in same workspace & account must not receive reply_a.
    state.stream.buffer.posts = vec![root_a.clone(), root_b.clone()];
    let _ = state.open_thread(gen_id, root_b);
    let _ = dispatch_reply_sent(&mut state, acme_origin.clone(), reply_a.clone(), policy());
    let open_b = state.thread.as_deref().ok_or("thread B should stay open")?;
    let has_reply =
        |t: &crate::state::ThreadState| t.stream.buffer.posts.iter().any(|p| p.id == reply_a.id);
    assert!(!has_reply(open_b));

    // 2. Different account in same workspace with matching thread open must reject reply_a.
    let _ = state.open_thread(gen_id, root_a);
    state.me = Some(serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(9999), "user_id": 9999_u64, "username": "other_account"
    }))?);
    assert_eq!(
        dispatch_reply_sent(&mut state, acme_origin.clone(), reply_a.clone(), policy()),
        Vec::new()
    );
    let open_a = state.thread.as_deref().ok_or("thread A should stay open")?;
    assert!(!has_reply(open_a));

    // 3. Different workspace (beta) with same me.id and matching thread ids must reject reply_a.
    state.me = Some(serde_json::from_value(serde_json::json!({
        "id": acme_origin.sender_user_id, "user_id": 10_u64, "username": "me"
    }))?);
    state.active_server_idx = 1;
    assert_eq!(
        dispatch_reply_sent(&mut state, acme_origin, reply_a.clone(), policy()),
        Vec::new()
    );
    let open_a = state.thread.as_deref().ok_or("thread A should stay open")?;
    assert!(!has_reply(open_a));
    Ok(())
}

#[test]
fn late_reply_from_prior_generation_preserves_new_in_flight_submission()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let acme_snapshot = clone_workspace_snapshot(&state)?;
    let root = make_thread_post(985, gen_id, None, "thread root", 1_000)?;
    state.stream.buffer.posts = vec![root.clone()];

    // Submit reply 1 in workspace A (G1), then switch A -> B -> A (G3) and reopen the thread.
    let _req1 = open_thread_and_capture_req(&mut state, root.id)?;
    let first_params = submit_plain_thread_reply(&mut state, "first")?;
    let _req2 = roundtrip_workspace_and_reopen_thread(&mut state, acme_snapshot, gen_id, &root)?;

    // Submit reply 2 in G3 with composer text and a pending attachment.
    let attachment = kerm_chat_core::attachments::PendingAttachment::from_bytes(
        "note.txt".to_owned(),
        b"hello".to_vec(),
    );
    let thread = state.thread.as_deref_mut().ok_or("thread")?;
    thread.session.pending_attachments.push(attachment.clone());
    state.replace_thread_composer_text("second");
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );

    // Deliver late reply 1 from G1: it must appear once without clearing G3's submission.
    let reply1 = make_thread_post(986, gen_id, Some(root.id), "first", 2_000)?;
    let origin1 = reply_origin_from_params(&first_params);
    let _ = dispatch_reply_sent(
        &mut state,
        origin1,
        reply1.clone(),
        first_params.draft_policy,
    );

    let thread = state.thread.as_deref().ok_or("thread should stay open")?;
    let count = thread
        .stream
        .buffer
        .posts
        .iter()
        .filter(|p| p.id == reply1.id)
        .count();
    assert_eq!(count, 1);
    let in_flight = thread
        .session
        .in_flight_reply
        .as_ref()
        .ok_or("G3 in_flight_reply must remain")?;
    assert_eq!(in_flight.message, "second");
    assert_eq!(in_flight.attachments, vec![attachment.clone()]);
    assert_eq!(thread_composer_text(&state).as_deref(), Some("second"));
    assert_eq!(thread.session.pending_attachments, vec![attachment]);
    Ok(())
}

#[test]
fn join_unjoined_channel_falls_through_to_server_slash_command()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let fx = type_and_enter(&mut state, "/join off-topic");
    let executed = fx.iter().find_map(|e| match e {
        Effect::Post(PostEffect::ExecuteCommand(p)) => Some(p),
        _ => None,
    });
    let params = executed.ok_or("expected server ExecuteCommand for unjoined /join")?;
    assert_eq!(params.command, "/join off-topic");
    assert_eq!(params.command_name, "/join");
    Ok(())
}

#[test]
fn leave_command_is_blocked_inside_reply_thread_but_allowed_in_channel()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(930, gen_id, None, "thread root", 1_000)?;
    let _ = state.open_thread(gen_id, root);
    if let Some(t) = state.thread.as_deref_mut() {
        t.composer.insert_str("/leave");
    }
    state.focus = FocusPane::ThreadComposer;
    let thread_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(
        thread_fx.is_empty(),
        "expected /leave in thread to be blocked"
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );

    state.clear_banner();
    state.focus = FocusPane::Composer;
    let channel_fx = type_and_enter(&mut state, "/leave");
    assert!(channel_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::ExecuteCommand(p)) if p.command == "/leave"
    )));
    Ok(())
}

#[test]
fn realtime_post_edit_and_soft_delete_apply_to_open_thread_of_other_channel()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _) = seeded_chat_state()?;
    let center_post = make_thread_post(940, gen_id, None, "general message", 1_000)?;
    state.active_channel_id = Some(gen_id);
    state.stream.buffer.posts = vec![center_post.clone()];

    let root = make_thread_post(941, dev_id, None, "devops thread root", 1_100)?;
    let reply_a = make_thread_post(942, dev_id, Some(root.id), "reply A", 1_200)?;
    let reply_b = make_thread_post(943, dev_id, Some(root.id), "reply B", 1_300)?;
    let _ = state.open_thread(dev_id, root.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts = vec![root.clone(), reply_a.clone(), reply_b.clone()];
    }

    let edited_reply = serde_json::json!({
        "id": reply_a.id, "channel_id": dev_id, "user_id": Uuid::from_u128(999),
        "root_id": root.id, "message": "reply A edited", "create_at": 1_200_u64, "edit_at": 2_000_u64,
    });
    let _ = dispatch_realtime_post_event(&mut state, "post_edited", &edited_reply, true)?;
    let thread = state.thread.as_deref().ok_or("thread should stay open")?;
    let updated = thread
        .stream
        .buffer
        .posts
        .iter()
        .find(|p| p.id == reply_a.id)
        .ok_or("edited reply A missing")?;
    assert_eq!(
        (updated.message.as_str(), updated.edit_at),
        ("reply A edited", Some(2_000))
    );
    assert_eq!(state.stream.buffer.posts[0].id, center_post.id);
    assert_eq!(state.stream.buffer.posts[0].message, "general message");

    let soft_deleted = serde_json::json!({
        "id": reply_b.id, "channel_id": dev_id, "user_id": Uuid::from_u128(999),
        "root_id": root.id, "message": "reply B", "create_at": 1_300_u64, "delete_at": 2_500_u64,
    });
    let _ = dispatch_realtime_post_event(&mut state, "post_edited", &soft_deleted, true)?;
    let thread = state.thread.as_deref().ok_or("thread should stay open")?;
    assert!(
        !thread
            .stream
            .buffer
            .posts
            .iter()
            .any(|p| p.id == reply_b.id)
    );
    assert_eq!(state.stream.buffer.posts.len(), 1);
    assert_eq!(state.stream.buffer.posts[0].id, center_post.id);
    Ok(())
}

#[test]
fn bare_status_custom_shows_custom_status_usage() -> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ..) = seeded_chat_state()?;
    let expected = rust_i18n::t!("cmd.custom_status_usage").into_owned();

    for cmd in ["/status custom", "/status custom   "] {
        state.clear_banner();
        let fx = type_and_enter(&mut state, cmd);
        assert!(
            !fx.iter().any(|e| matches!(e, Effect::Status(_))),
            "expected no status effects for {cmd:?}, got {fx:?}"
        );
        let banner = state.banner.as_ref().ok_or("expected error banner")?;
        assert_eq!(banner.kind, BannerKind::Error);
        assert_eq!(banner.text, expected);
    }
    Ok(())
}

#[test]
fn thread_composer_emits_throttled_thread_scoped_typing_and_skips_slash_commands()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let me_id = state.me.as_ref().ok_or("me")?.id;
    let root = make_thread_post(801, gen_id, None, "root", 1_000)?;
    let root_id = root.id;
    state.open_thread(gen_id, root);
    state.focus = FocusPane::ThreadComposer;
    state.sync_composer_focus();

    let press = |s: &mut AppState, ch| {
        reduce(
            s,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), Modifiers::NONE)),
        )
    };
    let has_typing = |fx: &[Effect], expected_parent: Option<Uuid>| {
        fx.iter().any(|e| {
            matches!(
                e,
                Effect::Session(SessionEffect::SendTyping { channel_id, parent_id, user_id })
                    if *channel_id == gen_id && *parent_id == expected_parent && *user_id == me_id
            )
        })
    };

    // Slash command in thread composer must NOT emit SendTyping.
    assert!(!has_typing(&press(&mut state, '/'), Some(root_id)));
    state.clear_thread_composer();

    // First printable keystroke emits thread-scoped SendTyping; second is throttled.
    assert!(has_typing(&press(&mut state, 'h'), Some(root_id)));
    assert!(!has_typing(&press(&mut state, 'i'), Some(root_id)));

    // Switching to main composer emits channel-scoped SendTyping independently.
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    assert!(has_typing(&press(&mut state, 'x'), None));
    Ok(())
}

#[test]
fn thread_composer_edit_last_post_enters_edit_mode_skipping_ephemeral_and_other_authors()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let me_id = state.me.as_ref().ok_or("me")?.id;
    let root = make_thread_post(810, gen_id, None, "root", 1_000)?;
    let make_reply = |id: u128, uid: Uuid, kind: Option<&str>, msg: &str, ts: u64| {
        serde_json::from_value::<kerm_chat_api::models::post::Post>(serde_json::json!({
            "id": Uuid::from_u128(id), "channel_id": gen_id, "user_id": uid,
            "root_id": root.id, "type": kind, "message": msg, "create_at": ts,
        }))
    };
    let own_reply = make_reply(811, me_id, None, "my thread reply", 1_100)?;
    let other_reply = make_reply(812, Uuid::from_u128(999), None, "someone else", 1_200)?;
    let ephemeral_own = make_reply(813, me_id, Some("system_ephemeral"), "ephemeral", 1_300)?;

    state.open_thread(gen_id, root.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.stream.buffer.posts = vec![root, own_reply.clone(), other_reply, ephemeral_own];
    }
    state.focus = FocusPane::ThreadComposer;
    state.sync_composer_focus();

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('e'), Modifiers::CONTROL)),
    );
    assert_eq!(
        state.editing_post,
        Some(crate::state::EditingPost {
            post_id: own_reply.id,
            channel_id: gen_id,
            in_thread: true,
        })
    );
    assert_eq!(
        state
            .thread
            .as_deref()
            .map_or_default(|t| t.composer.lines().join("\n")),
        "my thread reply"
    );
    Ok(())
}

#[test]
fn thread_composer_history_prev_and_next_recall_sent_replies_and_restore_draft()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(820, gen_id, None, "root", 1_000)?;
    let root_id = root.id;
    state.open_thread(gen_id, root);
    state.focus = FocusPane::ThreadComposer;
    state.sync_composer_focus();

    let send_reply = |s: &mut AppState, text: &str| {
        if let Some(t) = s.thread.as_deref_mut() {
            t.composer.insert_str(text);
        }
        let fx = reduce(
            s,
            Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
        );
        assert!(matches!(
            &fx[..],
            [Effect::Post(PostEffect::SendThreadReply(p))] if p.root_post_id == root_id
        ));
        if let Some(t) = s.thread.as_deref_mut() {
            t.session.in_flight_reply = None;
        }
        s.clear_thread_composer();
    };
    send_reply(&mut state, "first reply");
    send_reply(&mut state, "second reply");

    let step = |s: &mut AppState, code: KeyCode| -> String {
        reduce(s, Action::Key(KeyEvent::new(code, Modifiers::NONE)));
        s.thread
            .as_deref()
            .map_or_default(|t| t.composer.lines().join("\n"))
    };
    assert_eq!(step(&mut state, KeyCode::Up), "second reply");
    assert_eq!(step(&mut state, KeyCode::Up), "first reply");
    assert_eq!(step(&mut state, KeyCode::Down), "second reply");
    assert_eq!(step(&mut state, KeyCode::Down), "");

    if let Some(t) = state.thread.as_deref_mut() {
        t.composer.insert_str("fi");
    }
    assert_eq!(step(&mut state, KeyCode::Up), "first reply");
    assert_eq!(step(&mut state, KeyCode::Down), "fi");
    Ok(())
}

#[test]
fn thread_composer_slash_me_records_command_once_without_pushing_italic_body()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, ..) = seeded_chat_state()?;
    let root = make_thread_post(825, gen_id, None, "root", 1_000)?;
    let root_id = root.id;
    state.open_thread(gen_id, root);
    state.focus = FocusPane::ThreadComposer;
    state.sync_composer_focus();

    if let Some(t) = state.thread.as_deref_mut() {
        t.composer.insert_str("/me waves");
    }
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(matches!(
        &fx[..],
        [Effect::Post(PostEffect::SendThreadReply(p))]
            if p.root_post_id == root_id && p.message == "_waves_"
    ));

    let step = |s: &mut AppState, code: KeyCode| -> String {
        reduce(s, Action::Key(KeyEvent::new(code, Modifiers::NONE)));
        s.thread
            .as_deref()
            .map_or_default(|t| t.composer.lines().join("\n"))
    };
    assert_eq!(step(&mut state, KeyCode::Up), "/me waves");
    assert_eq!(step(&mut state, KeyCode::Down), "");
    // Second Up from empty stays on "/me waves" — "_waves_" was never pushed.
    assert_eq!(step(&mut state, KeyCode::Up), "/me waves");
    assert_eq!(step(&mut state, KeyCode::Up), "/me waves");
    Ok(())
}

#[test]
fn sidebar_navigation_clamps_at_top_and_bottom_boundaries() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, ..) = seeded_chat_state()?;
    let last = state.sidebar_rows.len() - 1;
    assert!(last > 0);

    // At top boundary, moving up stays at 0.
    state.selected_row = 0;
    state.move_sidebar(-1);
    assert_eq!(state.selected_row, 0);

    // At bottom boundary, moving down stays at len - 1.
    state.selected_row = last;
    state.move_sidebar(1);
    assert_eq!(state.selected_row, last);

    // Keyboard navigation in focused sidebar also clamps.
    state.focus = FocusPane::Sidebar;
    state.selected_row = 0;
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, Modifiers::NONE)),
    );
    assert_eq!(state.selected_row, 0);

    state.selected_row = last;
    reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::NONE)),
    );
    assert_eq!(state.selected_row, last);
    Ok(())
}

#[test]
fn sidebar_channel_stepping_clamps_and_handles_non_channel_rows()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, dm_id) = seeded_chat_state()?;
    let first_ch_row = state
        .sidebar_rows
        .iter()
        .position(|row| matches!(row, crate::state::SidebarRow::Channel(_)))
        .ok_or("missing first channel")?;
    let last_ch_row = state
        .sidebar_rows
        .iter()
        .rposition(|row| matches!(row, crate::state::SidebarRow::Channel(_)))
        .ok_or("missing last channel")?;
    assert_ne!(first_ch_row, last_ch_row);

    // At first channel, stepping up stays at first channel.
    state.selected_row = first_ch_row;
    state.move_sidebar_channel(-1);
    assert_eq!(state.selected_row, first_ch_row);

    // At last channel, stepping down stays at last channel.
    state.selected_row = last_ch_row;
    state.move_sidebar_channel(1);
    assert_eq!(state.selected_row, last_ch_row);
    assert_eq!(state.selected_channel_id(), Some(dm_id));

    // From ThreadsView (above first channel), Alt+Down lands on first channel without skipping it.
    state.selected_row = 0;
    assert!(state.is_threads_view_selected());
    state.move_sidebar_channel(1);
    assert_eq!(state.selected_row, first_ch_row);
    assert_eq!(state.selected_channel_id(), Some(dev_id));

    // From ThreadsView (above first channel), Alt+Up clamps to first channel.
    state.selected_row = 0;
    state.move_sidebar_channel(-1);
    assert_eq!(state.selected_row, first_ch_row);

    // From a section header between public channels and DMs, step to adjacent channel in direction.
    let dm_header_row = (first_ch_row..last_ch_row)
        .find(|&idx| matches!(state.sidebar_rows[idx], crate::state::SidebarRow::Header(_)))
        .ok_or("missing direct header")?;
    state.selected_row = dm_header_row;
    state.move_sidebar_channel(1);
    assert_eq!(state.selected_channel_id(), Some(dm_id));

    state.selected_row = dm_header_row;
    state.move_sidebar_channel(-1);
    assert_eq!(state.selected_channel_id(), Some(gen_id));
    Ok(())
}

#[test]
fn sidebar_mouse_wheel_clamps_at_top_and_bottom_boundaries()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;

    let (mut state, ..) = seeded_chat_state()?;
    let last = state.sidebar_rows.len() - 1;
    state.layout.set(crate::state::LayoutRegions {
        sidebar: Rect::new(0, 0, 28, 20),
        sidebar_list: Rect::new(0, 2, 28, 18),
        ..crate::state::LayoutRegions::default()
    });

    let scroll = |kind| {
        Action::Mouse(MouseEvent {
            kind,
            column: 5,
            row: 5,
            modifiers: Modifiers::NONE,
        })
    };

    // Scroll up at top stays at 0.
    state.selected_row = 0;
    reduce(&mut state, scroll(MouseEventKind::ScrollUp));
    assert_eq!(state.selected_row, 0);

    // Scroll down moves forward, and at bottom stays at len - 1.
    reduce(&mut state, scroll(MouseEventKind::ScrollDown));
    assert_eq!(state.selected_row, 1);

    state.selected_row = last;
    reduce(&mut state, scroll(MouseEventKind::ScrollDown));
    assert_eq!(state.selected_row, last);
    Ok(())
}

fn seeded_paginated_channels_state(
    count: usize,
) -> Result<(AppState, Vec<Uuid>), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.screen = Screen::Chat;
    state.load_status = crate::state::LoadStatus::Ready;
    state.focus = FocusPane::Sidebar;
    state.me = Some(serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(99),
        "user_id": 99,
        "username": "alice",
    }))?);
    let mut ids = Vec::with_capacity(count);
    for i in 1..=count {
        let id = Uuid::from_u128(10_000 + i as u128);
        let ch: Channel = serde_json::from_value(serde_json::json!({
            "id": id,
            "team_id": Uuid::from_u128(1),
            "type": "O",
            "display_name": format!("chan-{i:02}"),
            "name": format!("chan-{i:02}"),
        }))?;
        state.channels.push(ch);
        ids.push(id);
    }
    state.active_channel_id = Some(ids[0]);
    state.rebuild_sidebar();
    Ok((state, ids))
}

#[test]
fn sidebar_show_more_expands_on_enter_and_space_and_resets_on_collapse()
-> Result<(), Box<dyn std::error::Error>> {
    // 45 channels -> initially 15 visible + ShowMore(+30).
    let (mut state, ids) = seeded_paginated_channels_state(45)?;
    let show_more_pos = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::ShowMore { remaining: 30, .. }))
        .ok_or("missing initial ShowMore(+30)")?;
    state.selected_row = show_more_pos;

    // Background refresh preserves selection on ShowMore.
    state.rebuild_sidebar();
    assert_eq!(state.selected_show_more_section_id(), Some("channels"));

    // Enter expands by +20 (to 35), remaining = 10, focuses 16th channel (ids[15]).
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(effects.len(), 0);
    assert_eq!(state.selected_channel_id(), Some(ids[15]));
    let show_more_pos = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::ShowMore { remaining: 10, .. }))
        .ok_or("missing ShowMore(+10) after first expansion")?;

    // Space expands by another +20 (to 55 >= 45), removing ShowMore and focusing ids[35].
    state.selected_row = show_more_pos;
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char(' '), Modifiers::NONE)),
    );
    assert_eq!(effects.len(), 0);
    assert_eq!(state.selected_channel_id(), Some(ids[35]));
    assert!(
        !state
            .sidebar_rows
            .iter()
            .any(|r| matches!(r, crate::state::SidebarRow::ShowMore { .. }))
    );

    // Collapsing section resets its limit back to 15.
    let _ = state.set_sidebar_section_collapsed("channels", true);
    assert!(!state.sidebar_section_limits.contains_key("channels"));
    let _ = state.set_sidebar_section_collapsed("channels", false);
    assert!(
        state
            .sidebar_rows
            .iter()
            .any(|r| matches!(r, crate::state::SidebarRow::ShowMore { remaining: 30, .. }))
    );
    Ok(())
}

#[test]
fn sidebar_show_more_left_click_expands_and_focuses_first_revealed()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;

    let (mut state, ids) = seeded_paginated_channels_state(45)?;
    state.focus = FocusPane::Composer;
    let show_more_idx = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::ShowMore { .. }))
        .ok_or("missing ShowMore for click")?;
    let visual_row = crate::ui::sidebar_visual_index(&state.sidebar_rows, show_more_idx);
    state.layout.set(crate::state::LayoutRegions {
        sidebar: Rect::new(0, 0, 28, 30),
        sidebar_list: Rect::new(0, 2, 28, 28),
        sidebar_offset: 0,
        ..crate::state::LayoutRegions::default()
    });
    let click = Action::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 4,
        row: 2 + u16::try_from(visual_row)?,
        modifiers: Modifiers::NONE,
    });
    reduce(&mut state, click);
    assert_eq!(state.focus, FocusPane::Sidebar);
    assert_eq!(state.selected_channel_id(), Some(ids[15]));
    Ok(())
}

#[test]
fn sidebar_pagination_bypasses_unread_only_filter() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ids) = seeded_paginated_channels_state(25)?;
    for (idx, &id) in ids.iter().enumerate() {
        if idx >= 5 {
            state.channels[idx].total_msg_count = 3;
            state.channels[idx].total_msg_count_root = 3;
            state.members.insert(
                id,
                serde_json::from_value(serde_json::json!({
                    "channel_id": id,
                    "user_id": Uuid::from_u128(99),
                    "msg_count": 1,
                    "msg_count_root": 1,
                }))?,
            );
        }
    }
    state.sidebar_unread_only = true;
    state.rebuild_sidebar();
    assert!(
        !state
            .sidebar_rows
            .iter()
            .any(|r| matches!(r, crate::state::SidebarRow::ShowMore { .. }))
    );
    Ok(())
}

#[test]
fn sidebar_pagination_handles_alt_nav_select_by_id_and_workspace_switch()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ids) = seeded_paginated_channels_state(25)?;

    // Alt+Up / Alt+Down from trailing ShowMore clamps to last visible channel (ids[14]).
    let show_more_pos = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::ShowMore { .. }))
        .ok_or("missing ShowMore")?;
    state.selected_row = show_more_pos;
    state.move_sidebar_channel(1);
    assert_eq!(state.selected_channel_id(), Some(ids[14]));

    state.selected_row = show_more_pos;
    state.move_sidebar_channel(-1);
    assert_eq!(state.selected_channel_id(), Some(ids[14]));

    // select_channel_by_id reveals a channel hidden behind ShowMore.
    let hidden_id = ids[22];
    let selection = state.select_channel_by_id(hidden_id);
    assert!(selection.selected);
    assert_eq!(state.selected_channel_id(), Some(hidden_id));
    assert_eq!(
        state.sidebar_section_limits.get("channels").copied(),
        Some(23)
    );

    // Workspace switch clears sidebar_section_limits.
    let mut snapshot = clone_workspace_snapshot(&state)?;
    snapshot.channels.truncate(1);
    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation,
            snapshot: Box::new(snapshot),
        }),
    );
    assert!(state.sidebar_section_limits.is_empty());
    Ok(())
}

#[test]
fn sidebar_show_more_advances_past_contiguous_unread_channels()
-> Result<(), Box<dyn std::error::Error>> {
    // 40 channels: 0..15 read (within initial limit), 15..35 unread (always visible),
    // 35..40 read (hidden behind ShowMore(+5)).
    let (mut state, ids) = seeded_paginated_channels_state(40)?;
    for (idx, &id) in ids.iter().enumerate().take(35).skip(15) {
        state.channels[idx].total_msg_count = 3;
        state.channels[idx].total_msg_count_root = 3;
        state.members.insert(
            id,
            serde_json::from_value(serde_json::json!({
                "channel_id": id,
                "user_id": Uuid::from_u128(99),
                "msg_count": 1,
                "msg_count_root": 1,
            }))?,
        );
    }
    state.rebuild_sidebar();

    let show_more_pos = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::ShowMore { remaining: 5, .. }))
        .ok_or("missing ShowMore(+5)")?;
    state.selected_row = show_more_pos;

    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(effects.len(), 0);
    assert!(
        !state
            .sidebar_rows
            .iter()
            .any(|r| matches!(r, crate::state::SidebarRow::ShowMore { .. }))
    );
    assert_eq!(state.selected_channel_id(), Some(ids[35]));
    Ok(())
}

#[test]
fn reduced_motion_suppresses_decorative_ticks_and_freezes_spinner_and_gif_preview()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    state.reduced_motion = true;
    state.spinner_frame = 3;

    state.load_status = crate::state::LoadStatus::LoadingMessages;
    assert!(!state.needs_tick());
    reduce(&mut state, Action::Tick);
    assert_eq!(state.spinner_frame, 3);

    state.load_status = crate::state::LoadStatus::Ready;
    state.overlay = Overlay::Update(kerm_tui::UpdateModalState::checking());
    assert!(!state.needs_tick());

    let mut preview = crate::state::MediaPreviewState {
        request_id: 1,
        subdomain: kerm_chat_api::Subdomain::parse("team")?,
        gallery: Vec::new(),
        gallery_index: 0,
        title: "anim.gif".to_owned(),
        subtitle: String::new(),
        content: crate::state::MediaPreviewContent::Loading,
        open_file: None,
        open_url: None,
        text_cache: crate::state::MediaPreviewTextCache::default(),
    };
    state.overlay = Overlay::MediaPreview(Box::new(preview.clone()));
    assert!(!state.needs_tick());

    preview.content = sample_animated_preview_image();
    state.overlay = Overlay::MediaPreview(Box::new(preview));
    assert_eq!(state.animated_preview_frame(), None);
    Ok(())
}

#[test]
fn reduced_motion_preserves_functional_typing_and_debounce_ticks()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_chat_state()?;
    let ch_id = state.active_channel_id.ok_or("active channel")?;
    state.reduced_motion = true;
    state.spinner_frame = 3;

    state.typing.record(
        kerm_chat_core::typing::TypingScope::channel(ch_id),
        Uuid::from_u128(10),
    );
    assert!(state.needs_tick());
    reduce(&mut state, Action::Tick);
    assert_eq!(state.spinner_frame, 3);
    state.typing.clear();

    let mut search =
        crate::state::SearchModalState::open_search("deploy", &state.theme, &state.keymap.common);
    search.debounce_ticks = crate::state::SEARCH_DEBOUNCE_TICKS;
    state.overlay = Overlay::Search(Box::new(search));
    assert!(state.needs_tick());

    let mut info = crate::state::ChannelInfoModalState::open(
        ch_id,
        kerm_chat_core::channel_info::ChannelInfoTab::Members,
    );
    let mut add = crate::state::AddMemberPickerState::open(2);
    add.debounce_ticks = crate::state::ADD_MEMBER_DEBOUNCE_TICKS;
    info.add_member = Some(add);
    state.overlay = Overlay::ChannelInfo(Box::new(info));
    assert!(state.needs_tick());
    Ok(())
}
