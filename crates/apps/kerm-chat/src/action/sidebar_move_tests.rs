//! Deterministic action and `TestBackend` rendering tests for interactive sidebar Move/Reorder mode.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::models::{
    channel::{Channel, ChannelCategory, ChannelMember},
    server::Server,
    user::CurrentUser,
};
use kerm_chat_core::{
    loader::{ChannelsRefreshSnapshot, UnreadThreadsTotals},
    sidebar::{SidebarMenuAction, SidebarMoveSession, SidebarMoveTarget},
};
use kerm_tui::{KeymapPreset, ThemePreset};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, PostEffect, QueryEffect, WorkspaceAction, params::CategoriesUpdateOrigin,
    reduce,
};
use crate::state::{AppState, FocusPane, LoadStatus, Overlay, SidebarRow};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn shift_key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::SHIFT)
}

fn ctrl_key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::CONTROL)
}

struct TestWorkspace {
    state: AppState,
    ch_ops_a: Uuid,
    ch_ops_b: Uuid,
    ch_gen: Uuid,
    dm_alice: Uuid,
}

fn setup_workspace() -> Result<TestWorkspace, serde_json::Error> {
    let mut state = AppState::new(ThemePreset::default());
    state.load_status = LoadStatus::Ready;
    state.focus = FocusPane::Sidebar;
    let me_id = Uuid::from_u128(1);
    let team_id = Uuid::from_u128(10);
    state.me = Some(serde_json::from_value::<CurrentUser>(json!({
        "id": me_id, "user_id": 1, "username": "me", "first_name": "Me", "last_name": ""
    }))?);
    state.servers = vec![serde_json::from_value::<Server>(json!({
        "id": team_id, "name": "acme", "display_name": "Acme", "team_id": team_id
    }))?];

    let ch_ops_a = Uuid::from_u128(101);
    let ch_ops_b = Uuid::from_u128(102);
    let ch_gen = Uuid::from_u128(103);
    let dm_alice = Uuid::from_u128(104);

    state.channels = vec![
        serde_json::from_value::<Channel>(json!({
            "id": ch_ops_a, "team_id": team_id, "type": "O", "display_name": "Alpha", "name": "alpha"
        }))?,
        serde_json::from_value::<Channel>(json!({
            "id": ch_ops_b, "team_id": team_id, "type": "O", "display_name": "Beta", "name": "beta"
        }))?,
        serde_json::from_value::<Channel>(json!({
            "id": ch_gen, "team_id": team_id, "type": "O", "display_name": "General", "name": "general"
        }))?,
        serde_json::from_value::<Channel>(json!({
            "id": dm_alice, "team_id": team_id, "type": "D", "display_name": "Alice", "name": "alice"
        }))?,
    ];
    state.categories = serde_json::from_value::<Vec<ChannelCategory>>(json!([
        {"id": "fav_1", "type": "favorites", "display_name": "Favorites", "channel_ids": [], "sorting": "manual"},
        {"id": "cat_ops", "type": "custom", "display_name": "Ops", "channel_ids": [ch_ops_a, ch_ops_b], "sorting": "manual"},
        {"id": "ch_1", "type": "channels", "display_name": "Channels", "channel_ids": [ch_gen], "sorting": ""},
        {"id": "dm_1", "type": "direct_messages", "display_name": "Direct Messages", "channel_ids": [dm_alice], "sorting": ""}
    ]))?;
    state.category_order = vec![
        "fav_1".to_owned(),
        "cat_ops".to_owned(),
        "ch_1".to_owned(),
        "dm_1".to_owned(),
    ];
    state.rebuild_sidebar();
    Ok(TestWorkspace {
        state,
        ch_ops_a,
        ch_ops_b,
        ch_gen,
        dm_alice,
    })
}

fn select_header(state: &mut AppState, section_id: &str) {
    state.select_sidebar_section_header(section_id);
    assert_eq!(state.selected_section_id(), Some(section_id));
}

fn render_to_string(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<String, std::convert::Infallible> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| crate::ui::draw(frame, state))?;
    let buf = terminal.backend().buffer();
    let mut lines = Vec::with_capacity(usize::from(height));
    for y in 0..height {
        let mut line = String::with_capacity(usize::from(width));
        for x in 0..width {
            line.push_str(buf[(x, y)].symbol());
        }
        lines.push(line);
    }
    Ok(lines.join("\n"))
}

#[test]
fn shift_arrow_enters_move_mode_swallows_non_move_keys_and_noop_commits_zero_calls()
-> Result<(), serde_json::Error> {
    let mut ws = setup_workspace()?;
    assert!(ws.state.select_channel_by_id(ws.ch_ops_a).selected);
    assert_eq!(
        reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Down))),
        Vec::new()
    );
    assert!(ws.state.sidebar_move.is_some());
    assert_eq!(
        ws.state.categories[1].channel_ids,
        vec![ws.ch_ops_b, ws.ch_ops_a]
    );
    assert_eq!(ws.state.selected_channel_id(), Some(ws.ch_ops_a));

    for ch in ['m', 'f', 'd', 'a'] {
        assert_eq!(
            reduce(&mut ws.state, Action::Key(key(KeyCode::Char(ch)))),
            Vec::new()
        );
        assert!(ws.state.sidebar_move.is_some());
        assert_eq!(ws.state.overlay, Overlay::None);
    }

    assert_eq!(
        reduce(&mut ws.state, Action::Key(key(KeyCode::Up))),
        Vec::new()
    );
    assert_eq!(
        ws.state.categories[1].channel_ids,
        vec![ws.ch_ops_a, ws.ch_ops_b]
    );
    assert_eq!(
        reduce(&mut ws.state, Action::Key(key(KeyCode::Enter))),
        Vec::new()
    );
    assert!(ws.state.sidebar_move.is_none());
    Ok(())
}

#[test]
fn vim_keys_step_across_categories_and_commit_in_single_put() -> Result<(), serde_json::Error> {
    let mut ws = setup_workspace()?;
    ws.state.apply_keymap(KeymapPreset::Vim);
    assert!(ws.state.select_channel_by_id(ws.ch_ops_a).selected);
    assert_eq!(
        reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Char('J')))),
        Vec::new()
    );
    assert_eq!(
        reduce(&mut ws.state, Action::Key(key(KeyCode::Char('j')))),
        Vec::new()
    );
    assert_eq!(ws.state.categories[1].channel_ids, vec![ws.ch_ops_b]);
    assert_eq!(
        ws.state.categories[2].channel_ids,
        vec![ws.ch_ops_a, ws.ch_gen]
    );

    let effects = reduce(&mut ws.state, Action::Key(key(KeyCode::Enter)));
    assert!(ws.state.sidebar_move.is_none());
    let updates: Vec<_> = effects
        .into_iter()
        .filter_map(|e| match e {
            Effect::Post(PostEffect::UpdateCategories(p)) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].origin, CategoriesUpdateOrigin::SidebarMove);
    assert_eq!(updates[0].categories.len(), 2);
    Ok(())
}

fn open_actions_and_trigger_move_reorder(state: &mut AppState) {
    assert_eq!(
        reduce(state, Action::Key(key(KeyCode::Char('a')))),
        Vec::new()
    );
    if let Overlay::SidebarActions(modal) = &mut state.overlay {
        let idx = modal
            .actions
            .iter()
            .position(|&a| a == SidebarMenuAction::MoveReorder);
        assert!(idx.is_some());
        if let Some(i) = idx {
            modal.selected = i;
        }
    }
    assert_eq!(reduce(state, Action::Key(key(KeyCode::Enter))), Vec::new());
}

#[test]
fn sidebar_actions_modal_enters_move_mode_for_category_and_channel_without_stepping()
-> Result<(), serde_json::Error> {
    let mut ws = setup_workspace()?;

    select_header(&mut ws.state, "cat:cat_ops");
    open_actions_and_trigger_move_reorder(&mut ws.state);
    assert_eq!(ws.state.overlay, Overlay::None);
    assert_eq!(ws.state.focus, FocusPane::Sidebar);
    assert_eq!(
        ws.state
            .sidebar_move
            .as_ref()
            .map(SidebarMoveSession::target),
        Some(&SidebarMoveTarget::Category {
            category_id: "cat_ops".to_owned(),
        })
    );
    assert_eq!(
        ws.state.category_order,
        vec!["fav_1", "cat_ops", "ch_1", "dm_1"]
    );

    assert_eq!(
        reduce(&mut ws.state, Action::Key(key(KeyCode::Down))),
        Vec::new()
    );
    assert_eq!(
        ws.state.category_order,
        vec!["fav_1", "ch_1", "cat_ops", "dm_1"]
    );
    let effects = reduce(&mut ws.state, Action::Key(key(KeyCode::Enter)));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::UpdateCategoryOrder(_))))
    );
    assert!(ws.state.sidebar_move.is_none());

    assert!(ws.state.select_channel_by_id(ws.ch_ops_a).selected);
    open_actions_and_trigger_move_reorder(&mut ws.state);
    assert!(matches!(
        ws.state.sidebar_move.as_ref().map(SidebarMoveSession::target),
        Some(SidebarMoveTarget::Channel { channel_id, .. }) if *channel_id == ws.ch_ops_a
    ));
    Ok(())
}

#[test]
fn esc_focus_lost_tab_and_mouse_click_cancel_and_restore_snapshot_with_zero_network()
-> Result<(), serde_json::Error> {
    let mut ws = setup_workspace()?;
    let orig_order = ws.state.category_order.clone();
    let orig_cats = ws.state.categories.clone();

    // Esc cancels category move.
    select_header(&mut ws.state, "cat:cat_ops");
    let _ = reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Down)));
    assert_ne!(ws.state.category_order, orig_order);
    assert_eq!(
        reduce(&mut ws.state, Action::Key(key(KeyCode::Esc))),
        Vec::new()
    );
    assert!(ws.state.sidebar_move.is_none());
    assert_eq!(ws.state.category_order, orig_order);

    // FocusLost cancels channel move.
    assert!(ws.state.select_channel_by_id(ws.ch_ops_a).selected);
    let _ = reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Down)));
    assert_ne!(ws.state.categories, orig_cats);
    assert_eq!(
        reduce(&mut ws.state, Action::FocusChanged(false)),
        Vec::new()
    );
    assert!(ws.state.sidebar_move.is_none());
    assert_eq!(ws.state.categories, orig_cats);

    // Tab cancels move and shifts pane focus.
    assert!(ws.state.select_channel_by_id(ws.ch_ops_a).selected);
    let _ = reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Down)));
    assert_eq!(
        reduce(&mut ws.state, Action::Key(key(KeyCode::Tab))),
        Vec::new()
    );
    assert!(ws.state.sidebar_move.is_none());
    assert_eq!(ws.state.categories, orig_cats);
    assert_ne!(ws.state.focus, FocusPane::Sidebar);

    // Mouse click cancels move cleanly.
    ws.state.focus = FocusPane::Sidebar;
    assert!(ws.state.select_channel_by_id(ws.ch_ops_a).selected);
    let _ = reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Down)));
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 5,
        row: 5,
        modifiers: KeyModifiers::NONE,
    };
    assert_eq!(reduce(&mut ws.state, Action::Mouse(click)), Vec::new());
    assert!(ws.state.sidebar_move.is_none());
    assert_eq!(ws.state.categories, orig_cats);

    // Ctrl+C still quits while in Move mode.
    assert!(ws.state.select_channel_by_id(ws.ch_ops_a).selected);
    let _ = reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Down)));
    let _ = reduce(&mut ws.state, Action::Key(ctrl_key(KeyCode::Char('c'))));
    assert!(ws.state.should_quit);
    Ok(())
}

#[test]
fn background_channels_refresh_mid_move_does_not_clobber_preview_and_reconciles_on_cancel()
-> Result<(), serde_json::Error> {
    let mut ws = setup_workspace()?;
    select_header(&mut ws.state, "cat:cat_ops");
    let _ = reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Down)));
    let preview_order = ws.state.category_order.clone();
    assert_eq!(preview_order, vec!["fav_1", "ch_1", "cat_ops", "dm_1"]);

    // Background RefreshChannels arrives with a different server order.
    let snapshot = ChannelsRefreshSnapshot {
        channels: ws.state.channels.clone(),
        members: Vec::<ChannelMember>::new(),
        categories: ws.state.categories.clone(),
        category_order: vec![
            "dm_1".to_owned(),
            "ch_1".to_owned(),
            "cat_ops".to_owned(),
            "fav_1".to_owned(),
        ],
        users: Vec::new(),
        statuses: HashMap::new(),
        unread_threads_totals: UnreadThreadsTotals::default(),
    };
    let generation = ws.state.workspace_generation;
    let _ = reduce(
        &mut ws.state,
        Action::Workspace(WorkspaceAction::ChannelsRefreshed {
            generation,
            snapshot: Box::new(snapshot),
        }),
    );

    // Local preview must NOT be clobbered, and deferred flag must be set.
    assert_eq!(ws.state.category_order, preview_order);
    assert!(ws.state.deferred_channels_refresh);

    // Cancelling restores pre-move order and emits a coalesced RefreshChannels query.
    let effects = reduce(&mut ws.state, Action::Key(key(KeyCode::Esc)));
    assert!(!ws.state.deferred_channels_refresh);
    assert_eq!(
        ws.state.category_order,
        vec!["fav_1", "cat_ops", "ch_1", "dm_1"]
    );
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
    Ok(())
}

#[test]
fn grabbed_channel_crossing_into_collapsed_category_remains_visible_without_mutating_collapsed()
-> Result<(), serde_json::Error> {
    let mut ws = setup_workspace()?;
    // Collapse `ch_1` (Channels).
    ws.state.categories[2].collapsed = true;
    ws.state.rebuild_sidebar();

    // Grab Beta (bottom of Ops) and step down into collapsed `ch_1`.
    assert!(ws.state.select_channel_by_id(ws.ch_ops_b).selected);
    let _ = reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Down)));

    // `ch_1.collapsed` stays `true` in state, yet Beta is rendered & selected in sidebar_rows!
    assert!(ws.state.categories[2].collapsed);
    assert_eq!(ws.state.selected_channel_id(), Some(ws.ch_ops_b));
    assert!(ws.state.sidebar_rows.iter().any(|row| {
        matches!(row, SidebarRow::Channel(entry) if entry.channel.id == ws.ch_ops_b)
    }));
    // Ensure dm_alice is still in workspace to silence unused field warning.
    assert!(ws.state.has_channel_entry(ws.dm_alice));
    Ok(())
}

#[test]
fn move_mode_renders_chip_grabbed_row_and_dynamic_help_bar_in_en_and_fr()
-> Result<(), Box<dyn std::error::Error>> {
    let mut ws = setup_workspace()?;
    assert!(ws.state.select_channel_by_id(ws.ch_ops_a).selected);
    let _ = reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Down)));

    {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        for (w, h) in [(80, 24), (120, 36)] {
            let rendered = render_to_string(&ws.state, w, h)?;
            for needle in [
                "↕ Moving…",
                "┃ ↕ # Alpha",
                "↑/↓ Move",
                "↵ Save",
                "Esc Cancel",
            ] {
                assert!(
                    rendered.contains(needle),
                    "missing {needle:?} at {w}x{h} (en):\n{rendered}"
                );
            }
        }
    }

    {
        let _locale = crate::i18n::TestLocaleGuard::set("fr");
        for (w, h) in [(80, 24), (120, 36)] {
            let rendered = render_to_string(&ws.state, w, h)?;
            for needle in [
                "↕ Déplacement…",
                "┃ ↕ # Alpha",
                "↑/↓ Déplacer",
                "↵ Sauver",
                "Esc Annuler",
            ] {
                assert!(
                    rendered.contains(needle),
                    "missing {needle:?} at {w}x{h} (fr):\n{rendered}"
                );
            }
        }
    }

    // Vim preset reflects dynamic `[k/j]` key in help bar, and category header shows `┃ ↕ OPS`.
    let _ = reduce(&mut ws.state, Action::Key(key(KeyCode::Esc)));
    ws.state.apply_keymap(KeymapPreset::Vim);
    select_header(&mut ws.state, "cat:cat_ops");
    let _ = reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Char('J'))));
    {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let rendered = render_to_string(&ws.state, 80, 24)?;
        assert!(rendered.contains("┃ ↕ OPS"), "{rendered}");
        assert!(rendered.contains("k/j Move"), "{rendered}");
    }
    Ok(())
}

#[test]
fn inflight_category_responses_and_failures_during_move_mode_are_guarded()
-> Result<(), serde_json::Error> {
    let mut ws = setup_workspace()?;
    let generation = ws.state.workspace_generation;

    // Enter Move mode on `cat_ops` and step down once.
    select_header(&mut ws.state, "cat:cat_ops");
    let _ = reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Down)));
    let preview_order = ws.state.category_order.clone();
    let preview_cats = ws.state.categories.clone();

    // Confirmed CategoryOrderUpdated from a prior request must NOT clobber preview.
    let _ = reduce(
        &mut ws.state,
        Action::Workspace(WorkspaceAction::CategoryOrderUpdated {
            generation,
            order: vec!["dm_1".to_owned(), "ch_1".to_owned()],
        }),
    );
    assert_eq!(ws.state.category_order, preview_order);
    assert!(ws.state.deferred_channels_refresh);

    // Confirmed CategoriesUpdated from a prior request must NOT clobber preview.
    ws.state.deferred_channels_refresh = false;
    let _ = reduce(
        &mut ws.state,
        Action::Workspace(WorkspaceAction::CategoriesUpdated {
            generation,
            categories: Vec::new(),
            origin: CategoriesUpdateOrigin::SidebarMove,
        }),
    );
    assert_eq!(ws.state.categories, preview_cats);
    assert!(ws.state.deferred_channels_refresh);

    // Failed prior mutation cleanly exits Move mode, clears deferred flag, and restores rollback.
    let rollback_order = vec!["dm_1".to_owned(), "cat_ops".to_owned(), "ch_1".to_owned()];
    let _ = reduce(
        &mut ws.state,
        Action::Workspace(WorkspaceAction::CategoryOrderUpdateFailed {
            generation,
            rollback_order: rollback_order.clone(),
            message: "server failure".to_owned(),
        }),
    );
    assert!(ws.state.sidebar_move.is_none());
    assert!(!ws.state.deferred_channels_refresh);
    assert_eq!(ws.state.category_order, rollback_order);
    Ok(())
}

#[test]
fn category_updated_and_cross_kind_failure_during_channel_move_are_guarded()
-> Result<(), serde_json::Error> {
    let mut ws = setup_workspace()?;
    let generation = ws.state.workspace_generation;
    let orig_cats = ws.state.categories.clone();

    // Enter channel Move mode on Alpha and step down once inside Ops.
    assert!(ws.state.select_channel_by_id(ws.ch_ops_a).selected);
    let _ = reduce(&mut ws.state, Action::Key(shift_key(KeyCode::Down)));
    let preview_cats = ws.state.categories.clone();
    assert_ne!(preview_cats, orig_cats);

    // In-flight CategoryUpdated arriving mid-channel-move must NOT clobber categories.
    let mut server_cat = orig_cats[1].clone();
    server_cat.muted = true;
    let _ = reduce(
        &mut ws.state,
        Action::Workspace(WorkspaceAction::CategoryUpdated {
            generation,
            category: server_cat,
            origin: super::params::CategoryUpdateOrigin::Mute,
        }),
    );
    assert_eq!(ws.state.categories, preview_cats);
    assert!(ws.state.deferred_channels_refresh);

    // Cross-kind CategoryOrderUpdateFailed cancels the uncommitted channel preview AND restores order.
    let rollback_order = vec!["dm_1".to_owned(), "cat_ops".to_owned(), "ch_1".to_owned()];
    let _ = reduce(
        &mut ws.state,
        Action::Workspace(WorkspaceAction::CategoryOrderUpdateFailed {
            generation,
            rollback_order: rollback_order.clone(),
            message: "order failed".to_owned(),
        }),
    );
    assert!(ws.state.sidebar_move.is_none());
    assert!(!ws.state.deferred_channels_refresh);
    assert_eq!(ws.state.categories, orig_cats);
    assert_eq!(ws.state.category_order, rollback_order);
    Ok(())
}
