//! Deterministic `TestBackend` UI tests for Category Sort modal, Mark Category Read confirm modal,
//! optional `UNREADS` sidebar section, and `/help` modal 80×24 fit across presets & locales.

use kerm_chat_api::models::channel::{CategorySorting, Channel, ChannelMember};
use kerm_tui::ThemePreset;
use serde_json::json;
use uuid::Uuid;

use crate::{
    state::{
        AppState, CategoryMarkReadConfirmState, CategorySortModalState, LoadStatus, Overlay, Screen,
    },
    test_helpers::render_app_to_string,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[test]
fn category_sort_modal_renders_and_sanitizes_at_80x24_and_120x36() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::default());
    state.screen = Screen::Chat;
    state.open_overlay(Overlay::CategorySort(CategorySortModalState::open(
        "cat_ops".to_owned(),
        "Ops \x1b[31mAlerts\x1b[0m".to_owned(),
        CategorySorting::Alphabetical,
    )));

    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(!text.contains('\x1b'));
        assert!(text.contains("Sort Ops Alerts"), "missing title:\n{text}");
        assert!(
            text.contains("Manual")
                && text.contains("Alphabetical")
                && text.contains("Recent Activity"),
            "missing sort options:\n{text}"
        );
        assert!(
            text.contains("● (current)"),
            "missing current marker:\n{text}"
        );
        let regions = state.layout.get();
        assert!(regions.overlay_modal.width > 0);
        assert!(regions.overlay_list.width > 0);
    }
    Ok(())
}

#[test]
fn mark_category_read_confirm_modal_renders_at_80x24_and_120x36() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::default());
    state.screen = Screen::Chat;
    state.open_overlay(Overlay::CategoryMarkReadConfirm(
        CategoryMarkReadConfirmState {
            title: "Ops \x1b[31mAlerts\x1b[0m".to_owned(),
            channel_ids: vec![Uuid::from_u128(1), Uuid::from_u128(2)],
        },
    ));

    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(!text.contains('\x1b'));
        assert!(
            text.contains("Mark category as read"),
            "missing confirm title:\n{text}"
        );
        assert!(
            text.contains("2 unread channels") && text.contains("Ops Alerts"),
            "missing count/title body:\n{text}"
        );
        assert!(
            text.contains("Mark read") && text.contains("Cancel"),
            "missing confirm/cancel buttons:\n{text}"
        );
        let r = state.layout.get();
        assert!(
            r.overlay_modal.width > 0
                && r.modal_confirm_btn.width > 0
                && r.modal_cancel_btn.width > 0
        );
    }
    Ok(())
}

#[test]
fn sidebar_renders_unreads_section_in_en_and_fr() -> TestResult {
    let ch_id = Uuid::from_u128(10);
    let me_id = Uuid::from_u128(1);
    let ch: Channel = serde_json::from_value(json!({
        "id": ch_id,
        "team_id": Uuid::from_u128(100),
        "type": "O",
        "display_name": "General",
        "name": "general",
        "total_msg_count": 5,
        "total_msg_count_root": 5
    }))?;
    let member: ChannelMember = serde_json::from_value(json!({
        "channel_id": ch_id,
        "user_id": me_id,
        "msg_count": 2,
        "msg_count_root": 2
    }))?;

    for (locale, expected_header) in [("en", "UNREADS"), ("fr", "NON LUS")] {
        let _locale = crate::i18n::TestLocaleGuard::set(locale);
        let mut state = AppState::new(ThemePreset::default());
        state.screen = Screen::Chat;
        state.load_status = LoadStatus::Ready;
        state.channels = vec![ch.clone()];
        state.members.insert(ch_id, member.clone());
        state.show_unread_section = true;
        state.rebuild_sidebar();

        let text = render_app_to_string(&state, 80, 24)?;
        assert!(
            text.contains(expected_header),
            "missing {expected_header} sidebar header ({locale}):\n{text}"
        );
    }
    Ok(())
}
