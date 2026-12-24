//! Unit tests for Mark Category as Read, Category Sort Modes, Optional `UNREADS` section,
//! and live Pusher preference sync.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::models::channel::{CategorySorting, ChannelCategory, ChannelMember};
use kerm_chat_core::sidebar::{SECTION_CHANNELS, SECTION_UNREADS};
use kerm_chat_rt::{EventScope, RealtimeEvent};
use ratatui::layout::Rect;
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, PostEffect, QueryEffect, SessionEffect, WorkspaceAction,
    params::{
        CategoryUpdateOrigin, CategoryUpdateParams, MarkChannelsReadParams,
        SetShowUnreadSectionParams,
    },
    reduce,
    tests::seeded_chat_state,
};
use crate::state::{AppState, BannerKind, FocusPane, LayoutRegions, Overlay, SidebarRow};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn shift_key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, KeyModifiers::SHIFT))
}

fn mouse_click(col: u16, row: u16) -> Action {
    Action::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: col,
        row,
        modifiers: KeyModifiers::NONE,
    })
}

fn mouse_scroll(down: bool, col: u16, row: u16) -> Action {
    Action::Mouse(MouseEvent {
        kind: if down {
            MouseEventKind::ScrollDown
        } else {
            MouseEventKind::ScrollUp
        },
        column: col,
        row,
        modifiers: KeyModifiers::NONE,
    })
}

fn run_slash(state: &mut AppState, cmd: &str) -> Vec<Effect> {
    state.focus = FocusPane::Composer;
    state.composer =
        kerm_tui::new_composer_textarea(kerm_tui::ComposerStyle::new(&state.theme, "", true));
    state.composer.insert_str(cmd);
    reduce(state, key(KeyCode::Enter))
}

fn seeded_ops_state() -> TestResult<(AppState, Uuid, Uuid)> {
    let (mut state, gen_id, dev_id, _dm_id) = seeded_chat_state()?;
    state.categories = serde_json::from_value(json!([
        {"id": "cat_fav", "type": "favorites", "display_name": "Favorites", "channel_ids": []},
        {"id": "cat_ops", "type": "custom", "display_name": "Ops & Alerts", "channel_ids": [dev_id], "sorting": "manual"},
        {"id": "cat_ch", "type": "channels", "display_name": "Channels", "channel_ids": [gen_id], "sorting": ""}
    ]))?;
    state.category_order = vec![
        "cat_fav".to_owned(),
        "cat_ops".to_owned(),
        "cat_ch".to_owned(),
    ];
    for ch in &mut state.channels {
        ch.total_msg_count = 10;
        ch.total_msg_count_root = 10;
    }
    let me_id = state.me.as_ref().map_or_else(Uuid::nil, |m| m.id);
    state.members.insert(
        gen_id,
        serde_json::from_value::<ChannelMember>(json!({
            "channel_id": gen_id, "user_id": me_id,
            "msg_count": 5, "msg_count_root": 5, "mention_count": 1, "mention_count_root": 1
        }))?,
    );
    state.members.insert(
        dev_id,
        serde_json::from_value::<ChannelMember>(json!({
            "channel_id": dev_id, "user_id": me_id,
            "msg_count": 10, "msg_count_root": 10, "mention_count": 0, "mention_count_root": 0
        }))?,
    );
    state.rebuild_sidebar();
    state.focus = FocusPane::Sidebar;
    Ok((state, gen_id, dev_id))
}

#[test]
fn mark_category_read_empty_info_and_confirm_cancel_flow() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gen_id, _dev_id) = seeded_ops_state()?;

    state.select_sidebar_section_header("cat:cat_ops");
    let fx = reduce(&mut state, shift_key(KeyCode::Char('R')));
    assert_eq!(fx, Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );

    state.select_sidebar_section_header(SECTION_CHANNELS);
    let _ = reduce(&mut state, shift_key(KeyCode::Char('R')));
    assert!(matches!(
        &state.overlay,
        Overlay::CategoryMarkReadConfirm(c) if c.channel_ids == vec![gen_id]
    ));
    let _ = reduce(&mut state, key(KeyCode::Esc));
    assert_eq!(state.overlay, Overlay::None);

    let _ = run_slash(&mut state, "/category read channels");
    assert!(matches!(state.overlay, Overlay::CategoryMarkReadConfirm(_)));
    let effects = reduce(&mut state, key(KeyCode::Char('y')));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Post(PostEffect::MarkChannelsRead(MarkChannelsReadParams {
            channel_ids,
            ..
        }))] if channel_ids == &[gen_id]
    ));
    Ok(())
}

#[test]
fn mark_category_read_completion_fencing_and_failure_banner() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gen_id, _dev_id) = seeded_ops_state()?;
    let active_gen = state.workspace_generation;
    let marked = |generation| {
        Action::Workspace(WorkspaceAction::ChannelsMarkedRead {
            generation,
            category_title: "Channels".to_owned(),
            channel_ids: vec![gen_id],
        })
    };

    assert_eq!(reduce(&mut state, marked(active_gen + 1)), Vec::new());
    assert_eq!(
        state.members.get(&gen_id).map(|m| m.msg_count_root),
        Some(5)
    );

    let done_fx = reduce(&mut state, marked(active_gen));
    assert_eq!(
        state.members.get(&gen_id).map(|m| m.msg_count_root),
        Some(10)
    );
    assert_eq!(
        state.members.get(&gen_id).map(|m| m.mention_count_root),
        Some(0)
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );
    assert!(
        done_fx
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
    assert!(
        done_fx
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::SetWindowTitle(_))))
    );

    let fail = Action::Workspace(WorkspaceAction::ChannelsMarkReadFailed {
        generation: active_gen,
        message: "Network failure".to_owned(),
    });
    let _ = reduce(&mut state, fail);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    Ok(())
}

#[test]
fn category_sort_modal_noop_optimistic_and_rollback() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gen_id, _dev_id) = seeded_ops_state()?;

    state.select_channel_row_if_visible(gen_id);
    let _ = reduce(&mut state, key(KeyCode::Char('s')));
    assert_eq!(state.overlay, Overlay::None);

    state.show_unread_section = true;
    state.rebuild_sidebar();
    state.select_sidebar_section_header(SECTION_UNREADS);
    let _ = reduce(&mut state, key(KeyCode::Char('s')));
    assert_eq!(state.overlay, Overlay::None);

    state.select_sidebar_section_header("cat:cat_ops");
    let _ = reduce(&mut state, key(KeyCode::Char('s')));
    assert!(
        matches!(&state.overlay, Overlay::CategorySort(m) if m.current == CategorySorting::Manual && m.selected == 0)
    );
    assert_eq!(reduce(&mut state, key(KeyCode::Enter)), Vec::new());

    let _ = reduce(&mut state, key(KeyCode::Char('s')));
    let _ = reduce(&mut state, key(KeyCode::Down));
    let sort_fx = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.selected_section_id(), Some("cat:cat_ops"));
    assert!(matches!(
        sort_fx.as_slice(),
        [Effect::Post(PostEffect::UpdateCategory(CategoryUpdateParams {
            category, rollback_sorting: Some(CategorySorting::Manual), origin: CategoryUpdateOrigin::Sort, ..
        }))] if category.id == "cat_ops" && category.sorting == CategorySorting::Alphabetical
    ));

    let fail = Action::Workspace(WorkspaceAction::CategoryUpdateFailed {
        generation: state.workspace_generation,
        category_id: "cat_ops".to_owned(),
        rollback_collapsed: None,
        rollback_display_name: None,
        rollback_sorting: Some(CategorySorting::Manual),
        message: "Sort failed".to_owned(),
    });
    let _ = reduce(&mut state, fail);
    assert_eq!(
        state
            .categories
            .iter()
            .find(|c| c.id == "cat_ops")
            .map(|c| c.sorting),
        Some(CategorySorting::Manual)
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    Ok(())
}

#[test]
fn slash_category_sort_and_confirmed_update_work() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _gen_id, _dev_id) = seeded_ops_state()?;
    let active_gen = state.workspace_generation;

    let slash_fx = run_slash(&mut state, r#"/category sort "Ops & Alerts" recent"#);
    assert!(slash_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateCategory(CategoryUpdateParams {
            category,
            origin: CategoryUpdateOrigin::Sort,
            ..
        })) if category.id == "cat_ops" && category.sorting == CategorySorting::Recent
    )));
    let confirmed: ChannelCategory = serde_json::from_value(json!({
        "id": "cat_ops", "type": "custom", "display_name": "Ops & Alerts", "sorting": "recent"
    }))?;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryUpdated {
            generation: active_gen,
            category: confirmed,
            origin: CategoryUpdateOrigin::Sort,
        }),
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );

    // Standard category sort confirmation uses localized kind label ("Channels") rather than raw `display_name`.
    let std_confirmed: ChannelCategory = serde_json::from_value(json!({
        "id": "cat_ch", "type": "channels", "display_name": "raw-server-channels", "sorting": "recent"
    }))?;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryUpdated {
            generation: active_gen,
            category: std_confirmed,
            origin: CategoryUpdateOrigin::Sort,
        }),
    );
    assert!(matches!(
        &state.banner,
        Some(b) if b.kind == BannerKind::Info
            && b.text.contains("Channels")
            && !b.text.contains("raw-server-channels")
    ));
    Ok(())
}

#[test]
fn slash_category_sort_default_resets_mode_and_deduplicates_noop() -> TestResult {
    let _en = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _gen_id, _dev_id) = seeded_ops_state()?;
    let active_gen = state.workspace_generation;

    let default_fx = run_slash(&mut state, r#"/category sort "Ops & Alerts" default"#);
    assert!(default_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateCategory(CategoryUpdateParams {
            category,
            rollback_sorting: Some(CategorySorting::Manual),
            origin: CategoryUpdateOrigin::Sort,
            ..
        })) if category.id == "cat_ops" && category.sorting == CategorySorting::Default
    )));
    assert!(
        !run_slash(&mut state, r#"/category sort "Ops & Alerts" default"#)
            .iter()
            .any(|e| matches!(e, Effect::Post(_)))
    );
    let default_confirmed: ChannelCategory = serde_json::from_value(json!({
        "id": "cat_ops", "type": "custom", "display_name": "Ops & Alerts", "sorting": ""
    }))?;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryUpdated {
            generation: active_gen,
            category: default_confirmed,
            origin: CategoryUpdateOrigin::Sort,
        }),
    );
    assert!(matches!(
        &state.banner,
        Some(b) if b.kind == BannerKind::Info && b.text.contains("Default")
    ));
    Ok(())
}

#[test]
fn sort_modal_supports_mouse_wheel_click_and_outside_dismiss() -> TestResult {
    let (mut state, _gen_id, _dev_id) = seeded_ops_state()?;
    state.select_sidebar_section_header("cat:cat_ops");
    let _ = reduce(&mut state, key(KeyCode::Char('s')));
    state.layout.set(LayoutRegions {
        overlay_modal: Rect::new(10, 5, 48, 9),
        overlay_list: Rect::new(12, 7, 44, 3),
        overlay_list_offset: 0,
        ..LayoutRegions::default()
    });

    let _ = reduce(&mut state, mouse_scroll(true, 15, 7));
    assert!(matches!(&state.overlay, Overlay::CategorySort(m) if m.selected == 1));

    let fx = reduce(&mut state, mouse_click(15, 9));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        fx.as_slice(),
        [Effect::Post(PostEffect::UpdateCategory(CategoryUpdateParams {
            category,
            origin: CategoryUpdateOrigin::Sort,
            ..
        }))] if category.sorting == CategorySorting::Recent
    ));

    state.focus = FocusPane::Sidebar;
    let _ = reduce(&mut state, key(KeyCode::Char('s')));
    let _ = reduce(&mut state, mouse_click(1, 1));
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}

#[test]
fn unreads_section_key_toggle_and_confirm() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _gen_id, _dev_id) = seeded_ops_state()?;
    let active_gen = state.workspace_generation;

    let fx = reduce(&mut state, key(KeyCode::Char('u')));
    assert!(state.show_unread_section);
    assert!(
        state
            .sidebar_rows
            .iter()
            .any(|r| matches!(r, SidebarRow::Header(h) if h.id == SECTION_UNREADS))
    );
    assert!(matches!(
        fx.as_slice(),
        [Effect::Post(PostEffect::SetShowUnreadSection(
            SetShowUnreadSectionParams {
                enabled: true,
                previous: false,
                ..
            }
        ))]
    ));
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ShowUnreadSectionUpdated {
            generation: active_gen,
            enabled: true,
        }),
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );
    Ok(())
}

#[test]
fn unreads_slash_command_noop_and_rollback() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _gen_id, _dev_id) = seeded_ops_state()?;
    let active_gen = state.workspace_generation;
    state.show_unread_section = true;

    assert!(
        !run_slash(&mut state, "/unreads of")
            .iter()
            .any(|e| matches!(e, Effect::Post(_)))
    );
    assert!(state.show_unread_section);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );

    assert!(
        !run_slash(&mut state, "/unreads on")
            .iter()
            .any(|e| matches!(e, Effect::Post(_)))
    );
    let off_fx = run_slash(&mut state, "/unreads off");
    assert!(!state.show_unread_section);
    assert!(off_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SetShowUnreadSection(
            SetShowUnreadSectionParams {
                enabled: false,
                previous: true,
                ..
            }
        ))
    )));
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ShowUnreadSectionUpdateFailed {
            generation: active_gen,
            previous: true,
            message: "Pref save failed".to_owned(),
        }),
    );
    assert!(state.show_unread_section);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    Ok(())
}

#[test]
fn live_pusher_preference_events_sync_show_unread_section() -> TestResult {
    let (mut state, _gen_id, _dev_id) = seeded_ops_state()?;
    let active_gen = state.workspace_generation;
    let uid = state.me.as_ref().map_or_else(Uuid::nil, |m| m.id);
    let pref = |val: &str| json!({ "user_id": uid, "category": "sidebar_settings", "name": "show_unread_section", "value": val });
    let send = |s: &mut AppState, event_name: &str, data: serde_json::Value| {
        let _ = reduce(
            s,
            Action::Realtime {
                generation: active_gen,
                event: RealtimeEvent::Domain {
                    scope: EventScope::Channels,
                    channel: Some("private-user.1".to_owned()),
                    event_name: event_name.to_owned(),
                    data: Some(data),
                },
            },
        );
    };

    for (event, payload, expected) in [
        (
            "preference_changed",
            json!({ "preference": pref("true").to_string() }),
            true,
        ),
        (
            "preferences_changed",
            json!({ "preferences": [pref("false")] }),
            false,
        ),
        (
            "preferences_changed",
            json!({ "preferences": [pref("true")] }),
            true,
        ),
        (
            "preferences_deleted",
            json!({ "preferences": [pref("true")] }),
            false,
        ),
    ] {
        send(&mut state, event, payload);
        assert_eq!(state.show_unread_section, expected, "event={event}");
    }
    Ok(())
}
