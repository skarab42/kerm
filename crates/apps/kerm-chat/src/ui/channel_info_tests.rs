//! Deterministic `TestBackend` UI rendering tests for the Channel Info & Members modal.

use kerm_chat_api::models::user::PresenceState;
use kerm_chat_core::channel_info::ChannelInfoTab;
use uuid::Uuid;

use crate::{
    action::channel_info_tests::{
        make_test_user, sample_channel_info_snapshot, setup_channel_info_state,
    },
    state::{AddMemberPickerState, AppState, ChannelInfoConfirm, ChannelInfoModalState, Overlay},
    test_helpers::render_app_to_string,
};

fn fixture_state(tab: ChannelInfoTab) -> AppState {
    let mut state = setup_channel_info_state("system_user", "O");
    let ch_id = Uuid::from_u128(10);
    state
        .statuses
        .insert(Uuid::from_u128(99), PresenceState::Online);
    state
        .statuses
        .insert(Uuid::from_u128(200), PresenceState::Away);
    let mut modal = ChannelInfoModalState::open(ch_id, tab);
    modal.loading = false;
    modal.snapshot = Some(sample_channel_info_snapshot(ch_id, true));
    state.open_overlay(Overlay::ChannelInfo(Box::new(modal)));
    state
}

#[test]
fn info_tab_renders_metadata_stats_and_quick_actions_at_120x36_and_80x24()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let state = fixture_state(ChannelInfoTab::Info);
    for (w, h) in [(120, 36), (80, 24)] {
        let text = render_app_to_string(&state, w, h)?;
        for needle in [
            "# General · Channel Info",
            "Info",
            "Members (3)",
            "TOPIC",
            "Ship weekly releases",
            "PURPOSE",
            "Engineering coordination",
            "3 members",
            "1 guests",
            "2 pinned",
            "5 files",
            "QUICK ACTIONS",
            "Favorite",
            "Mute",
            "Notifications",
            "Copy Link",
        ] {
            assert!(
                text.contains(needle),
                "missing {needle:?} in Info tab at {w}x{h}:\n{text}"
            );
        }
        let regions = state.layout.get();
        assert!(regions.overlay_modal.width > 0);
        assert!(regions.channel_info_tabs[0].width > 0);
        assert!(regions.channel_info_tabs[1].width > 0);
        assert!(regions.overlay_list.height >= 4);
    }
    Ok(())
}

#[test]
fn members_tab_renders_grouped_sections_and_badges_at_120x36_and_80x24()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let state = fixture_state(ChannelInfoTab::Members);
    for (w, h) in [(120, 36), (80, 24)] {
        let text = render_app_to_string(&state, w, h)?;
        for needle in [
            "CHANNEL ADMINS (1)",
            "Alice Admin",
            "Admin",
            "TEAMS (1)",
            "Platform Team",
            "4 members",
            "MEMBERS (2)",
            "Bob Builder",
            "Carol Guest",
            "Guest",
            "Load more members…",
            "PENDING INVITATIONS (1)",
            "guest@partner.example",
            "Pending",
            "[a] Add",
        ] {
            assert!(
                text.contains(needle),
                "missing {needle:?} in Members tab at {w}x{h}:\n{text}"
            );
        }
    }
    Ok(())
}

#[test]
fn add_member_submode_and_inline_confirm_render_cleanly_at_120x36_and_80x24()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = fixture_state(ChannelInfoTab::Members);
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        let mut add = AddMemberPickerState::open(1);
        add.loading = false;
        add.candidates = vec![make_test_user(400, "eve", "Eve Newcomer")];
        modal.add_member = Some(add);
    }
    for (w, h) in [(120, 36), (80, 24)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(
            text.contains("Search workspace users to add…") && text.contains("Eve Newcomer"),
            "missing add-member UI at {w}x{h}:\n{text}"
        );
    }

    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.add_member = None;
        modal.pending_confirm = Some(ChannelInfoConfirm::RemoveMember {
            user_id: Uuid::from_u128(200),
            label: "Bob Builder".to_owned(),
        });
    }
    for (w, h) in [(120, 36), (80, 24)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(
            text.contains("Remove Bob Builder from this channel?") && text.contains("Confirm"),
            "missing inline confirm banner at {w}x{h}:\n{text}"
        );
    }
    Ok(())
}

#[test]
fn loading_and_french_locale_render_cleanly() -> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("fr");
    let mut state = fixture_state(ChannelInfoTab::Info);
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.loading = true;
        modal.snapshot = None;
    }
    let text = render_app_to_string(&state, 80, 24)?;
    for needle in [
        "Infos du canal",
        "Infos",
        "Membres",
        "Chargement des infos du canal…",
        "ACTIONS RAPIDES",
        "Copier le lien",
    ] {
        assert!(text.contains(needle), "missing {needle:?} in fr:\n{text}");
    }
    Ok(())
}
