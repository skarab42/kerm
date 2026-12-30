//! Unit and reducer tests for Slice 2 sidebar category management: Favorite toggle,
//! `Move to…` modal (keyboard + mouse), category reorder, `/fav`, and `/category move`.

use kerm_chat_api::{
    Subdomain,
    models::{
        channel::{BatchUpdatedCategory, CategorySorting, Channel, ChannelCategory, ChannelMember},
        post::Post,
        server::Server,
        user::CurrentUser,
    },
};
use kerm_chat_core::sidebar::{SECTION_FAVORITES, SECTION_MUTED, SECTION_UNREADS};
use kerm_tui::{
    BannerKind, KeymapPreset, ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, PostEffect, SessionEffect, WorkspaceAction,
    params::{CategoriesUpdateOrigin, CategoriesUpdateParams, CategoryOrderUpdateParams},
    reduce,
};
use crate::{
    state::{AppState, FocusPane, Overlay, SidebarRow},
    ui,
};

pub(super) fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

fn shift_key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::SHIFT)
}

pub(super) fn sample_channel(id: u128, kind: &str, name: &str) -> Channel {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "team_id": Uuid::from_u128(100),
        "type": kind,
        "display_name": name,
        "name": name.to_lowercase(),
        "total_msg_count": 5,
        "total_msg_count_root": 5,
    }))
    .unwrap_or_else(|err| unreachable!("valid channel fixture: {err}"))
}

pub(super) fn sample_category(
    id: &str,
    kind: &str,
    name: &str,
    channel_ids: Vec<Uuid>,
) -> ChannelCategory {
    ChannelCategory {
        id: id.to_owned(),
        user_id: Some(Uuid::from_u128(1)),
        team_id: Some(Uuid::from_u128(100)),
        kind: kind.to_owned(),
        display_name: name.to_owned(),
        channel_ids,
        muted: false,
        collapsed: false,
        sorting: CategorySorting::Default,
    }
}

pub(super) fn state_with_categories() -> (AppState, Uuid, Uuid) {
    let mut state = AppState::new(ThemePreset::default());
    let me: CurrentUser = serde_json::from_value(json!({
        "id": Uuid::from_u128(1),
        "user_id": 42,
        "username": "alice",
    }))
    .unwrap_or_else(|err| unreachable!("valid user fixture: {err}"));
    let server = Server {
        id: Uuid::from_u128(100),
        name: Subdomain::parse("acme").unwrap_or_else(|_| unreachable!()),
        display_name: "Acme".to_owned(),
        description: None,
        product_id: None,
        account_id: None,
        pack_name: None,
        user_id: None,
        role: None,
        status: None,
        badges: None,
        user: None,
        team_id: Some(Uuid::from_u128(100)),
    };
    let general = sample_channel(10, "O", "General");
    let random = sample_channel(11, "O", "Random");
    let (gen_id, rnd_id) = (general.id, random.id);

    state.me = Some(me);
    state.servers = vec![server];
    state.active_server_idx = 0;
    state.channels = vec![general, random];
    state.categories = vec![
        sample_category("fav_1", "favorites", "Favorites", vec![]),
        sample_category("cat_ops", "custom", "Ops", vec![]),
        sample_category("ch_1", "channels", "Channels", vec![gen_id, rnd_id]),
        sample_category("dm_1", "direct_messages", "Direct Messages", vec![]),
    ];
    state.category_order = vec![
        "fav_1".to_owned(),
        "cat_ops".to_owned(),
        "ch_1".to_owned(),
        "dm_1".to_owned(),
    ];
    state.active_channel_id = Some(gen_id);
    state.rebuild_sidebar();
    state.focus = FocusPane::Sidebar;
    assert!(state.select_channel_by_id(gen_id).selected);
    (state, gen_id, rnd_id)
}

pub(super) fn select_header(state: &mut AppState, section_id: &str) {
    let pos = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, SidebarRow::Header(h) if h.id == section_id))
        .unwrap_or_else(|| unreachable!("header {section_id} should exist"));
    state.selected_row = pos;
}

fn extract_categories_update(effects: Vec<Effect>) -> CategoriesUpdateParams {
    effects
        .into_iter()
        .find_map(|e| match e {
            Effect::Post(PostEffect::UpdateCategories(p)) => Some(p),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("expected PostEffect::UpdateCategories"))
}

fn extract_order_update(effects: Vec<Effect>) -> CategoryOrderUpdateParams {
    effects
        .into_iter()
        .find_map(|e| match e {
            Effect::Post(PostEffect::UpdateCategoryOrder(p)) => Some(p),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("expected PostEffect::UpdateCategoryOrder"))
}

fn batch_cat(id: &str, channel_ids: Vec<Uuid>) -> BatchUpdatedCategory {
    BatchUpdatedCategory {
        id: id.to_owned(),
        channel_ids,
        sorting: None,
    }
}

#[test]
fn favorite_toggle_optimistic_confirm_and_stale_generation() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gen_id, rnd_id) = state_with_categories();
    state.categories[0].collapsed = true;
    state.categories[0].muted = true;
    state.categories[0].sorting = CategorySorting::Alphabetical;

    let params =
        extract_categories_update(reduce(&mut state, Action::Key(key(KeyCode::Char('f')))));
    assert_eq!(
        params.origin,
        CategoriesUpdateOrigin::FavoriteToggle {
            channel_id: gen_id,
            favorited: true,
        }
    );
    assert_eq!(state.categories[0].channel_ids, vec![gen_id]);
    assert_eq!(state.categories[2].channel_ids, vec![rnd_id]);

    // Stale generation confirmation is ignored.
    let gen_now = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoriesUpdated {
            generation: gen_now + 99,
            categories: vec![],
            origin: params.origin.clone(),
        }),
    );
    assert!(state.banner.is_none());

    // Real kChat batch PUT returns partial `{id, sorting: null, channel_ids}` payloads.
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoriesUpdated {
            generation: gen_now,
            categories: vec![
                batch_cat("fav_1", vec![gen_id]),
                batch_cat("ch_1", vec![rnd_id]),
            ],
            origin: params.origin,
        }),
    );
    let fav = &state.categories[0];
    assert_eq!(
        (fav.kind.as_str(), fav.display_name.as_str()),
        ("favorites", "Favorites")
    );
    assert!(fav.collapsed && fav.muted && fav.sorting == CategorySorting::Alphabetical);
    assert_eq!(fav.channel_ids, vec![gen_id]);
    assert!(state.banner.as_ref().is_some_and(
        |b| b.kind == BannerKind::Info && b.text.contains("Added #General to Favorites")
    ));
}

#[test]
fn favorite_toggle_rollback_and_stale_failure_ignored() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gen_id, rnd_id) = state_with_categories();
    state.categories[0].channel_ids = vec![gen_id];
    state.categories[2].channel_ids = vec![rnd_id];
    state.rebuild_sidebar();
    assert!(state.select_channel_by_id(gen_id).selected);

    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('f'))));
    let params = extract_categories_update(effects);
    assert_eq!(state.categories[0].channel_ids, Vec::<Uuid>::new());

    let gen_now = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoriesUpdateFailed {
            generation: gen_now + 5,
            rollback_categories: params.rollback_categories.clone(),
            message: "stale".to_owned(),
        }),
    );
    assert_eq!(state.categories[0].channel_ids, Vec::<Uuid>::new());

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoriesUpdateFailed {
            generation: gen_now,
            rollback_categories: params.rollback_categories,
            message: "network error".to_owned(),
        }),
    );
    assert_eq!(state.categories[0].channel_ids, vec![gen_id]);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
}

#[test]
fn move_channel_modal_keyboard_flow_same_category_noop_and_rollback() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gen_id, _rnd_id) = state_with_categories();
    state.apply_keymap(KeymapPreset::Vim);

    let effects = reduce(&mut state, Action::Key(shift_key(KeyCode::Char('M'))));
    assert_eq!(effects, Vec::new());
    assert!(matches!(
        &state.overlay,
        Overlay::MoveChannel(m) if m.channel_id == gen_id && m.targets[m.selected].category_id == "ch_1"
    ));

    // Pressing Enter on the current category closes as a no-op.
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Enter))),
        Vec::new()
    );
    assert_eq!(state.overlay, Overlay::None);

    // Re-open, press `q` to close.
    let _ = reduce(&mut state, Action::Key(shift_key(KeyCode::Char('M'))));
    assert!(matches!(state.overlay, Overlay::MoveChannel(_)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('q'))));
    assert_eq!(state.overlay, Overlay::None);

    // Re-open, press `k` (Up) to select "Ops" (`cat_ops`), then `Enter` to move.
    let _ = reduce(&mut state, Action::Key(shift_key(KeyCode::Char('M'))));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('k'))));
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.overlay, Overlay::None);
    let params = extract_categories_update(effects);
    assert_eq!(state.categories[1].channel_ids, vec![gen_id]);

    let gen_now = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoriesUpdateFailed {
            generation: gen_now,
            rollback_categories: params.rollback_categories,
            message: "boom".to_owned(),
        }),
    );
    assert_eq!(state.categories[1].channel_ids, Vec::<Uuid>::new());
    assert!(state.categories[2].channel_ids.contains(&gen_id));
}

#[test]
fn move_channel_modal_mouse_wheel_click_row_and_outside_close()
-> Result<(), std::convert::Infallible> {
    let (mut state, gen_id, _) = state_with_categories();
    let _ = reduce(&mut state, Action::Key(shift_key(KeyCode::Char('M'))));

    let mut terminal = Terminal::new(TestBackend::new(100, 30))?;
    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    let regions = state.layout.get();
    assert!(regions.overlay_list.height > 0);

    let wheel_up = MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: regions.overlay_list.x,
        row: regions.overlay_list.y,
        modifiers: Modifiers::NONE,
    };
    let _ = reduce(&mut state, Action::Mouse(wheel_up));
    assert!(matches!(&state.overlay, Overlay::MoveChannel(m) if m.selected == 1));

    let click_outside = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 0,
        row: 0,
        modifiers: Modifiers::NONE,
    };
    let _ = reduce(&mut state, Action::Mouse(click_outside));
    assert_eq!(state.overlay, Overlay::None);

    let _ = reduce(&mut state, Action::Key(shift_key(KeyCode::Char('M'))));
    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    let regions = state.layout.get();
    let click_fav = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: regions.overlay_list.x + 1,
        row: regions.overlay_list.y,
        modifiers: Modifiers::NONE,
    };
    let effects = reduce(&mut state, Action::Mouse(click_fav));
    assert_eq!(state.overlay, Overlay::None);
    let _params = extract_categories_update(effects);
    assert_eq!(state.categories[0].channel_ids, vec![gen_id]);
    Ok(())
}

#[test]
fn category_reorder_up_down_confirm_rollback_and_boundary_noop() {
    let (mut state, gen_id, _) = state_with_categories();
    // Put a channel in favorites so all 4 categories are visible.
    state.categories[0].channel_ids.push(gen_id);
    state.rebuild_sidebar();

    select_header(&mut state, "cat:cat_ops");
    // Shift+Up enters Move mode and steps locally with zero network calls.
    assert_eq!(
        reduce(&mut state, Action::Key(shift_key(KeyCode::Up))),
        Vec::new()
    );
    assert!(state.sidebar_move.is_some());
    assert_eq!(
        state.category_order,
        vec!["cat_ops", "fav_1", "ch_1", "dm_1"]
    );
    assert_eq!(state.selected_section_id(), Some("cat:cat_ops"));

    // Boundary no-op at top still stays in Move mode with zero network calls.
    assert_eq!(
        reduce(&mut state, Action::Key(shift_key(KeyCode::Up))),
        Vec::new()
    );
    let params = extract_order_update(reduce(&mut state, Action::Key(key(KeyCode::Enter))));
    assert!(state.sidebar_move.is_none());

    let gen_now = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryOrderUpdated {
            generation: gen_now,
            order: params.order,
        }),
    );
    assert_eq!(state.category_order[0], "cat_ops");

    // In Vim preset, `J` enters Move mode and steps down; Enter commits; failure rolls back.
    state.apply_keymap(KeymapPreset::Vim);
    select_header(&mut state, "cat:cat_ops");
    assert_eq!(
        reduce(&mut state, Action::Key(shift_key(KeyCode::Char('J')))),
        Vec::new()
    );
    assert_eq!(state.category_order[..2], ["fav_1", "cat_ops"]);
    let params = extract_order_update(reduce(&mut state, Action::Key(key(KeyCode::Enter))));
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryOrderUpdateFailed {
            generation: gen_now,
            rollback_order: params.rollback_order,
            message: "server error".to_owned(),
        }),
    );
    assert_eq!(state.category_order[..2], ["cat_ops", "fav_1"]);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
}

#[test]
fn category_reorder_ignores_synthetic_sections_and_allows_favorites() {
    let (mut state, gen_id, rnd_id) = state_with_categories();
    state.show_unread_section = true;
    state.muted_visibility = crate::state::MutedVisibility::Expanded;
    state.members.insert(
        gen_id,
        serde_json::from_value::<ChannelMember>(json!({
            "channel_id": gen_id,
            "user_id": Uuid::from_u128(1),
            "msg_count_root": 1,
            "notify_props": {}
        }))
        .unwrap_or_else(|err| unreachable!("{err}")),
    );
    state.members.insert(
        rnd_id,
        serde_json::from_value::<ChannelMember>(json!({
            "channel_id": rnd_id,
            "user_id": Uuid::from_u128(1),
            "msg_count_root": 5,
            "notify_props": { "mark_unread": "mention" }
        }))
        .unwrap_or_else(|err| unreachable!("{err}")),
    );
    state.rebuild_sidebar();

    select_header(&mut state, SECTION_UNREADS);
    assert_eq!(
        reduce(&mut state, Action::Key(shift_key(KeyCode::Down))),
        Vec::new()
    );
    assert!(state.sidebar_move.is_none());
    select_header(&mut state, SECTION_MUTED);
    assert_eq!(
        reduce(&mut state, Action::Key(shift_key(KeyCode::Up))),
        Vec::new()
    );
    assert!(state.sidebar_move.is_none());

    state.categories[0].channel_ids.push(gen_id);
    state.show_unread_section = false;
    state.rebuild_sidebar();
    select_header(&mut state, SECTION_FAVORITES);
    assert_eq!(
        reduce(&mut state, Action::Key(shift_key(KeyCode::Down))),
        Vec::new()
    );
    assert!(state.sidebar_move.is_some());
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let _params = extract_order_update(effects);
}

fn assert_no_category_update(effects: &[Effect]) {
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::UpdateCategories(_))))
    );
}

#[test]
fn slash_fav_covers_active_channel_thread_parent_and_sanitized_error() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gen_id, rnd_id) = state_with_categories();
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();

    state.replace_composer_text("/fav");
    let params = extract_categories_update(reduce(&mut state, Action::Key(key(KeyCode::Enter))));
    assert_eq!(
        params.origin,
        CategoriesUpdateOrigin::FavoriteToggle {
            channel_id: gen_id,
            favorited: true,
        }
    );

    let root_post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(500), "channel_id": rnd_id,
        "user_id": Uuid::from_u128(1), "message": "root", "create_at": 1000,
    }))
    .unwrap_or_else(|err| unreachable!("{err}"));
    let _ = state.open_thread(rnd_id, root_post);
    state.replace_thread_composer_text("/fav");
    let params = extract_categories_update(reduce(&mut state, Action::Key(key(KeyCode::Enter))));
    assert_eq!(
        params.origin,
        CategoriesUpdateOrigin::FavoriteToggle {
            channel_id: rnd_id,
            favorited: true,
        }
    );

    state.thread = None;
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    state.replace_composer_text("/fav unknown\x1b[31m");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_no_category_update(&effects);
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.kind == BannerKind::Error && !b.text.contains('\x1b'))
    );
}

#[test]
fn slash_category_move_covers_success_noop_and_errors() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gen_id, rnd_id) = state_with_categories();
    state.categories[1].collapsed = true;
    state.categories[1].muted = true;
    state.categories[1].sorting = CategorySorting::Recent;
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();

    state.replace_composer_text("/category move #general Ops");
    let params = extract_categories_update(reduce(&mut state, Action::Key(key(KeyCode::Enter))));
    assert_eq!(
        params.origin,
        CategoriesUpdateOrigin::MoveChannel {
            channel_id: gen_id,
            target_label: "Ops".to_owned(),
        }
    );
    let gen_now = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoriesUpdated {
            generation: gen_now,
            categories: vec![
                batch_cat("cat_ops", vec![gen_id]),
                batch_cat("ch_1", vec![rnd_id]),
            ],
            origin: params.origin,
        }),
    );
    let ops = &state.categories[1];
    assert_eq!(
        (ops.kind.as_str(), ops.display_name.as_str()),
        ("custom", "Ops")
    );
    assert!(ops.collapsed && ops.muted && ops.sorting == CategorySorting::Recent);
    assert_eq!(ops.channel_ids, vec![gen_id]);

    state.replace_composer_text("/category move #general Ops");
    assert_no_category_update(&reduce(&mut state, Action::Key(key(KeyCode::Enter))));
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );

    for bad_cmd in ["/category move #general nonexistent", "/category move"] {
        state.replace_composer_text(bad_cmd);
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
        assert_eq!(
            state.banner.as_ref().map(|b| b.kind),
            Some(BannerKind::Error)
        );
    }
}

#[test]
fn moving_unread_channel_into_muted_category_syncs_window_title_on_commit_and_rollback() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gen_id, _) = state_with_categories();
    state.categories[1].muted = true; // `cat_ops` is a muted custom category
    state.members.insert(
        gen_id,
        serde_json::from_value::<ChannelMember>(json!({
            "channel_id": gen_id, "user_id": Uuid::from_u128(1),
            "msg_count_root": 1, "notify_props": {}
        }))
        .unwrap_or_else(|err| unreachable!("{err}")),
    );
    state.rebuild_sidebar();
    state.last_window_title = Some("● kerm-chat".to_owned());
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();

    state.replace_composer_text("/category move #general Ops");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::SetWindowTitle(_)))),
        "expected SetWindowTitle on optimistic move into muted category: {effects:?}"
    );
    let params = extract_categories_update(effects);

    // Rollback restores the unread count and re-syncs the window title.
    let gen_now = state.workspace_generation;
    let rollback_effects = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoriesUpdateFailed {
            generation: gen_now,
            rollback_categories: params.rollback_categories,
            message: "err".to_owned(),
        }),
    );
    assert!(
        rollback_effects
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::SetWindowTitle(_)))),
        "expected SetWindowTitle on rollback from muted category: {rollback_effects:?}"
    );
}
