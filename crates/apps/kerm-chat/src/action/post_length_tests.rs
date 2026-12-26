//! TEA reducer tests for `MaxPostSize` propagation and composer submit length guards.

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::{server::Server, user::CurrentUser};
use uuid::Uuid;

use super::{Action, Effect, PostEffect, reduce};
use crate::{
    state::{AppState, BannerKind, EditingPost, FocusPane, Overlay, ScheduledPostEntry},
    test_helpers::{ready_general_state, test_post},
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn seeded_length_state(max_post_size: usize) -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
    let (mut state, ch_id) = ready_general_state();
    let srv: Server = serde_json::from_str(
        r#"{"id":"00000000-0000-0000-0000-000000000001","name":"acme","display_name":"Acme","team_id":"00000000-0000-0000-0000-000000000001"}"#,
    )?;
    let me: CurrentUser = serde_json::from_str(
        r#"{"id":"00000000-0000-0000-0000-000000000010","user_id":10,"username":"me"}"#,
    )?;
    let me_id = me.id;
    state.servers = vec![srv];
    state.me = Some(me);
    state.max_post_size = max_post_size;
    state.focus = FocusPane::Composer;
    Ok((state, ch_id, me_id))
}

fn assert_blocked_with_error(state: &AppState, effects: &[Effect]) {
    assert!(effects.is_empty(), "expected no effects, got {effects:?}");
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
}

fn press_enter(state: &mut AppState) -> Vec<Effect> {
    reduce(
        state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    )
}

#[test]
fn oversized_channel_message_and_escaped_slash_are_blocked_while_slash_commands_pass() -> TestResult
{
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_length_state(10)?;

    // Plain oversized message is blocked and keeps composer text intact.
    state.replace_composer_text("12345678901");
    let effects = press_enter(&mut state);
    assert_blocked_with_error(&state, &effects);
    assert_eq!(state.composer.lines().join("\n"), "12345678901");
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text.contains("11/10"))
    );

    // Escaped `//` oversized literal message (11 chars after stripping one `/`) is blocked.
    state.clear_banner();
    state.replace_composer_text("//1234567890");
    let effects = press_enter(&mut state);
    assert_blocked_with_error(&state, &effects);
    assert_eq!(state.composer.lines().join("\n"), "//1234567890");

    // Local slash command longer than max_post_size is NOT blocked.
    state.clear_banner();
    state.replace_composer_text("/search very long search query");
    let _ = press_enter(&mut state);
    assert!(matches!(state.overlay, Overlay::Search(_)));
    assert_eq!(state.composer.lines().join("\n"), "");
    Ok(())
}

#[test]
fn oversized_thread_reply_is_blocked_and_preserves_thread_composer_text() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, me_id) = seeded_length_state(10)?;
    let root = test_post(Uuid::from_u128(101), ch_id, me_id, "root");
    state.open_thread(ch_id, root);
    state.focus = FocusPane::ThreadComposer;
    state.replace_thread_composer_text("abcdefghijk");

    let effects = press_enter(&mut state);
    assert_blocked_with_error(&state, &effects);
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.composer.lines().join("\n")),
        Some("abcdefghijk".to_owned())
    );
    Ok(())
}

#[test]
fn oversized_post_edit_is_blocked_and_keeps_edit_mode_and_text() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = seeded_length_state(10)?;
    state.editing_post = Some(EditingPost {
        post_id: Uuid::from_u128(55),
        channel_id: ch_id,
        in_thread: false,
    });
    state.replace_composer_text("0123456789x");

    let effects = press_enter(&mut state);
    assert_blocked_with_error(&state, &effects);
    assert!(state.editing_post.is_some());
    assert_eq!(state.composer.lines().join("\n"), "0123456789x");
    Ok(())
}

#[test]
fn oversized_scheduled_post_modal_slash_and_edit_are_blocked_and_preserve_text() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = seeded_length_state(10)?;

    // 1. Alt+S schedule modal from oversized composer text is blocked.
    state.replace_composer_text("0123456789x");
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::ALT)),
    );
    assert_blocked_with_error(&state, &effects);
    assert!(matches!(state.overlay, Overlay::None));
    assert_eq!(state.composer.lines().join("\n"), "0123456789x");

    // 2. `/schedule +10m <oversized>` is blocked and preserves composer text.
    state.clear_banner();
    state.replace_composer_text("/schedule +10m 0123456789x");
    let effects = press_enter(&mut state);
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::CreateScheduledPost(_))))
    );
    assert_eq!(
        state.composer.lines().join("\n"),
        "/schedule +10m 0123456789x"
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );

    // 3. Scheduled post edit is blocked and keeps editing_scheduled + composer text intact.
    state.clear_banner();
    state.editing_scheduled = Some(ScheduledPostEntry {
        id: Uuid::from_u128(77),
        channel_id: ch_id,
        root_id: None,
        message: "short".to_owned(),
        scheduled_at: 1_900_000_000_000,
        processed_at: 0,
        update_at: 0,
        file_ids: Vec::new(),
        props: BTreeMap::new(),
        priority: None,
        error_code: String::new(),
    });
    state.replace_composer_text("0123456789x");
    let effects = press_enter(&mut state);
    assert_blocked_with_error(&state, &effects);
    assert!(state.editing_scheduled.is_some());
    assert_eq!(state.composer.lines().join("\n"), "0123456789x");
    Ok(())
}

#[test]
fn oversized_slash_me_is_blocked_in_main_and_thread_composers() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, me_id) = seeded_length_state(10)?;

    // Action is max_post_size - 1 (9 chars), so formatted `_{action}_` is 11 chars (> 10).
    let raw = "/me 123456789";
    state.replace_composer_text(raw);
    let effects = press_enter(&mut state);
    assert_blocked_with_error(&state, &effects);
    assert_eq!(state.composer.lines().join("\n"), raw);
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text.contains("11/10"))
    );

    // Same boundary check in the thread composer.
    state.clear_banner();
    let root = test_post(Uuid::from_u128(102), ch_id, me_id, "root");
    state.open_thread(ch_id, root);
    state.focus = FocusPane::ThreadComposer;
    state.replace_thread_composer_text(raw);
    let effects = press_enter(&mut state);
    assert_blocked_with_error(&state, &effects);
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.composer.lines().join("\n")),
        Some(raw.to_owned())
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text.contains("11/10"))
    );
    Ok(())
}

#[test]
fn oversized_slash_msg_is_blocked_and_preserves_composer_text() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_length_state(10)?;

    let raw = "/msg alice 12345678901";
    state.replace_composer_text(raw);
    let effects = press_enter(&mut state);
    assert_blocked_with_error(&state, &effects);
    assert_eq!(state.composer.lines().join("\n"), raw);
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text.contains("11/10"))
    );
    Ok(())
}
