//! Deterministic `TestBackend` UI rendering tests for Create Channel and Edit Channel modals
//! at `80×24` and `120×36`.

use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::channel_lifecycle::ChannelEditField;
use kerm_tui::ThemePreset;
use uuid::Uuid;

use crate::{
    state::{
        AppState, ChannelEditModalState, ConvertGmModalState, CreateChannelField,
        CreateChannelModalState, Overlay,
    },
    test_helpers::render_app_to_string,
};

#[test]
fn create_channel_modal_renders_default_and_slug_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::default());
    let mut modal = CreateChannelModalState::open();
    modal.display_name = "Platform Ops".to_owned();
    state.open_overlay(Overlay::CreateChannel(Box::new(modal)));

    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(text.contains("New Channel"), "missing title:\n{text}");
        assert!(
            text.contains("(●) # Public") && text.contains("( ) 🔒") && text.contains("Private"),
            "missing default public radio:\n{text}"
        );
        assert!(
            text.contains("Platform Ops") && text.contains("platform-ops"),
            "missing display name or derived slug:\n{text}"
        );
        assert!(
            text.contains("Create") && text.contains("Cancel"),
            "missing footer buttons:\n{text}"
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
fn create_channel_modal_renders_private_error_and_spinner_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::default());

    let mut err_modal = CreateChannelModalState::open();
    err_modal.kind = ChannelType::Private;
    err_modal.focus = CreateChannelField::Kind;
    err_modal.error = Some("Channel display name cannot be empty.".to_owned());
    state.open_overlay(Overlay::CreateChannel(Box::new(err_modal)));

    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(
            text.contains("( ) # Public") && text.contains("(●) 🔒") && text.contains("Private"),
            "missing private radio:\n{text}"
        );
        assert!(
            text.contains("Channel display name cannot be empty."),
            "missing inline error:\n{text}"
        );
    }

    let mut submitting = CreateChannelModalState::open();
    submitting.display_name = "Security".to_owned();
    submitting.submitting = true;
    state.open_overlay(Overlay::CreateChannel(Box::new(submitting)));
    assert!(state.needs_tick());

    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(
            text.contains("Creating channel"),
            "missing submitting spinner:\n{text}"
        );
    }
    Ok(())
}

#[test]
fn create_channel_modal_preserves_two_line_error_without_clipping_at_80x24()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Charm);
    let mut modal = CreateChannelModalState::open();
    modal.error = Some(
        "Unable to create channel: workspace plan limit reached or insufficient permissions."
            .to_owned(),
    );
    state.open_overlay(Overlay::CreateChannel(Box::new(modal)));

    let text = render_app_to_string(&state, 80, 24)?;
    assert!(
        text.contains("Unable to create channel:") && text.contains("insufficient permissions."),
        "expected wrapped 2-line error without clipping at 80x24:\n{text}"
    );
    assert!(
        text.contains("Esc Cancel") && text.contains("↵ Create"),
        "expected footer buttons preserved below 2-line error:\n{text}"
    );
    Ok(())
}

#[test]
fn channel_edit_modal_renders_rename_header_purpose_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let ch_id = Uuid::from_u128(77);
    let cases = [
        (
            ChannelEditField::DisplayName,
            "Rename Channel",
            "Platform \x1b[31mOps\x1b[0m",
            "Platform Ops",
            "New Name",
        ),
        (
            ChannelEditField::Header,
            "Edit Channel Header",
            "general",
            "general",
            "Deploy freeze",
        ),
        (
            ChannelEditField::Purpose,
            "Edit Channel Purpose",
            "general",
            "general",
            "Coordinate releases",
        ),
    ];

    for (field, expected_title, raw_label, safe_label, value) in cases {
        let mut state = AppState::new(ThemePreset::default());
        let modal =
            ChannelEditModalState::open(ch_id, raw_label.to_owned(), field, value.to_owned());
        state.open_overlay(Overlay::ChannelEdit(Box::new(modal)));
        for (w, h) in [(80, 24), (120, 36)] {
            let text = render_app_to_string(&state, w, h)?;
            assert!(!text.contains('\x1b'));
            assert!(text.contains(expected_title), "missing title:\n{text}");
            assert!(text.contains(safe_label), "missing label:\n{text}");
            assert!(text.contains(value), "missing prefilled value:\n{text}");
            assert!(
                text.contains("Save") && text.contains("Cancel"),
                "missing footer buttons:\n{text}"
            );
        }
    }
    Ok(())
}

#[test]
fn channel_edit_modal_renders_inline_error_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::default());
    let mut modal = ChannelEditModalState::open(
        Uuid::from_u128(77),
        "general".to_owned(),
        ChannelEditField::DisplayName,
        String::new(),
    );
    modal.error = Some("Channel display name cannot be empty.".to_owned());
    state.open_overlay(Overlay::ChannelEdit(Box::new(modal)));

    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(
            text.contains("Channel display name cannot be empty."),
            "missing inline error:\n{text}"
        );
    }
    Ok(())
}

#[test]
fn archive_confirm_modal_renders_sanitized_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::default());
    state.open_overlay(Overlay::ChannelArchiveConfirm(Box::new(
        crate::state::ChannelArchiveConfirmState {
            channel_id: Uuid::from_u128(88),
            channel_label: "Legacy \x1b[31mOps\x1b[0m".to_owned(),
        },
    )));
    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(!text.contains('\x1b'));
        assert!(text.contains("Archive Channel"), "missing title:\n{text}");
        assert!(
            text.contains("#Legacy Ops"),
            "missing sanitized name:\n{text}"
        );
        assert!(
            text.contains("Archive") && text.contains("Cancel"),
            "missing buttons:\n{text}"
        );
        let r = state.layout.get();
        assert!(r.modal_confirm_btn.width > 0 && r.modal_cancel_btn.width > 0);
    }
    Ok(())
}

#[test]
fn privacy_confirm_modal_renders_both_directions_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let cases = [
        (
            ChannelType::Private,
            "Convert to Private Channel",
            "Make Private",
            "Public to Private",
        ),
        (
            ChannelType::Public,
            "Convert to Public Channel",
            "Make Public",
            "Private to Public",
        ),
    ];
    for (target_privacy, expected_title, expected_confirm, expected_phrase) in cases {
        let mut state = AppState::new(ThemePreset::default());
        state.open_overlay(Overlay::ChannelPrivacyConfirm(Box::new(
            crate::state::ChannelPrivacyConfirmState {
                channel_id: Uuid::from_u128(89),
                channel_label: "Platform".to_owned(),
                target_privacy,
            },
        )));
        for (w, h) in [(80, 24), (120, 36)] {
            let text = render_app_to_string(&state, w, h)?;
            assert!(text.contains(expected_title), "missing title:\n{text}");
            assert!(text.contains(expected_phrase), "missing body:\n{text}");
            assert!(
                text.contains(expected_confirm) && text.contains("Cancel"),
                "missing footer:\n{text}"
            );
        }
    }
    Ok(())
}

#[test]
fn browse_archived_modal_renders_restore_hint_at_80x24_and_120x36()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::default());
    let mut archived: kerm_chat_api::models::channel::Channel =
        serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(90),
            "team_id": Uuid::from_u128(100),
            "type": "O",
            "name": "old-ops",
            "display_name": "Old Ops",
            "delete_at": 1_700_000_000_000_u64,
        }))?;
    archived.purpose = Some("Retired channel".to_owned());
    state.open_overlay(Overlay::BrowseChannels(Box::new(
        crate::state::BrowseChannelsModalState {
            query: String::new(),
            filter: kerm_chat_core::channel_lifecycle::BrowseChannelFilter::Archived,
            hide_joined: false,
            channels: vec![archived],
            loading: false,
            error: None,
            selected: 0,
            search_gen: 1,
        },
    )));
    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(text.contains("Old Ops"), "missing channel:\n{text}");
        assert!(
            text.contains("Restore"),
            "missing Restore hint at {w}x{h}:\n{text}"
        );
    }
    Ok(())
}

#[test]
fn convert_gm_modal_renders_live_slug_at_80x24_and_120x36() -> Result<(), std::convert::Infallible>
{
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let gm_id = Uuid::from_u128(91);
    let mut state = AppState::new(ThemePreset::default());

    let mut modal = ConvertGmModalState::open(gm_id, "alice, \x1b[31mbob\x1b[0m".to_owned());
    modal.display_name = "Platform Squad".to_owned();
    state.open_overlay(Overlay::ConvertGm(Box::new(modal)));

    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(!text.contains('\x1b'));
        assert!(text.contains("Convert to Private Channel"), "{text}");
        assert!(text.contains("alice, bob"), "{text}");
        assert!(
            text.contains("Platform Squad") && text.contains("platform-squad"),
            "missing display name or live slug:\n{text}"
        );
        assert!(
            text.contains("Convert") && text.contains("Cancel"),
            "{text}"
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
fn convert_gm_modal_renders_error_and_submitting_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let gm_id = Uuid::from_u128(91);
    let mut state = AppState::new(ThemePreset::default());

    let mut err_modal = ConvertGmModalState::open(gm_id, "alice, bob".to_owned());
    err_modal.error = Some("Channel display name cannot be empty.".to_owned());
    state.open_overlay(Overlay::ConvertGm(Box::new(err_modal)));
    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(
            text.contains("Channel display name cannot be empty."),
            "missing inline error at {w}x{h}:\n{text}"
        );
    }

    let mut submitting = ConvertGmModalState::open(gm_id, "alice, bob".to_owned());
    submitting.display_name = "Platform Squad".to_owned();
    submitting.submitting = true;
    state.open_overlay(Overlay::ConvertGm(Box::new(submitting)));
    assert!(state.needs_tick());
    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(
            text.contains("Converting group message"),
            "missing submitting spinner at {w}x{h}:\n{text}"
        );
    }
    Ok(())
}
