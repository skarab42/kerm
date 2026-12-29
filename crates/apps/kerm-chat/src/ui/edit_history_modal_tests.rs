//! Deterministic `TestBackend` render tests for `Overlay::EditHistory` (`E`).

use kerm_chat_api::models::{channel::Channel, post::Post};
use kerm_chat_core::edit_history::PostRevision;
use kerm_tui::{Theme, ThemePreset};
use serde_json::json;
use uuid::Uuid;

use crate::{
    i18n::TestLocaleGuard,
    state::{AppState, EditHistoryModalState, EditHistoryPreviewMode, LoadStatus, Overlay},
    test_helpers::render_app_to_string as render_text,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn channel(id: u128, name: &str) -> Result<Channel, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id), "team_id": Uuid::from_u128(1),
        "type": "O", "display_name": name, "name": name
    }))
}

fn revision(
    id: u128,
    channel_id: Uuid,
    (version_number, is_current, timestamp_ms): (usize, bool, u64),
    message: &str,
) -> Result<PostRevision, serde_json::Error> {
    let post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(99),
        "message": message,
        "create_at": timestamp_ms,
        "edit_at": timestamp_ms,
    }))?;
    Ok(PostRevision {
        id: post.id,
        version_number,
        is_current,
        timestamp_ms,
        message: message.to_owned(),
        post,
    })
}

fn seeded_state(theme: Theme) -> Result<(AppState, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.theme = theme;
    state.load_status = LoadStatus::Ready;
    let general = channel(10, "general")?;
    let general_id = general.id;
    state.channels = vec![general];
    state.active_channel_id = Some(general_id);
    state.rebuild_sidebar();
    Ok((state, general_id))
}

fn sample_revisions(ch_id: Uuid) -> Result<Vec<PostRevision>, serde_json::Error> {
    Ok(vec![
        revision(
            30,
            ch_id,
            (2, true, 1_765_026_060_000),
            "Deploy v2.1 to production\nCheck metrics",
        )?,
        revision(
            29,
            ch_id,
            (1, false, 1_765_026_000_000),
            "Deploy v2.0 to staging\nCheck metrics",
        )?,
    ])
}

#[test]
fn wide_and_narrow_diff_view_render_cleanly() -> TestResult {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, ch_id) = seeded_state(Theme::from_preset(ThemePreset::Kerm))?;
    let mut modal = EditHistoryModalState::loading(1, Uuid::from_u128(30), ch_id);
    modal.loading = false;
    modal.revisions = sample_revisions(ch_id)?;
    state.open_overlay(Overlay::EditHistory(Box::new(modal)));

    let wide = render_text(&state, 120, 36)?;
    assert!(wide.contains("Edit History (2) · Diff"));
    assert!(wide.contains("v2 · Current"));
    assert!(wide.contains("v1 · Original"));
    assert!(wide.contains("v1 → v2"));
    assert!(wide.contains("- Deploy v2.0 to staging"));
    assert!(wide.contains("+ Deploy v2.1 to production"));

    let narrow = render_text(&state, 80, 24)?;
    assert!(narrow.contains("Edit History (2) · Diff"));
    assert!(narrow.contains("v2 · Current"));
    assert!(narrow.contains("v1 → v2"));
    Ok(())
}

#[test]
fn loading_empty_full_confirm_error_and_no_color_states_render() -> TestResult {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, ch_id) = seeded_state(Theme::monochrome())?;

    // Loading state
    let loading = EditHistoryModalState::loading(1, Uuid::from_u128(30), ch_id);
    state.open_overlay(Overlay::EditHistory(Box::new(loading)));
    let loading_text = render_text(&state, 80, 24)?;
    assert!(loading_text.contains("Edit History"));
    assert!(loading_text.contains("Loading edit history"));

    // Empty state
    if let Overlay::EditHistory(m) = &mut state.overlay {
        m.loading = false;
    }
    let empty_text = render_text(&state, 80, 24)?;
    assert!(empty_text.contains("No edit history available."));

    // Full view + inline confirm on v1
    if let Overlay::EditHistory(m) = &mut state.overlay {
        m.revisions = sample_revisions(ch_id)?;
        m.selected = 1;
        m.preview_mode = EditHistoryPreviewMode::Full;
        m.confirming_restore = true;
    }
    let confirm_text = render_text(&state, 120, 36)?;
    assert!(confirm_text.contains("Edit History (2) · Full"));
    assert!(confirm_text.contains("Deploy v2.0 to staging"));
    assert!(confirm_text.contains("Restore v1"));
    assert!(confirm_text.contains("Confirm"));

    // Inline error row
    if let Overlay::EditHistory(m) = &mut state.overlay {
        m.confirming_restore = false;
        m.error = Some("You do not have permission to restore this message (HTTP 403).".to_owned());
    }
    let error_text = render_text(&state, 120, 36)?;
    assert!(error_text.contains("⚠ You do not have permission"));
    assert!(error_text.contains("Restore"));
    Ok(())
}
