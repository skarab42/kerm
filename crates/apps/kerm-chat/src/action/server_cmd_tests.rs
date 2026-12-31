//! TEA unit tests for server slash-command routing, responses, failures, and `/leave` fallback.

use std::collections::{HashMap, HashSet};

use kerm_chat_api::models::{
    channel::Channel,
    command::{CommandResponse, CommandResponseType},
    post::Post,
    server::Server,
    user::{CurrentUser, PresenceState},
};
use kerm_chat_core::{
    command::ServerCommand,
    loader::{ChannelsRefreshSnapshot, UnreadThreadsTotals},
};
use kerm_tui::{
    ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers},
};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    Action, Effect, MediaEffect, PostEffect, QueryEffect, SessionEffect, StatusEffect,
    WorkspaceAction, WorkspaceSnapshot, params::ExecuteCommandParams, reduce,
};
use crate::state::{AppState, BannerKind, MainView, Overlay};

fn type_and_enter(state: &mut AppState, text: &str) -> Vec<Effect> {
    state.composer.insert_str(text);
    reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    )
}

fn srv_cmd(name: &str, hint: &str) -> ServerCommand {
    ServerCommand {
        name: name.to_owned(),
        hint: hint.to_owned(),
        description: String::new(),
    }
}

fn seeded_state() -> Result<(AppState, Uuid, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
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
    let team_id = srv.effective_team_id();
    let (gen_id, dev_id) = (ch_gen.id, ch_dev.id);
    state.servers = vec![srv];
    state.active_server_idx = 0;
    state.me = Some(me);
    state.channels = vec![ch_gen, ch_dev];
    state.active_channel_id = Some(gen_id);
    state.rebuild_sidebar();
    Ok((state, team_id, gen_id, dev_id))
}

fn empty_refresh(channels: Vec<Channel>) -> ChannelsRefreshSnapshot {
    ChannelsRefreshSnapshot {
        channels,
        members: Vec::new(),
        categories: Vec::new(),
        category_order: Vec::new(),
        users: Vec::new(),
        statuses: HashMap::new(),
        unread_threads_totals: UnreadThreadsTotals::default(),
    }
}

#[test]
fn workspace_load_filters_tui_colliding_server_commands() -> Result<(), serde_json::Error> {
    let (mut state, _, _, _) = seeded_state()?;
    let snapshot = WorkspaceSnapshot {
        servers: state.servers.clone(),
        active_server_idx: 0,
        me: state
            .me
            .clone()
            .ok_or_else(|| serde_json::Error::io(std::io::Error::other("missing current user")))?,
        channels: state.channels.clone(),
        members: Vec::new(),
        categories: Vec::new(),
        category_order: Vec::new(),
        users: Vec::new(),
        statuses: HashMap::new(),
        unread_threads_totals: UnreadThreadsTotals::default(),
        drafts: Vec::new(),
        scheduled_posts: Vec::new(),
        flagged_post_ids: HashSet::new(),
        custom_emojis: Vec::new(),
        server_commands: vec![
            srv_cmd("giphy", "[query]"),
            srv_cmd("header", "[text]"),
            srv_cmd("theme", ""),
            srv_cmd("keymap", ""),
            srv_cmd("mouse", ""),
        ],
        reminder_custom_date: true,
        sidebar_categories_limit: None,
        show_unread_section: false,
        hidden_conversations: kerm_chat_core::sidebar::HiddenConversations::default(),
        collapse_previews: false,
        max_post_size: kerm_chat_core::DEFAULT_MAX_POST_SIZE,
        has_image_proxy: false,
        active_conferences: Vec::new(),
    };
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation,
            snapshot: Box::new(snapshot),
        }),
    );
    let names: Vec<&str> = state
        .server_commands
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(names, vec!["giphy"]);
    Ok(())
}

#[test]
fn submission_routes_server_and_local_quick_commands() -> Result<(), serde_json::Error> {
    let (mut state, team_id, gen_id, _) = seeded_state()?;
    let subdomain = state
        .active_server()
        .map(|s| s.name.clone())
        .ok_or_else(|| serde_json::Error::io(std::io::Error::other("missing server")))?;
    let me_id = state.me.as_ref().map_or_default(|m| m.id);

    let effects = type_and_enter(&mut state, "/giphy cats");
    assert_eq!(
        effects,
        vec![Effect::Post(PostEffect::ExecuteCommand(
            ExecuteCommandParams {
                generation: state.workspace_generation,
                subdomain,
                team_id,
                channel_id: gen_id,
                root_id: None,
                command: "/giphy cats".to_owned(),
                command_name: "/giphy".to_owned(),
            },
        ))]
    );

    let poll_effects = type_and_enter(&mut state, "/poll Lunch?");
    assert!(matches!(
        poll_effects.as_slice(),
        [Effect::Post(PostEffect::ExecuteCommand(p))] if p.command_name == "/poll"
    ));

    let online_effects = type_and_enter(&mut state, "/online");
    assert!(online_effects.iter().any(|e| matches!(
        e,
        Effect::Status(StatusEffect::Update {
            user_id,
            status: PresenceState::Online,
            ..
        }) if *user_id == me_id
    )));

    let _ = type_and_enter(&mut state, "/shortcuts");
    assert!(matches!(state.overlay, Overlay::Help));
    Ok(())
}

#[test]
fn submission_blocks_bare_slash_and_web_only_commands_locally() -> Result<(), serde_json::Error> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _, _) = seeded_state()?;

    assert_eq!(type_and_enter(&mut state, "/"), []);
    assert_eq!(
        state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
        Some((BannerKind::Error, t!("cmd.unknown", cmd = "/").as_ref()))
    );

    for cmd in ["/settings", "/collapse", "/EXPAND"] {
        assert_eq!(type_and_enter(&mut state, cmd), []);
        assert_eq!(
            state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
            Some((BannerKind::Error, t!("cmd.web_only", cmd = cmd).as_ref()))
        );
    }
    Ok(())
}

#[test]
fn command_executed_injects_ephemeral_post_and_refreshes_channels() -> Result<(), serde_json::Error>
{
    let (mut state, team_id, gen_id, _) = seeded_state()?;
    let generation = state.workspace_generation;

    let effects = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandExecuted {
            generation,
            channel_id: gen_id,
            root_id: None,
            command_name: "/reminders".to_owned(),
            response: Box::new(CommandResponse {
                response_type: Some(CommandResponseType::Ephemeral),
                text: "  Hello \x1b[31mworld\x1b[0m  ".to_owned(),
                username: "kChat".to_owned(),
                ..CommandResponse::default()
            }),
        }),
    );
    assert!(state.banner.is_none());
    assert_eq!(state.stream.buffer.posts.len(), 1);
    let post = &state.stream.buffer.posts[0];
    assert!(post.is_ephemeral());
    assert_eq!(post.channel_id, gen_id);
    assert_eq!(post.root_id, None);
    assert_eq!(post.author_override(), Some("kChat"));
    assert_eq!(post.message, "  Hello \x1b[31mworld\x1b[0m  ");
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::RefreshChannels { team_id: tid, .. }) if *tid == team_id
    )));

    let stale_effects = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandExecuted {
            generation: generation + 99,
            channel_id: gen_id,
            root_id: None,
            command_name: "/reminders".to_owned(),
            response: Box::new(CommandResponse {
                response_type: Some(CommandResponseType::Ephemeral),
                text: "Ignored".to_owned(),
                ..CommandResponse::default()
            }),
        }),
    );
    assert_eq!(stale_effects, []);
    assert_eq!(state.stream.buffer.posts.len(), 1);
    assert!(state.banner.is_none());
    Ok(())
}

#[test]
fn command_executed_handles_goto_location_without_opening_browser() -> Result<(), serde_json::Error>
{
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, gen_id, _) = seeded_state()?;
    let generation = state.workspace_generation;

    let goto_effects = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandExecuted {
            generation,
            channel_id: gen_id,
            root_id: None,
            command_name: "/open".to_owned(),
            response: Box::new(CommandResponse {
                // ANSI-only text must sanitize to empty and fall through to goto_location:
                text: "\x1b[31m\x1b[0m".to_owned(),
                goto_location: "https://example.test/redirect".to_owned(),
                ..CommandResponse::default()
            }),
        }),
    );
    assert_eq!(
        state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
        Some((
            BannerKind::Info,
            t!("cmd.server_goto", url = "https://example.test/redirect").as_ref()
        ))
    );
    assert!(
        !goto_effects
            .iter()
            .any(|e| matches!(e, Effect::Media(MediaEffect::OpenUrl(_))))
    );
    Ok(())
}

#[test]
fn command_executed_handles_dialog_and_silent_responses() -> Result<(), serde_json::Error> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, gen_id, _) = seeded_state()?;
    let generation = state.workspace_generation;

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandExecuted {
            generation,
            channel_id: gen_id,
            root_id: None,
            command_name: "/poll".to_owned(),
            response: Box::new(CommandResponse {
                trigger_id: "trig-123".to_owned(),
                ..CommandResponse::default()
            }),
        }),
    );
    assert_eq!(
        state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
        Some((
            BannerKind::Info,
            t!("cmd.server_dialog_unsupported", cmd = "/poll").as_ref()
        ))
    );

    state.clear_banner();
    let silent = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandExecuted {
            generation,
            channel_id: gen_id,
            root_id: None,
            command_name: "/header".to_owned(),
            response: Box::new(CommandResponse::default()),
        }),
    );
    assert!(state.banner.is_none());
    assert!(
        silent
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
    Ok(())
}

#[test]
fn command_failed_maps_not_found_generic_and_stale_errors() -> Result<(), serde_json::Error> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _, _) = seeded_state()?;
    let generation = state.workspace_generation;

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandFailed {
            generation,
            command_name: "/nope".to_owned(),
            not_found: true,
            message: String::new(),
        }),
    );
    assert_eq!(
        state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
        Some((BannerKind::Error, t!("cmd.unknown", cmd = "/nope").as_ref()))
    );

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandFailed {
            generation,
            command_name: "/leave".to_owned(),
            not_found: false,
            message: "Cannot leave default channel".to_owned(),
        }),
    );
    assert_eq!(
        state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
        Some((
            BannerKind::Error,
            t!(
                "cmd.server_failed",
                cmd = "/leave",
                detail = "Cannot leave default channel"
            )
            .as_ref()
        ))
    );

    state.clear_banner();
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandFailed {
            generation: generation + 1,
            command_name: "/leave".to_owned(),
            not_found: false,
            message: "stale".to_owned(),
        }),
    );
    assert!(state.banner.is_none());
    Ok(())
}

#[test]
fn channels_refreshed_falls_back_to_remaining_channel_after_leave() -> Result<(), serde_json::Error>
{
    let (mut state, _, gen_id, dev_id) = seeded_state()?;
    assert_eq!(state.active_channel_id, Some(gen_id));

    let remaining_dev = state
        .channels
        .iter()
        .find(|c| c.id == dev_id)
        .cloned()
        .ok_or_else(|| serde_json::Error::io(std::io::Error::other("missing dev channel")))?;
    let generation = state.workspace_generation;
    let effects = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ChannelsRefreshed {
            generation,
            snapshot: Box::new(empty_refresh(vec![remaining_dev])),
        }),
    );

    assert_eq!(state.active_channel_id, Some(dev_id));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::WatchChannel { channel_id, .. }) if *channel_id == dev_id
    )));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == dev_id
    )));

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ChannelsRefreshed {
            generation,
            snapshot: Box::new(empty_refresh(Vec::new())),
        }),
    );
    assert_eq!(state.active_channel_id, None);
    Ok(())
}

fn thread_root_post(post_id: Uuid, channel_id: Uuid) -> Result<Post, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "id": post_id,
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(10),
        "message": "Thread root",
        "create_at": 1_000_u64
    }))
}

#[test]
fn handle_unknown_command_propagates_thread_target_across_channels() -> Result<(), serde_json::Error>
{
    let (mut state, team_id, gen_id, dev_id) = seeded_state()?;
    let subdomain = state
        .active_server()
        .map(|s| s.name.clone())
        .ok_or_else(|| serde_json::Error::io(std::io::Error::other("missing server")))?;
    let root_id = Uuid::from_u128(0xdead_beef);
    state.active_channel_id = Some(gen_id);
    state.main_view = MainView::Threads;

    let effects = super::server_cmd::handle_unknown_command(
        &mut state,
        Some((dev_id, Some(root_id))),
        "/shrug hello",
        "/shrug".to_owned(),
    );
    assert_eq!(
        effects,
        vec![Effect::Post(PostEffect::ExecuteCommand(
            ExecuteCommandParams {
                generation: state.workspace_generation,
                subdomain,
                team_id,
                channel_id: dev_id,
                root_id: Some(root_id),
                command: "/shrug hello".to_owned(),
                command_name: "/shrug".to_owned(),
            },
        ))]
    );

    assert_eq!(
        super::server_cmd::handle_unknown_command(
            &mut state,
            None,
            "/shrug hello",
            "/shrug".to_owned(),
        ),
        []
    );
    Ok(())
}

fn thread_banner_cases() -> [(&'static str, CommandResponse, String); 2] {
    [
        (
            "/open",
            CommandResponse {
                goto_location: "https://example.test/thread".to_owned(),
                ..CommandResponse::default()
            },
            t!("cmd.server_goto", url = "https://example.test/thread").into_owned(),
        ),
        (
            "/poll",
            CommandResponse {
                trigger_id: "trig-thread".to_owned(),
                ..CommandResponse::default()
            },
            t!("cmd.server_dialog_unsupported", cmd = "/poll").into_owned(),
        ),
    ]
}

#[test]
fn command_executed_with_root_id_matches_open_thread_in_threads_view()
-> Result<(), serde_json::Error> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, team_id, gen_id, dev_id) = seeded_state()?;
    let generation = state.workspace_generation;
    let root_id = Uuid::from_u128(0x1111);

    // Active channel is `gen_id`, while Threads view has a `dev_id` thread open.
    state.active_channel_id = Some(gen_id);
    state.main_view = MainView::Threads;
    let _ = state.open_thread(dev_id, thread_root_post(root_id, dev_id)?);

    for (cmd, response, expected) in thread_banner_cases() {
        state.clear_banner();
        let effects = reduce(
            &mut state,
            Action::Workspace(WorkspaceAction::CommandExecuted {
                generation,
                channel_id: dev_id,
                root_id: Some(root_id),
                command_name: cmd.to_owned(),
                response: Box::new(response),
            }),
        );
        assert_eq!(
            state.banner.as_ref().map(|b| (b.kind, b.text.as_str())),
            Some((BannerKind::Info, expected.as_str()))
        );
        assert!(effects.iter().any(|e| matches!(
            e,
            Effect::Query(QueryEffect::RefreshChannels { team_id: tid, .. }) if *tid == team_id
        )));
    }
    Ok(())
}

#[test]
fn command_executed_with_root_id_injects_thread_ephemeral_post() -> Result<(), serde_json::Error> {
    let (mut state, team_id, gen_id, dev_id) = seeded_state()?;
    let generation = state.workspace_generation;
    let root_id = Uuid::from_u128(0x1111);

    state.active_channel_id = Some(gen_id);
    state.main_view = MainView::Threads;
    let _ = state.open_thread(dev_id, thread_root_post(root_id, dev_id)?);

    let effects = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandExecuted {
            generation,
            channel_id: dev_id,
            root_id: Some(root_id),
            command_name: "/reminders".to_owned(),
            response: Box::new(CommandResponse {
                response_type: Some(CommandResponseType::Ephemeral),
                text: "Thread ephemeral".to_owned(),
                ..CommandResponse::default()
            }),
        }),
    );
    assert!(state.banner.is_none());
    assert!(state.stream.buffer.posts.is_empty());
    let thread_posts = state
        .thread
        .as_deref()
        .map(|t| &t.stream.buffer.posts)
        .ok_or_else(|| serde_json::Error::io(std::io::Error::other("missing open thread")))?;
    assert_eq!(thread_posts.len(), 2);
    assert!(thread_posts[1].is_ephemeral());
    assert_eq!(thread_posts[1].root_id, Some(root_id));
    assert_eq!(thread_posts[1].message, "Thread ephemeral");
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::RefreshChannels { team_id: tid, .. }) if *tid == team_id
    )));
    Ok(())
}

#[test]
fn command_executed_with_root_id_suppresses_banner_when_thread_switched_or_closed()
-> Result<(), serde_json::Error> {
    let (mut state, _, _, dev_id) = seeded_state()?;
    let generation = state.workspace_generation;
    let (root_id, other_root_id) = (Uuid::from_u128(0x1111), Uuid::from_u128(0x2222));

    let _ = state.open_thread(dev_id, thread_root_post(other_root_id, dev_id)?);
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandExecuted {
            generation,
            channel_id: dev_id,
            root_id: Some(root_id),
            command_name: "/reminders".to_owned(),
            response: Box::new(CommandResponse {
                response_type: Some(CommandResponseType::Ephemeral),
                text: "Stale thread".to_owned(),
                ..CommandResponse::default()
            }),
        }),
    );
    assert!(state.banner.is_none());
    assert_eq!(
        state.thread.as_deref().map(|t| t.stream.buffer.posts.len()),
        Some(1)
    );

    state.close_thread();
    state.active_channel_id = Some(dev_id);
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandExecuted {
            generation,
            channel_id: dev_id,
            root_id: Some(root_id),
            command_name: "/reminders".to_owned(),
            response: Box::new(CommandResponse {
                response_type: Some(CommandResponseType::Ephemeral),
                text: "Closed thread".to_owned(),
                ..CommandResponse::default()
            }),
        }),
    );
    assert!(state.banner.is_none());
    assert!(state.stream.buffer.posts.is_empty());
    Ok(())
}

#[test]
fn command_executed_suppresses_banner_in_mismatched_main_views() -> Result<(), serde_json::Error> {
    let (mut state, _, gen_id, dev_id) = seeded_state()?;
    let generation = state.workspace_generation;
    let root_id = Uuid::from_u128(0x3333);

    // Thread command response is suppressed while viewing Drafts even if the matching thread is open.
    let _ = state.open_thread(dev_id, thread_root_post(root_id, dev_id)?);
    state.main_view = MainView::Drafts;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandExecuted {
            generation,
            channel_id: dev_id,
            root_id: Some(root_id),
            command_name: "/reminders".to_owned(),
            response: Box::new(CommandResponse {
                response_type: Some(CommandResponseType::Ephemeral),
                text: "Hidden by drafts".to_owned(),
                ..CommandResponse::default()
            }),
        }),
    );
    assert!(state.banner.is_none());
    assert_eq!(
        state.thread.as_deref().map(|t| t.stream.buffer.posts.len()),
        Some(1)
    );

    // Channel command response is suppressed while viewing Threads even if active_channel_id matches.
    state.active_channel_id = Some(gen_id);
    state.main_view = MainView::Threads;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CommandExecuted {
            generation,
            channel_id: gen_id,
            root_id: None,
            command_name: "/reminders".to_owned(),
            response: Box::new(CommandResponse {
                response_type: Some(CommandResponseType::Ephemeral),
                text: "Hidden by threads".to_owned(),
                ..CommandResponse::default()
            }),
        }),
    );
    assert!(state.banner.is_none());
    assert!(state.stream.buffer.posts.is_empty());
    Ok(())
}
