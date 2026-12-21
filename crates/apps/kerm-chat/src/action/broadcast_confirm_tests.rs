//! Deterministic TEA reducer tests for `@all`/`@channel`/`@here` broadcast confirmation.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    server::Server,
    user::CurrentUser,
};
use kerm_chat_core::{
    BroadcastMention,
    attachments::{AttachmentSource, PendingAttachment},
};
use uuid::Uuid;

use super::{Action, Effect, PostEffect, QueryEffect, WorkspaceAction, reduce};
use crate::{
    state::{AppState, EditingPost, FocusPane, Overlay},
    test_helpers::{ready_general_state, test_post},
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn seeded_state() -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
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
    state.focus = FocusPane::Composer;
    Ok((state, ch_id, me_id))
}

fn channel_with_kind(id: Uuid, kind_code: &str, name: &str) -> Result<Channel, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "type": kind_code,
        "display_name": name,
        "name": name.to_ascii_lowercase(),
    }))
}

fn dummy_attachment() -> PendingAttachment {
    PendingAttachment {
        filename: "report.pdf".to_owned(),
        source: AttachmentSource::Path(PathBuf::from("report.pdf")),
        size: 128,
    }
}

fn press_key(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    reduce(state, Action::Key(KeyEvent::new(code, KeyModifiers::NONE)))
}

fn click_at(state: &mut AppState, column: u16, row: u16) -> Vec<Effect> {
    reduce(
        state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }),
    )
}

#[test]
fn large_public_channel_opens_modal_cancel_preserves_and_confirm_sends_with_attachments()
-> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = seeded_state()?;
    state.channel_member_counts.insert(ch_id, 42);
    state.replace_composer_text("Heads up @channel!");
    state.pending_attachments.push(dummy_attachment());

    // Submit triggers BroadcastConfirm without clearing composer or attachments.
    let effects = press_key(&mut state, KeyCode::Enter);
    assert_eq!(effects, Vec::new());
    assert!(matches!(
        &state.overlay,
        Overlay::BroadcastConfirm(c)
            if c.member_count == 42
                && c.channel_kind == ChannelType::Public
                && c.mentions == vec![BroadcastMention::Channel]
    ));
    assert_eq!(state.composer.lines().join("\n"), "Heads up @channel!");
    assert_eq!(state.pending_attachments.len(), 1);

    // Unrelated keys are trapped inside the modal.
    let effects = press_key(&mut state, KeyCode::Char('x'));
    assert_eq!(effects, Vec::new());
    assert!(matches!(state.overlay, Overlay::BroadcastConfirm(_)));

    // Esc cancels and preserves composer text + pending attachments.
    let effects = press_key(&mut state, KeyCode::Esc);
    assert_eq!(effects, Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.composer.lines().join("\n"), "Heads up @channel!");
    assert_eq!(state.pending_attachments.len(), 1);

    // Re-submit and confirm with Enter -> sends with attachments and clears composer.
    assert_eq!(press_key(&mut state, KeyCode::Enter), Vec::new());
    assert!(matches!(state.overlay, Overlay::BroadcastConfirm(_)));
    let effects = press_key(&mut state, KeyCode::Enter);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.composer.lines().join("\n"), "");
    assert_eq!(state.pending_attachments, Vec::new());
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessageWithAttachments(p))
            if p.channel_id == ch_id
                && p.root_post_id.is_none()
                && p.message == "Heads up @channel!"
                && p.attachments.len() == 1
    )));
    Ok(())
}

#[test]
fn large_private_channel_escaped_double_slash_and_mouse_confirm_work() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_state()?;
    let priv_id = Uuid::from_u128(200);
    state.channels = vec![channel_with_kind(priv_id, "P", "ops")?];
    state.active_channel_id = Some(priv_id);
    state.channel_member_counts.insert(priv_id, 5);
    state.replace_composer_text("//@all deploy now");

    assert_eq!(press_key(&mut state, KeyCode::Enter), Vec::new());
    assert!(matches!(
        &state.overlay,
        Overlay::BroadcastConfirm(c)
            if c.channel_kind == ChannelType::Private
                && c.member_count == 5
                && c.message == "/@all deploy now"
    ));

    // Render once to populate LayoutRegions, then click Cancel, reopen, and click Confirm.
    let _ = crate::test_helpers::render_app_to_string(&state, 80, 24)?;
    let cancel_btn = state.layout.get().modal_cancel_btn;
    let confirm_btn = state.layout.get().modal_confirm_btn;
    assert!(cancel_btn.width > 0 && confirm_btn.width > 0);

    assert_eq!(click_at(&mut state, cancel_btn.x, cancel_btn.y), Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.composer.lines().join("\n"), "//@all deploy now");

    assert_eq!(press_key(&mut state, KeyCode::Enter), Vec::new());
    let _ = crate::test_helpers::render_app_to_string(&state, 80, 24)?;
    let effects = click_at(&mut state, confirm_btn.x, confirm_btn.y);
    assert_eq!(state.overlay, Overlay::None);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage { channel_id, message, .. })
            if *channel_id == priv_id && message == "/@all deploy now"
    )));
    Ok(())
}

#[test]
fn thread_composer_large_channel_triggers_modal_cancel_and_confirm() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, me_id) = seeded_state()?;
    state.channel_member_counts.insert(ch_id, 12);
    let root_id = Uuid::from_u128(301);
    let root = test_post(root_id, ch_id, me_id, "root");
    state.open_thread(ch_id, root);
    state.focus = FocusPane::ThreadComposer;
    state.replace_thread_composer_text("Check this @here");

    // First submit opens modal without sending.
    assert_eq!(press_key(&mut state, KeyCode::Enter), Vec::new());
    assert!(matches!(state.overlay, Overlay::BroadcastConfirm(_)));

    // Esc cancels and preserves thread composer text.
    assert_eq!(press_key(&mut state, KeyCode::Esc), Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.composer.lines().join("\n")),
        Some("Check this @here".to_owned())
    );

    // Re-submit and confirm -> emits SendThreadReply.
    assert_eq!(press_key(&mut state, KeyCode::Enter), Vec::new());
    let effects = press_key(&mut state, KeyCode::Enter);
    assert_eq!(state.overlay, Overlay::None);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendThreadReply(p))
            if p.channel_id == ch_id
                && p.root_post_id == root_id
                && p.message == "Check this @here"
    )));
    Ok(())
}

#[test]
fn small_channel_dm_code_span_and_edit_send_directly_without_modal() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = seeded_state()?;

    // 1. Small channel (< 5) sends directly.
    state.channel_member_counts.insert(ch_id, 4);
    state.replace_composer_text("hi @all");
    let effects = press_key(&mut state, KeyCode::Enter);
    assert_eq!(state.overlay, Overlay::None);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage { message, .. }) if message == "hi @all"
    )));

    // 2. Large channel with code-span `@all` sends directly.
    state.channel_member_counts.insert(ch_id, 50);
    state.replace_composer_text("Use `@all` carefully");
    let effects = press_key(&mut state, KeyCode::Enter);
    assert_eq!(state.overlay, Overlay::None);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage { message, .. }) if message == "Use `@all` carefully"
    )));

    // 3. Post edit with `@all` in large channel does NOT trigger broadcast modal.
    state.editing_post = Some(EditingPost {
        post_id: Uuid::from_u128(55),
        channel_id: ch_id,
        in_thread: false,
    });
    state.replace_composer_text("edited @all");
    let effects = press_key(&mut state, KeyCode::Enter);
    assert_eq!(state.overlay, Overlay::None);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::EditPost { message, .. }) if message == "edited @all"
    )));

    // 4. DM channel with `@all` sends directly without stats check or modal.
    let dm_id = Uuid::from_u128(400);
    state.channels.push(channel_with_kind(dm_id, "D", "dm")?);
    state.active_channel_id = Some(dm_id);
    state.replace_composer_text("hey @all");
    let effects = press_key(&mut state, KeyCode::Enter);
    assert_eq!(state.overlay, Overlay::None);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage { channel_id, message, .. })
            if *channel_id == dm_id && message == "hey @all"
    )));
    Ok(())
}

fn expect_broadcast_stats_request(
    effects: &[Effect],
    expected_channel_id: Uuid,
) -> Result<u64, &'static str> {
    effects
        .iter()
        .find_map(|e| match e {
            Effect::Query(QueryEffect::LoadChannelStats {
                channel_id,
                broadcast_check_request_id: Some(id),
                ..
            }) if *channel_id == expected_channel_id => Some(*id),
            _ => None,
        })
        .ok_or("expected on-demand LoadChannelStats effect")
}

#[test]
fn uncached_stats_fetches_on_demand_guards_duplicates_and_opens_modal_when_large() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = seeded_state()?;
    let generation = state.workspace_generation;

    state.replace_composer_text("ping @all");
    let effects = press_key(&mut state, KeyCode::Enter);
    let req_id = expect_broadcast_stats_request(&effects, ch_id)?;
    assert_eq!(press_key(&mut state, KeyCode::Enter), Vec::new());

    let effects = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ChannelStatsLoaded {
            generation,
            channel_id: ch_id,
            broadcast_check_request_id: Some(req_id),
            member_count: Some(25),
        }),
    );
    assert_eq!(effects, Vec::new());
    assert_eq!(state.channel_member_counts.get(&ch_id), Some(&25));
    assert!(matches!(state.overlay, Overlay::BroadcastConfirm(_)));
    Ok(())
}

#[test]
fn uncached_stats_sends_immediately_when_small_or_fetch_fails() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = seeded_state()?;
    let generation = state.workspace_generation;

    // Small channel (< 5) -> sends immediately.
    state.replace_composer_text("ping @all");
    let effects = press_key(&mut state, KeyCode::Enter);
    let req_id = expect_broadcast_stats_request(&effects, ch_id)?;
    let effects = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ChannelStatsLoaded {
            generation,
            channel_id: ch_id,
            broadcast_check_request_id: Some(req_id),
            member_count: Some(3),
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage { message, .. }) if message == "ping @all"
    )));

    // Fetch failure (None) -> falls back to sending immediately.
    state.channel_member_counts.clear();
    state.replace_composer_text("ping @here");
    let effects = press_key(&mut state, KeyCode::Enter);
    let req_id = expect_broadcast_stats_request(&effects, ch_id)?;
    let effects = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::ChannelStatsLoaded {
            generation,
            channel_id: ch_id,
            broadcast_check_request_id: Some(req_id),
            member_count: None,
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage { message, .. }) if message == "ping @here"
    )));
    Ok(())
}
