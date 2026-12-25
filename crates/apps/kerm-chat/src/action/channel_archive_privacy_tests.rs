//! Reducer and command tests for `/archive`, `/unarchive`, `/privacy`, `/channel archive|unarchive|privacy`,
//! Browse Archived restore, and archive/privacy confirmation modals.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::channel_lifecycle::BrowseChannelFilter;
use uuid::Uuid;

use super::{
    Action, ChannelLifecycleAction, Effect, QueryEffect, SessionEffect,
    browse_channels_tests::{fixture_channel, seeded_browse_state},
    reduce,
};
use crate::state::{BannerKind, FocusPane, Overlay};

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn run_command(state: &mut crate::state::AppState, cmd: &str) -> Vec<Effect> {
    state.replace_composer_text(cmd);
    reduce(state, key(KeyCode::Enter))
}

fn assert_refreshed_with_info(state: &crate::state::AppState, effects: &[Effect], needle: &str) {
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.kind == BannerKind::Info && b.text.contains(needle))
    );
}

#[test]
fn archive_command_confirms_removes_active_channel_closes_thread_and_falls_back() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, _) = seeded_browse_state();
    let second = fixture_channel(202, ChannelType::Public, "ops", "Ops");
    state.channels.push(second.clone());
    state.rebuild_sidebar();
    let root_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(500),
        "channel_id": general.id,
        "user_id": Uuid::from_u128(99),
        "message": "hello",
        "create_at": 1_700_000_000_000_u64,
    }))
    .unwrap_or_else(|e| unreachable!("fixture post failed: {e}"));
    let _ = state.open_thread(general.id, root_post);
    state.focus = FocusPane::Composer;

    let _ = run_command(&mut state, "/archive");
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelArchiveConfirm(c) if c.channel_id == general.id
    ));
    state.focus = FocusPane::ThreadComposer;

    let confirm_fx = reduce(&mut state, key(KeyCode::Char('y')));
    assert_eq!(state.overlay, Overlay::None);
    assert!(confirm_fx.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::ArchiveChannel { channel_id, .. }) if *channel_id == general.id
    )));

    let generation = state.workspace_generation;
    let archived_fx = reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::Archived {
            generation,
            channel_id: general.id,
            channel_name: "General".to_owned(),
        }),
    );
    assert!(!state.has_channel_entry(general.id));
    assert!(state.thread.is_none());
    assert_eq!(state.active_channel_id, Some(second.id));
    assert!(archived_fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == second.id
    )));
    assert_refreshed_with_info(&state, &archived_fx, "General");
}

#[test]
fn archive_last_channel_clears_active_and_non_active_preserves_active() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, _) = seeded_browse_state();
    let second = fixture_channel(203, ChannelType::Public, "ops", "Ops");
    state.channels.push(second.clone());
    state.rebuild_sidebar();

    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::Archived {
            generation,
            channel_id: second.id,
            channel_name: "Ops".to_owned(),
        }),
    );
    assert_eq!(state.active_channel_id, Some(general.id));
    assert!(!state.has_channel_entry(second.id));

    let _ = reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::Archived {
            generation,
            channel_id: general.id,
            channel_name: "General".to_owned(),
        }),
    );
    assert_eq!(state.active_channel_id, None);
    assert!(state.channel_entries.is_empty());

    let _ = reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::ArchiveFailed {
            generation,
            message: "Archive forbidden".to_owned(),
        }),
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.kind == BannerKind::Error && b.text == "Archive forbidden")
    );
}

#[test]
fn unarchive_command_opens_browse_archived_and_restores_selected_channel() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, unjoined) = seeded_browse_state();

    let open_fx = run_command(&mut state, "/unarchive legacy");
    let search_gen = match &state.overlay {
        Overlay::BrowseChannels(m)
            if m.filter == BrowseChannelFilter::Archived && m.query == "legacy" && m.loading =>
        {
            m.search_gen
        }
        other => unreachable!("expected BrowseChannels(Archived), got {other:?}"),
    };
    assert!(open_fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::BrowseChannels(p))
            if p.filter == BrowseChannelFilter::Archived && p.query == "legacy" && !p.debounced
    )));

    let mut archived = fixture_channel(305, ChannelType::Public, "legacy-ops", "Legacy Ops");
    archived.delete_at = 1_700_000_000_000;
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::BrowseLoaded {
            generation,
            search_gen,
            channels: vec![archived.clone()],
        }),
    );

    let confirm_fx = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert!(confirm_fx.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::RestoreChannel { channel_id, .. })
            if *channel_id == archived.id
    )));

    let mut restored = archived;
    restored.delete_at = 0;
    let restored_id = restored.id;
    state.preview_channel = Some(unjoined);
    let restored_fx = reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::Restored {
            generation,
            channel: Box::new(restored),
        }),
    );
    assert!(!state.is_previewing_channel());
    assert_eq!(state.active_channel_id, Some(restored_id));
    assert_eq!(state.focus, FocusPane::Composer);
    assert!(state.has_channel_entry(restored_id));
    assert_refreshed_with_info(&state, &restored_fx, "Legacy Ops");
}

#[test]
fn privacy_command_converts_bidirectional_and_maps_quota_error() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, _) = seeded_browse_state();

    let _ = run_command(&mut state, "/privacy");
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelPrivacyConfirm(c)
            if c.channel_id == general.id && c.target_privacy == ChannelType::Private
    ));
    let to_priv_fx = reduce(&mut state, key(KeyCode::Enter));
    assert!(to_priv_fx.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::UpdateChannelPrivacy { channel_id, target_privacy, .. })
            if *channel_id == general.id && *target_privacy == ChannelType::Private
    )));

    let mut private_general = general.clone();
    private_general.kind = ChannelType::Private;
    let generation = state.workspace_generation;
    let updated_fx = reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::PrivacyUpdated {
            generation,
            channel: Box::new(private_general),
        }),
    );
    assert_refreshed_with_info(&state, &updated_fx, "General");
    assert_eq!(
        state.active_channel_entry().map(|e| e.channel.kind),
        Some(ChannelType::Private)
    );

    let _ = run_command(&mut state, "/channel privacy");
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelPrivacyConfirm(c)
            if c.channel_id == general.id && c.target_privacy == ChannelType::Public
    ));
    let _ = reduce(&mut state, key(KeyCode::Esc));
    assert_eq!(state.overlay, Overlay::None);

    let _ = reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::PrivacyFailed {
            generation,
            message: "raw".to_owned(),
            is_quota: true,
        }),
    );
    assert!(state.banner.as_ref().is_some_and(|b| {
        b.kind == BannerKind::Error && b.text.contains("workspace plan limit")
    }));
}

#[test]
fn archive_and_privacy_reject_previewed_and_dm_channels() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, unjoined) = seeded_browse_state();

    state.preview_channel = Some(unjoined.clone());
    state.active_channel_id = Some(unjoined.id);
    for fx in [
        super::channel_manage::cmd_archive(
            &mut state,
            super::composer_submit::ComposerTarget::Channel,
        ),
        super::channel_manage::cmd_privacy(
            &mut state,
            super::composer_submit::ComposerTarget::Channel,
        ),
    ] {
        assert_eq!(fx, [], "archive/privacy should be blocked in preview mode");
        assert_eq!(state.overlay, Overlay::None);
        assert!(
            state
                .banner
                .as_ref()
                .is_some_and(|b| b.kind == BannerKind::Error)
        );
    }

    state.preview_channel = None;
    let dm = fixture_channel(450, ChannelType::Direct, "u1__u2", "Alice");
    state.channels.push(dm.clone());
    state.active_channel_id = Some(dm.id);
    state.rebuild_sidebar();
    for cmd in ["/archive", "/privacy"] {
        let fx = run_command(&mut state, cmd);
        assert!(
            !fx.iter().any(|e| matches!(
                e,
                Effect::Session(
                    SessionEffect::ArchiveChannel { .. }
                        | SessionEffect::UpdateChannelPrivacy { .. }
                )
            )),
            "{cmd} should be rejected on DM"
        );
        assert_eq!(state.overlay, Overlay::None);
        assert!(
            state
                .banner
                .as_ref()
                .is_some_and(|b| b.kind == BannerKind::Error)
        );
    }
}
