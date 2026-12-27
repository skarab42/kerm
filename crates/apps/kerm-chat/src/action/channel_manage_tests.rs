//! Reducer and command tests for `/channel create`, `/rename`, `/header`, `/purpose`,
//! Create Channel modal, and Edit Channel modal.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::channel_lifecycle::ChannelEditField;
use uuid::Uuid;

use super::{
    Action, ChannelLifecycleAction, Effect, QueryEffect, SessionEffect,
    browse_channels_tests::{fixture_channel, seeded_browse_state},
    reduce,
};
use crate::state::{BannerKind, CreateChannelField, FocusPane, Overlay};

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn shift_tab() -> Action {
    Action::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT))
}

fn run_command(state: &mut crate::state::AppState, cmd: &str) -> Vec<Effect> {
    state.replace_composer_text(cmd);
    reduce(state, key(KeyCode::Enter))
}

fn has_channel_mutation_effect(effects: &[Effect]) -> bool {
    effects.iter().any(|e| {
        matches!(
            e,
            Effect::Session(
                SessionEffect::CreateChannel { .. } | SessionEffect::PatchChannel { .. }
            )
        )
    })
}

#[test]
fn channel_create_modal_validates_and_submits_private_channel() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_browse_state();

    let effects = run_command(&mut state, "/channel create");
    assert!(!has_channel_mutation_effect(&effects));
    assert!(matches!(state.overlay, Overlay::CreateChannel(_)));

    assert_eq!(reduce(&mut state, key(KeyCode::Enter)), []);
    assert!(matches!(
        &state.overlay,
        Overlay::CreateChannel(m) if m.error.is_some() && !m.submitting
    ));

    assert_eq!(
        reduce(&mut state, Action::Paste("Platform Ops".to_owned())),
        []
    );
    assert_eq!(reduce(&mut state, shift_tab()), []);
    assert!(matches!(
        &state.overlay,
        Overlay::CreateChannel(m) if m.focus == CreateChannelField::Kind && m.error.is_none()
    ));
    assert_eq!(reduce(&mut state, key(KeyCode::Char(' '))), []);

    let submit_effects = reduce(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        &state.overlay,
        Overlay::CreateChannel(m) if m.submitting && m.error.is_none()
    ));
    assert!(state.needs_tick());
    let req = submit_effects.iter().find_map(|e| match e {
        Effect::Session(SessionEffect::CreateChannel { request, .. }) => Some(request.as_ref()),
        _ => None,
    });
    assert_eq!(req.map(|r| r.name.as_str()), Some("platform-ops"));
    assert_eq!(req.map(|r| r.display_name.as_str()), Some("Platform Ops"));
    assert_eq!(req.map(|r| r.kind), Some(ChannelType::Private));
}

#[test]
fn channel_created_dismisses_modal_clears_preview_and_opens_channel() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, unjoined) = seeded_browse_state();
    run_command(&mut state, "/channel create");
    state.preview_channel = Some(unjoined);

    let created = fixture_channel(300, ChannelType::Private, "platform-ops", "Platform Ops");
    let created_id = created.id;
    let generation = state.workspace_generation;
    let open_effects = reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::Created {
            generation,
            channel: Box::new(created),
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(!state.is_previewing_channel());
    assert_eq!(state.active_channel_id, Some(created_id));
    assert_eq!(state.focus, FocusPane::Composer);
    assert!(state.has_channel_entry(created_id));
    assert!(open_effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == created_id
    )));
    assert!(open_effects.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::WatchChannel { channel_id, .. }) if *channel_id == created_id
    )));
    assert!(
        open_effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.kind == BannerKind::Info && b.text.contains("Platform Ops"))
    );
}

#[test]
fn channel_create_failed_with_quota_shows_inline_quota_error_in_modal() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_browse_state();

    run_command(&mut state, "/channel create");
    if let Overlay::CreateChannel(m) = &mut state.overlay {
        m.submitting = true;
    }

    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::CreateFailed {
            generation,
            message: "raw server error".to_owned(),
            is_quota: true,
        }),
    );

    assert!(matches!(
        &state.overlay,
        Overlay::CreateChannel(m)
            if !m.submitting
                && m.error
                    .as_deref()
                    .is_some_and(|msg| msg.contains("workspace plan limit"))
    ));
}

#[test]
fn bare_rename_header_purpose_open_prefilled_modals_and_submit_patches() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, mut general, _) = seeded_browse_state();
    general.header = Some("Old header".to_owned());
    general.purpose = Some("Old purpose".to_owned());
    state.channels = vec![general.clone()];
    state.rebuild_sidebar();

    let cases = [
        ("/rename", ChannelEditField::DisplayName, "General"),
        ("/header", ChannelEditField::Header, "Old header"),
        ("/purpose", ChannelEditField::Purpose, "Old purpose"),
    ];
    for (cmd, expected_field, expected_prefill) in cases {
        let effects = run_command(&mut state, cmd);
        assert!(!has_channel_mutation_effect(&effects));
        assert!(matches!(
            &state.overlay,
            Overlay::ChannelEdit(m)
                if m.channel_id == general.id
                    && m.field == expected_field
                    && m.input == expected_prefill
        ));
        let submit = reduce(&mut state, key(KeyCode::Enter));
        assert!(submit.iter().any(|e| matches!(
            e,
            Effect::Session(SessionEffect::PatchChannel { channel_id, field, .. })
                if *channel_id == general.id && *field == expected_field
        )));
        state.dismiss_overlay();
    }
}

#[test]
fn inline_rename_header_purpose_dispatch_patch_directly() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, _) = seeded_browse_state();

    let rename_fx = run_command(&mut state, "/rename Platform");
    assert_eq!(state.overlay, Overlay::None);
    assert!(rename_fx.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::PatchChannel { channel_id, field, request, .. })
            if *channel_id == general.id
                && *field == ChannelEditField::DisplayName
                && request.display_name.as_deref() == Some("Platform")
    )));

    let header_fx = run_command(&mut state, "/header Deploy freeze");
    assert!(header_fx.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::PatchChannel { channel_id, field, request, .. })
            if *channel_id == general.id
                && *field == ChannelEditField::Header
                && request.header.as_deref() == Some("Deploy freeze")
    )));

    let purpose_fx = run_command(&mut state, "/purpose Release coordination");
    assert!(purpose_fx.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::PatchChannel { channel_id, field, request, .. })
            if *channel_id == general.id
                && *field == ChannelEditField::Purpose
                && request.purpose.as_deref() == Some("Release coordination")
    )));
}

#[test]
fn channel_patched_updates_local_metadata_and_refreshes_channels() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, _) = seeded_browse_state();
    let mut updated = general.clone();
    updated.display_name = "Platform".to_owned();
    updated.header = Some("Deploy freeze".to_owned());
    updated.purpose = Some("Release coordination".to_owned());

    let generation = state.workspace_generation;
    let patched_fx = reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::Patched {
            generation,
            channel: Box::new(updated),
            field: ChannelEditField::DisplayName,
        }),
    );
    assert!(
        patched_fx
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
    let local = state.channels.iter().find(|c| c.id == general.id);
    assert_eq!(local.map(|c| c.display_name.as_str()), Some("Platform"));
    assert_eq!(
        local.and_then(|c| c.header.as_deref()),
        Some("Deploy freeze")
    );
    assert_eq!(
        local.and_then(|c| c.purpose.as_deref()),
        Some("Release coordination")
    );
    assert_eq!(
        state.active_channel_entry().map(|e| e.label.as_str()),
        Some("Platform")
    );
}

#[test]
fn rename_header_purpose_reject_dm_and_gm_channels() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_browse_state();

    for (id, kind, name, label) in [
        (400, ChannelType::Direct, "u1__u2", "Alice"),
        (401, ChannelType::Group, "gm1", "Group"),
    ] {
        let ch = fixture_channel(id, kind, name, label);
        state.channels.push(ch.clone());
        state.active_channel_id = Some(ch.id);
        state.rebuild_sidebar();
        for cmd in ["/rename New", "/header Topic", "/purpose Goal", "/rename"] {
            let fx = run_command(&mut state, cmd);
            assert!(
                !has_channel_mutation_effect(&fx),
                "{cmd} should be rejected on {kind:?}"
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
}

#[test]
fn rename_header_purpose_reject_previewed_unjoined_channels() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, unjoined) = seeded_browse_state();
    state.preview_channel = Some(unjoined.clone());
    state.active_channel_id = Some(unjoined.id);

    for (field, arg) in [
        (ChannelEditField::DisplayName, Some("Foo".to_owned())),
        (ChannelEditField::Header, Some("Bar".to_owned())),
        (ChannelEditField::Purpose, Some("Baz".to_owned())),
        (ChannelEditField::Header, None),
    ] {
        let fx = super::channel_manage::cmd_edit_channel_field(
            &mut state,
            super::composer_submit::ComposerTarget::Channel,
            field,
            arg,
        );
        assert_eq!(fx, [], "{field:?} should be rejected in preview mode");
        assert_eq!(state.overlay, Overlay::None);
        assert!(
            state
                .banner
                .as_ref()
                .is_some_and(|b| b.kind == BannerKind::Error)
        );
    }
}

#[test]
fn patch_failed_sets_inline_modal_error_when_open_or_banner_otherwise() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, _) = seeded_browse_state();

    run_command(&mut state, "/rename");
    if let Overlay::ChannelEdit(m) = &mut state.overlay {
        m.submitting = true;
    }
    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::PatchFailed {
            generation,
            channel_id: general.id,
            message: "Forbidden".to_owned(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelEdit(m) if !m.submitting && m.error.as_deref() == Some("Forbidden")
    ));

    state.dismiss_overlay();
    reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::PatchFailed {
            generation,
            channel_id: Uuid::from_u128(999),
            message: "Server error".to_owned(),
        }),
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.kind == BannerKind::Error && b.text == "Server error")
    );
}

fn ctrl(c: char) -> Action {
    Action::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
}

fn read_form_input(overlay: &Overlay) -> &str {
    match overlay {
        Overlay::CategoryInput(m) => m.text(),
        Overlay::CreateChannel(m) => &m.display_name,
        Overlay::ChannelEdit(m) => &m.input,
        Overlay::ConvertGm(m) => &m.display_name,
        _ => "",
    }
}

fn assert_text_form_modal_keymap(
    state: &mut crate::state::AppState,
    open: impl Fn(&mut crate::state::AppState),
    is_submit_effect: impl Fn(&Effect) -> bool,
) {
    open(state);
    assert_eq!(reduce(state, key(KeyCode::Enter)).len(), 0);
    let _ = reduce(state, key(KeyCode::Char('y')));
    let _ = reduce(state, key(KeyCode::Char('q')));
    assert!(read_form_input(&state.overlay).ends_with("yq"));

    let submitted = reduce(state, ctrl('y'));
    assert!(submitted.iter().any(is_submit_effect));

    open(state);
    assert_eq!(reduce(state, ctrl('x')).len(), 0);
    assert!(matches!(state.overlay, Overlay::None));
}

#[test]
fn text_input_form_modals_dispatch_custom_nav_confirm_and_cancel() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, _) = seeded_browse_state();
    state.keymap = crate::keymap::ChatKeymap::load(
        kerm_tui::KeymapPreset::Default,
        &kerm_tui::KeymapFile::parse_toml(
            "[common.global]\ndismiss = []\n\
             [common.nav]\nconfirm = [\"Ctrl+Y\"]\ncancel = [\"Ctrl+X\"]\n",
        ),
    );

    assert_text_form_modal_keymap(
        &mut state,
        |s| {
            s.open_overlay(Overlay::CategoryInput(Box::new(
                crate::state::CategoryInputModalState::open_create(),
            )));
        },
        |e| matches!(e, Effect::Post(super::PostEffect::CreateCategory(_))),
    );
    assert_text_form_modal_keymap(
        &mut state,
        |s| s.open_overlay(Overlay::CreateChannel(Box::default())),
        |e| matches!(e, Effect::Session(SessionEffect::CreateChannel { .. })),
    );
    let general_id = general.id;
    assert_text_form_modal_keymap(
        &mut state,
        |s| {
            s.open_overlay(Overlay::ChannelEdit(Box::new(
                crate::state::ChannelEditModalState::open(
                    general_id,
                    "general".to_owned(),
                    ChannelEditField::DisplayName,
                    "General".to_owned(),
                ),
            )));
        },
        |e| matches!(e, Effect::Session(SessionEffect::PatchChannel { .. })),
    );
    assert_text_form_modal_keymap(
        &mut state,
        |s| {
            s.open_overlay(Overlay::ConvertGm(Box::new(
                crate::state::ConvertGmModalState::open(
                    Uuid::from_u128(77),
                    "alice, bob".to_owned(),
                ),
            )));
        },
        |e| matches!(e, Effect::Query(QueryEffect::ConvertGroupMessage(_))),
    );
}
