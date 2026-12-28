//! Unit and reducer tests for Slice 3 custom sidebar category CRUD (Create, Rename, Delete,
//! kSuite quota pre-checks, `/category create|rename|delete`, and window title sync).

use kerm_chat_api::models::channel::ChannelMember;
use kerm_chat_core::sidebar::{SECTION_CHANNELS, SECTION_FAVORITES, custom_section_id};
use kerm_tui::{BannerKind, KeymapPreset, event::KeyCode};
use serde_json::json;
use uuid::Uuid;

use super::{
    Action, Effect, PostEffect, SessionEffect, WorkspaceAction,
    category_manage_tests::{
        key, sample_category, sample_channel, select_header, state_with_categories,
    },
    params::{CategoryUpdateOrigin, CategoryUpdateParams, CreateCategoryParams},
    reduce,
};
use crate::state::{AppState, CategoryInputMode, FocusPane, Overlay};

fn type_str(state: &mut AppState, text: &str) {
    for ch in text.chars() {
        let _ = reduce(state, Action::Key(key(KeyCode::Char(ch))));
    }
}

fn seeded_state() -> (AppState, Uuid) {
    let (mut state, gen_id, _rnd_id) = state_with_categories();
    let starred = sample_channel(12, "O", "Starred");
    let star_id = starred.id;
    state.channels.push(starred);
    if let Some(fav) = state.categories.iter_mut().find(|c| c.id == "fav_1") {
        fav.channel_ids.push(star_id);
    }
    state.rebuild_sidebar();
    state.focus = FocusPane::Sidebar;
    (state, gen_id)
}

fn run_slash(state: &mut AppState, cmd: &str) -> Vec<Effect> {
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    state.clear_composer();
    state.composer.insert_str(cmd);
    reduce(state, Action::Key(key(KeyCode::Enter)))
}

#[test]
fn create_category_modal_validates_blank_and_emits_request() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _) = seeded_state();

    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Char('c')))),
        vec![]
    );
    assert!(matches!(
        &state.overlay,
        Overlay::CategoryInput(m) if m.mode == CategoryInputMode::Create && !m.submitting
    ));

    assert_eq!(reduce(&mut state, Action::Key(key(KeyCode::Enter))), vec![]);
    assert!(matches!(
        &state.overlay,
        Overlay::CategoryInput(m) if m.error.is_some() && !m.submitting
    ));

    type_str(&mut state, "  Infra Team  ");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(
        effects.as_slice(),
        [Effect::Post(PostEffect::CreateCategory(CreateCategoryParams {
            request,
            from_modal: true,
            ..
        }))] if request.display_name == "Infra Team" && request.kind == "custom"
    ));
    assert!(matches!(&state.overlay, Overlay::CategoryInput(m) if m.submitting));
}

#[test]
fn create_category_applies_confirmed_header_and_ignores_stale_generation() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _) = seeded_state();
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('c'))));

    let generation = state.workspace_generation;
    let created = sample_category("cat_infra", "custom", "Infra Team", vec![]);
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryCreated {
            generation: generation + 99,
            category: created.clone(),
        }),
    );
    assert!(state.categories.iter().all(|c| c.id != "cat_infra"));

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryCreated {
            generation,
            category: created,
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(state.categories.iter().any(|c| c.id == "cat_infra"));
    assert_eq!(
        state.category_order.last().map(String::as_str),
        Some("cat_infra")
    );
    assert_eq!(
        state.selected_section_id(),
        Some(custom_section_id("cat_infra").as_str())
    );
    assert!(matches!(
        &state.banner,
        Some(b) if b.kind == BannerKind::Info && b.text.contains("Infra Team")
    ));
}

#[test]
fn create_category_blocks_on_quota_and_keeps_modal_open_on_server_error() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _) = seeded_state();
    state.sidebar_categories_limit = Some(1);

    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Char('c')))),
        vec![]
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        &state.banner,
        Some(b) if b.kind == BannerKind::Error && b.text.contains('1')
    ));

    state.clear_banner();
    let slash_fx = run_slash(&mut state, "/category create Second");
    assert!(
        !slash_fx
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::CreateCategory(_))))
    );
    assert!(matches!(
        &state.banner,
        Some(b) if b.kind == BannerKind::Error && b.text.contains('1')
    ));

    state.sidebar_categories_limit = Some(5);
    state.focus = FocusPane::Sidebar;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('c'))));
    type_str(&mut state, "Backend");
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryCreateFailed {
            generation,
            from_modal: true,
            message: "Quota reached".to_owned(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::CategoryInput(m)
            if !m.submitting
                && m.text() == "Backend"
                && m.error.as_deref() == Some("Quota reached")
    ));
}

#[test]
fn rename_category_ignores_non_custom_and_handles_noop() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, gen_id) = seeded_state();

    select_header(&mut state, SECTION_FAVORITES);
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Char('r')))),
        vec![]
    );
    assert_eq!(state.overlay, Overlay::None);

    assert!(state.select_channel_by_id(gen_id).selected);
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Char('r')))),
        vec![]
    );
    assert_eq!(state.overlay, Overlay::None);

    select_header(&mut state, &custom_section_id("cat_ops"));
    state.apply_keymap(KeymapPreset::Vscode);
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Function(2)))),
        vec![]
    );
    assert!(matches!(
        &state.overlay,
        Overlay::CategoryInput(m)
            if matches!(&m.mode, CategoryInputMode::Rename { category_id, original_name }
                if category_id == "cat_ops" && original_name == "Ops")
                && m.text() == "Ops"
    ));

    assert_eq!(reduce(&mut state, Action::Key(key(KeyCode::Enter))), vec![]);
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn rename_category_optimistically_updates_rolls_back_and_confirms() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _) = seeded_state();
    select_header(&mut state, &custom_section_id("cat_ops"));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('r'))));
    type_str(&mut state, " & SRE");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Post(PostEffect::UpdateCategory(CategoryUpdateParams {
            category,
            rollback_display_name: Some(prev),
            origin: CategoryUpdateOrigin::Rename,
            ..
        }))] if category.display_name == "Ops & SRE" && prev == "Ops"
    ));

    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryUpdateFailed {
            generation,
            category_id: "cat_ops".to_owned(),
            rollback_collapsed: None,
            rollback_display_name: Some("Ops".to_owned()),
            rollback_sorting: None,
            message: "Server error".to_owned(),
        }),
    );
    let ops_name = state
        .categories
        .iter()
        .find(|c| c.id == "cat_ops")
        .map(|c| c.display_name.as_str());
    assert_eq!(ops_name, Some("Ops"));
    assert!(
        matches!(&state.banner, Some(b) if b.kind == BannerKind::Error && b.text == "Server error")
    );

    let updated = sample_category("cat_ops", "custom", "Platform", vec![]);
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryUpdated {
            generation,
            category: updated,
            origin: CategoryUpdateOrigin::Rename,
        }),
    );
    assert!(
        matches!(&state.banner, Some(b) if b.kind == BannerKind::Info && b.text.contains("Platform"))
    );
}

fn state_with_muted_unread_ops_category() -> AppState {
    let (mut state, gen_id) = seeded_state();
    let member: ChannelMember = serde_json::from_value(json!({
        "channel_id": gen_id,
        "user_id": Uuid::from_u128(1),
        "msg_count": 2,
        "msg_count_root": 2,
    }))
    .unwrap_or_else(|err| unreachable!("valid member: {err}"));
    state.members.insert(gen_id, member);
    if let Some(ops) = state.categories.iter_mut().find(|c| c.id == "cat_ops") {
        ops.muted = true;
        ops.channel_ids = vec![gen_id];
    }
    if let Some(ch) = state.categories.iter_mut().find(|c| c.id == "ch_1") {
        ch.channel_ids.retain(|id| *id != gen_id);
    }
    state.rebuild_sidebar();
    state
}

#[test]
fn delete_category_ignores_non_custom_and_cancels_cleanly() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = state_with_muted_unread_ops_category();

    select_header(&mut state, SECTION_CHANNELS);
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Char('d')))),
        vec![]
    );
    assert_eq!(state.overlay, Overlay::None);

    select_header(&mut state, &custom_section_id("cat_ops"));
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Char('d')))),
        vec![]
    );
    assert!(matches!(&state.overlay, Overlay::CategoryDeleteConfirm(_)));
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Char('n')))),
        vec![]
    );
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn delete_category_syncs_window_title_for_muted_and_rolls_back_on_error() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = state_with_muted_unread_ops_category();
    select_header(&mut state, &custom_section_id("cat_ops"));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Delete)));
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('y'))));
    assert_eq!(state.overlay, Overlay::None);
    assert!(state.categories.iter().all(|c| c.id != "cat_ops"));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::SetWindowTitle(_)))),
        "deleting a muted custom category with unread channels must sync window title"
    );

    let Some((rollback_categories, rollback_order)) = effects.into_iter().find_map(|e| match e {
        Effect::Post(PostEffect::DeleteCategory(p)) => {
            Some((p.rollback_categories, p.rollback_order))
        }
        _ => None,
    }) else {
        unreachable!("DeleteCategory effect must be present");
    };
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryDeleteFailed {
            generation,
            rollback_categories,
            rollback_order,
            message: "Delete failed".to_owned(),
        }),
    );
    assert!(state.categories.iter().any(|c| c.id == "cat_ops"));
    assert!(matches!(
        &state.banner,
        Some(b) if b.kind == BannerKind::Error && b.text == "Delete failed"
    ));

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CategoryDeleted {
            generation,
            category_id: "cat_ops".to_owned(),
            display_name: "Ops".to_owned(),
        }),
    );
    assert!(state.categories.iter().all(|c| c.id != "cat_ops"));
    assert!(matches!(
        &state.banner,
        Some(b) if b.kind == BannerKind::Info && b.text.contains("Ops")
    ));
}

#[test]
fn slash_category_create_rename_and_delete_commands_work() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _) = seeded_state();

    let create_fx = run_slash(&mut state, "/category create Incident Response");
    assert!(create_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::CreateCategory(CreateCategoryParams {
            request,
            from_modal: false,
            ..
        })) if request.display_name == "Incident Response"
    )));

    let rename_fx = run_slash(&mut state, "/category rename Ops Reliability");
    assert!(rename_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateCategory(CategoryUpdateParams {
            category,
            origin: CategoryUpdateOrigin::Rename,
            ..
        })) if category.id == "cat_ops" && category.display_name == "Reliability"
    )));

    let del_fx = run_slash(&mut state, "/category delete Reliability");
    assert!(
        !del_fx
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::DeleteCategory(_))))
    );
    assert!(matches!(
        &state.overlay,
        Overlay::CategoryDeleteConfirm(c) if c.category_id == "cat_ops"
    ));
}

#[test]
fn category_input_keeps_edits_synchronized_with_end_of_line_cursor() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _) = seeded_state();
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('c'))));

    type_str(&mut state, "Ops");
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Left)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Home)));
    type_str(&mut state, "2");
    assert!(matches!(
        &state.overlay,
        Overlay::CategoryInput(m) if m.text() == "Ops2"
    ));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Backspace)));
    assert!(matches!(
        &state.overlay,
        Overlay::CategoryInput(m) if m.text() == "Ops"
    ));

    let _ = reduce(&mut state, Action::Paste(" Team\nExtra".to_owned()));
    assert!(matches!(
        &state.overlay,
        Overlay::CategoryInput(m) if m.text() == "Ops Team Extra"
    ));
}
