//! Unit and `TestBackend` UI tests for Slice 2 DM/GM hide/close, auto-unhide, and Pusher sync.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::{
    channel::Channel,
    post::Post,
    server::Server,
    user::{CurrentUser, User},
};
use kerm_chat_core::sidebar::{
    DIRECT_CHANNEL_SHOW_CATEGORY, GROUP_CHANNEL_SHOW_CATEGORY, SidebarMenuAction,
};
use kerm_chat_rt::{EventScope, RealtimeEvent};
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend};
use uuid::Uuid;

use super::{
    Action, DmAction, Effect, QueryEffect, params::SetConversationVisibilityParams, reduce,
};
use crate::{
    keymap::{ChatKeymap, ChatSidebarAction},
    state::{AppState, BannerKind, FocusPane, Overlay, SidebarRow},
};

const ME_UUID: Uuid = Uuid::from_u128(10);
const ALICE_UUID: Uuid = Uuid::from_u128(11);
const GENERAL_UUID: Uuid = Uuid::from_u128(100);
const DM_ALICE_UUID: Uuid = Uuid::from_u128(101);
const GM_TEAM_UUID: Uuid = Uuid::from_u128(102);

fn press(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    reduce(state, Action::Key(KeyEvent::new(code, KeyModifiers::NONE)))
}

fn submit_command(state: &mut AppState, cmd: &str) -> Vec<Effect> {
    state.focus = FocusPane::Composer;
    for ch in cmd.chars() {
        let _ = press(state, KeyCode::Char(ch));
    }
    press(state, KeyCode::Enter)
}

fn json_channel(
    id: Uuid,
    kind: &str,
    name: &str,
    display_name: &str,
) -> Result<Channel, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "team_id": Uuid::from_u128(1),
        "type": kind,
        "display_name": display_name,
        "name": name,
    }))
}

fn find_visibility_effect(effects: &[Effect]) -> Option<&SetConversationVisibilityParams> {
    effects.iter().find_map(|e| match e {
        Effect::Query(QueryEffect::SetConversationVisibility(p)) => Some(p),
        _ => None,
    })
}

fn setup_state() -> Result<AppState, serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Charm);
    state.servers = vec![serde_json::from_value::<Server>(serde_json::json!({
        "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme"
    }))?];
    state.me = Some(serde_json::from_value::<CurrentUser>(serde_json::json!({
        "id": ME_UUID, "user_id": 1, "username": "me"
    }))?);
    state.users.insert(
        ALICE_UUID,
        serde_json::from_value::<User>(serde_json::json!({
            "id": ALICE_UUID, "username": "alice", "nickname": "Alice"
        }))?,
    );
    state.channels = vec![
        json_channel(GENERAL_UUID, "O", "general", "General")?,
        json_channel(DM_ALICE_UUID, "D", &format!("{ME_UUID}__{ALICE_UUID}"), "")?,
        json_channel(GM_TEAM_UUID, "G", "gm-hash-1", "alice, bob")?,
    ];
    state.active_channel_id = Some(GENERAL_UUID);
    state.rebuild_sidebar();
    Ok(state)
}

fn select_sidebar_channel(state: &mut AppState, channel_id: Uuid) -> Result<(), &'static str> {
    let pos = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, SidebarRow::Channel(e) if e.channel.id == channel_id))
        .ok_or("channel not found in sidebar_rows")?;
    state.selected_row = pos;
    state.focus = FocusPane::Sidebar;
    Ok(())
}

#[test]
fn close_active_dm_falls_back_closes_thread_and_emits_direct_channel_show()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;
    state.active_channel_id = Some(DM_ALICE_UUID);
    let root_post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(999), "channel_id": DM_ALICE_UUID,
        "user_id": ALICE_UUID, "message": "root", "create_at": 1_700_000_000_000_u64
    }))?;
    let _ = state.open_thread(DM_ALICE_UUID, root_post);

    let effects = submit_command(&mut state, "/close");
    assert!(!state.has_channel_entry(DM_ALICE_UUID));
    assert_eq!(state.active_channel_id, Some(GENERAL_UUID));
    assert!(state.thread.is_none());

    let vis = find_visibility_effect(&effects).ok_or("expected SetConversationVisibility")?;
    assert_eq!(vis.channel_id, DM_ALICE_UUID);
    assert!(!vis.visible);
    assert_eq!(vis.preference.user_id, ME_UUID);
    assert_eq!(vis.preference.category, DIRECT_CHANNEL_SHOW_CATEGORY);
    assert_eq!(vis.preference.name, ALICE_UUID.to_string());
    assert_eq!(vis.preference.value, "false");

    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Dm(DmAction::ConversationVisibilityUpdated {
            generation,
            visible: false,
            label: vis.label.clone(),
        }),
    );
    assert!(matches!(
        &state.banner,
        Some(b) if b.kind == BannerKind::Info && b.text.contains("Alice")
    ));
    Ok(())
}

#[test]
fn close_gm_via_sidebar_shortcut_emits_group_channel_show_and_rolls_back_on_failure()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;

    select_sidebar_channel(&mut state, GM_TEAM_UUID)?;
    let effects = press(&mut state, KeyCode::Char('x'));
    assert!(!state.has_channel_entry(GM_TEAM_UUID));

    let vis = find_visibility_effect(&effects).ok_or("expected SetConversationVisibility")?;
    assert_eq!(vis.channel_id, GM_TEAM_UUID);
    assert!(!vis.visible);
    assert_eq!(vis.preference.category, GROUP_CHANNEL_SHOW_CATEGORY);
    assert_eq!(vis.preference.name, GM_TEAM_UUID.to_string());
    assert_eq!(vis.preference.value, "false");

    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Dm(DmAction::ConversationVisibilityFailed {
            generation,
            channel_id: GM_TEAM_UUID,
            visible: false,
            message: "network error".to_owned(),
        }),
    );
    assert!(state.has_channel_entry(GM_TEAM_UUID));
    assert!(matches!(
        &state.banner,
        Some(b) if b.kind == BannerKind::Error && b.text == "network error"
    ));
    Ok(())
}

#[test]
fn close_command_rejects_public_channel_while_sidebar_x_is_noop()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;

    state.active_channel_id = Some(GENERAL_UUID);
    let effects = submit_command(&mut state, "/close");
    assert!(find_visibility_effect(&effects).is_none());
    assert!(state.has_channel_entry(GENERAL_UUID));
    assert!(matches!(
        &state.banner,
        Some(b) if b.kind == BannerKind::Error && b.text.contains("direct and group")
    ));

    state.clear_banner();
    select_sidebar_channel(&mut state, GENERAL_UUID)?;
    let sidebar_fx = press(&mut state, KeyCode::Char('x'));
    assert_eq!(sidebar_fx, []);
    assert!(state.banner.is_none());
    assert!(state.has_channel_entry(GENERAL_UUID));
    Ok(())
}

#[test]
fn reopening_hidden_dm_via_msg_auto_unhides_and_failure_keeps_visible()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;
    state
        .hidden_conversations
        .set_direct_peer_hidden(ALICE_UUID, true);
    state.rebuild_sidebar();
    assert!(!state.has_channel_entry(DM_ALICE_UUID));

    let effects = submit_command(&mut state, "/msg @alice");
    assert!(state.has_channel_entry(DM_ALICE_UUID));
    assert_eq!(state.active_channel_id, Some(DM_ALICE_UUID));
    let unhide = find_visibility_effect(&effects).ok_or("expected auto-unhide effect")?;
    assert_eq!(unhide.channel_id, DM_ALICE_UUID);
    assert!(unhide.visible);
    assert_eq!(unhide.preference.value, "true");

    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Dm(DmAction::ConversationVisibilityFailed {
            generation,
            channel_id: DM_ALICE_UUID,
            visible: true,
            message: "temporary failure".to_owned(),
        }),
    );
    assert!(state.has_channel_entry(DM_ALICE_UUID));
    Ok(())
}

#[test]
fn incoming_realtime_post_on_hidden_gm_auto_unhides() -> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;
    state
        .hidden_conversations
        .set_group_channel_hidden(GM_TEAM_UUID, true);
    state.rebuild_sidebar();
    assert!(!state.has_channel_entry(GM_TEAM_UUID));

    let generation = state.workspace_generation;
    let post_payload = serde_json::json!({
        "post": {
            "id": Uuid::from_u128(500), "channel_id": GM_TEAM_UUID,
            "user_id": ALICE_UUID, "message": "ping", "create_at": 1_700_000_000_000_u64
        }
    });
    let rt_fx = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Posts,
                channel: Some("private-user.1".to_owned()),
                event_name: "posted".to_owned(),
                data: Some(post_payload),
            },
        },
    );
    assert!(state.has_channel_entry(GM_TEAM_UUID));
    let unhide = find_visibility_effect(&rt_fx).ok_or("expected GM auto-unhide effect")?;
    assert_eq!(unhide.channel_id, GM_TEAM_UUID);
    assert!(unhide.visible && unhide.preference.value == "true");
    Ok(())
}

#[test]
fn realtime_preference_events_sync_hidden_conversations_live()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;
    let generation = state.workspace_generation;

    state.active_channel_id = Some(DM_ALICE_UUID);
    let hide_pref = serde_json::json!({
        "user_id": ME_UUID,
        "category": DIRECT_CHANNEL_SHOW_CATEGORY,
        "name": ALICE_UUID.to_string(),
        "value": "false"
    });
    let _ = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Channels,
                channel: Some("private-user.1".to_owned()),
                event_name: "preference_changed".to_owned(),
                data: Some(serde_json::json!({ "preference": hide_pref.to_string() })),
            },
        },
    );
    assert!(!state.has_channel_entry(DM_ALICE_UUID));
    assert_eq!(state.active_channel_id, Some(GENERAL_UUID));

    let _ = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Channels,
                channel: Some("private-user.1".to_owned()),
                event_name: "preferences_deleted".to_owned(),
                data: Some(serde_json::json!({ "preferences": [hide_pref] })),
            },
        },
    );
    assert!(state.has_channel_entry(DM_ALICE_UUID));
    Ok(())
}

#[test]
fn sidebar_actions_modal_renders_close_conversation_with_x_hint_on_dm_and_gm()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    for preset in kerm_tui::KeymapPreset::ALL {
        let km = ChatKeymap::from_preset(*preset);
        assert_eq!(
            km.sidebar
                .primary_key(ChatSidebarAction::CloseConversation)
                .as_deref(),
            Some("x")
        );
    }

    let mut state = setup_state()?;
    for target_id in [DM_ALICE_UUID, GM_TEAM_UUID] {
        select_sidebar_channel(&mut state, target_id)?;
        let _ = press(&mut state, KeyCode::Char('a'));
        assert!(matches!(
            &state.overlay,
            Overlay::SidebarActions(m)
                if m.actions.contains(&SidebarMenuAction::CloseConversation)
        ));

        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend)?;
        terminal.draw(|frame| crate::ui::draw(frame, &state))?;
        let rendered: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect();
        assert!(rendered.contains("Close conversation"));
        assert!(rendered.contains(" x"));
        assert!(!rendered.contains("[x]"));
        state.dismiss_overlay();
    }
    Ok(())
}

#[test]
fn realtime_preference_event_preserves_unjoined_preview() -> Result<(), Box<dyn std::error::Error>>
{
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;
    let preview_id = Uuid::from_u128(777);
    let preview_ch = json_channel(preview_id, "O", "announcements", "Announcements")?;
    state.preview_channel = Some(preview_ch);
    state.active_channel_id = Some(preview_id);
    assert!(state.is_previewing_channel());

    let pref = serde_json::json!({
        "user_id": ME_UUID,
        "category": "sidebar_settings",
        "name": "show_unread_section",
        "value": "true"
    });
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Channels,
                channel: Some("private-user.1".to_owned()),
                event_name: "preference_changed".to_owned(),
                data: Some(serde_json::json!({ "preference": pref.to_string() })),
            },
        },
    );
    assert!(state.is_previewing_channel());
    assert_eq!(state.active_channel_id, Some(preview_id));
    assert!(state.show_unread_section);
    Ok(())
}

#[test]
fn realtime_preference_hide_closes_stale_thread_on_non_active_dm()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_state()?;
    state.active_channel_id = Some(GENERAL_UUID);
    let root_post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(888), "channel_id": DM_ALICE_UUID,
        "user_id": ALICE_UUID, "message": "root", "create_at": 1_700_000_000_000_u64
    }))?;
    let _ = state.open_thread(DM_ALICE_UUID, root_post);
    state.focus = FocusPane::ThreadComposer;

    let hide_pref = serde_json::json!({
        "user_id": ME_UUID,
        "category": DIRECT_CHANNEL_SHOW_CATEGORY,
        "name": ALICE_UUID.to_string(),
        "value": "false"
    });
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Channels,
                channel: Some("private-user.1".to_owned()),
                event_name: "preference_changed".to_owned(),
                data: Some(serde_json::json!({ "preference": hide_pref.to_string() })),
            },
        },
    );
    assert!(!state.has_channel_entry(DM_ALICE_UUID));
    assert!(state.thread.is_none());
    assert_eq!(state.focus, FocusPane::Composer);
    assert_eq!(state.active_channel_id, Some(GENERAL_UUID));
    Ok(())
}
