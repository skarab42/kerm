//! Deterministic `TestBackend` UI rendering tests for the Channel Info & Members modal.

use kerm_chat_api::models::user::PresenceState;
use kerm_chat_core::{channel_info::ChannelInfoTab, search::FileTypeFilter};
use uuid::Uuid;

use crate::{
    action::channel_info_tests::{
        make_test_file, make_test_user, sample_channel_info_snapshot, setup_channel_info_state,
        setup_preview_channel_info_state,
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
            "Files (5)",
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
        assert!(regions.channel_info_tabs[2].width > 0);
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

#[test]
fn files_tab_renders_chips_rows_and_limitation_at_120x36_and_80x24()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = fixture_state(ChannelInfoTab::Files);
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.files.loaded = true;
        modal.files.has_limitation = true;
        modal.files.results = vec![
            make_test_file(
                "f1",
                "roadmap.pdf",
                "pdf",
                "application/pdf",
                Some(Uuid::from_u128(501)),
            ),
            make_test_file("f2", "diagram.png", "png", "image/png", None),
        ];
    }
    for (w, h) in [(120, 36), (80, 24)] {
        let text = render_app_to_string(&state, w, h)?;
        for needle in [
            "Files (5)",
            "All",
            "Docs",
            "roadmap.pdf",
            "[PDF]",
            "diagram.png",
            "[PNG]",
            "History limited by kSuite plan",
            "Preview",
            "Open",
            "Save",
        ] {
            assert!(
                text.contains(needle),
                "missing {needle:?} in Files tab at {w}x{h}:\n{text}"
            );
        }
        if w >= 120 {
            assert!(
                text.contains("Post"),
                "missing Post hint at {w}x{h}:\n{text}"
            );
        }
        let regions = state.layout.get();
        assert!(regions.channel_info_file_chips[0].width > 0);
        assert!(regions.overlay_list.height >= 2);
    }
    Ok(())
}

#[test]
fn files_tab_renders_loading_empty_and_error_states() -> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = fixture_state(ChannelInfoTab::Files);
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.files.loading = true;
    }
    assert!(render_app_to_string(&state, 80, 24)?.contains("Loading channel files…"));

    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.files.loading = false;
        modal.files.loaded = true;
        modal.files.filter = FileTypeFilter::All;
    }
    assert!(render_app_to_string(&state, 80, 24)?.contains("No files shared in this channel yet."));

    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.files.filter = FileTypeFilter::Images;
    }
    assert!(
        render_app_to_string(&state, 80, 24)?.contains("No Images files found in this channel.")
    );

    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.files.error = Some("Server timeout".to_owned());
    }
    assert!(render_app_to_string(&state, 80, 24)?.contains("Server timeout"));
    Ok(())
}

#[test]
fn preview_mode_hides_membership_quick_actions_and_member_management_hints()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, preview_id) = setup_preview_channel_info_state();
    let mut modal = ChannelInfoModalState::open(preview_id, ChannelInfoTab::Info);
    modal.loading = false;
    modal.snapshot = Some(sample_channel_info_snapshot(preview_id, false));
    state.open_overlay(Overlay::ChannelInfo(Box::new(modal)));

    let info_text = render_app_to_string(&state, 120, 36)?;
    assert!(
        info_text.contains("Copy Link"),
        "expected Copy Link in preview Info tab:\n{info_text}"
    );
    for hidden in ["Favorite", "Mute", "Notifications"] {
        assert!(
            !info_text.contains(hidden),
            "unexpected membership action {hidden:?} in preview Info tab:\n{info_text}"
        );
    }
    assert_eq!(state.layout.get().overlay_list.height, 1);

    if let Overlay::ChannelInfo(m) = &mut state.overlay {
        m.set_tab(ChannelInfoTab::Members);
    }
    let members_text = render_app_to_string(&state, 120, 36)?;
    assert!(
        members_text.contains("CHANNEL ADMINS (1)") && members_text.contains("Bob Builder"),
        "expected read-only member list in preview Members tab:\n{members_text}"
    );
    for hidden in ["[a] Add", "Role", "Remove"] {
        assert!(
            !members_text.contains(hidden),
            "unexpected member management hint {hidden:?} in preview Members tab:\n{members_text}"
        );
    }
    Ok(())
}
