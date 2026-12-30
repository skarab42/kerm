//! Deterministic `TestBackend` tests verifying dynamic keymap label resolution, unbinding,
//! `en`/`fr` 80×24 layout fitting, and `modal_cancel_btn` hit-testing across chat modal footers.

use kerm_chat_api::{
    Subdomain,
    models::{channel::ChannelType, user::CustomStatus},
};
use kerm_chat_core::{BroadcastMention, channel_info::ChannelInfoTab};
use kerm_tui::{KeymapFile, KeymapPreset, ThemePreset};
use ratatui::{Terminal, backend::TestBackend, layout::Rect};
use uuid::Uuid;

use crate::{
    i18n::TestLocaleGuard,
    keymap::ChatKeymap,
    state::{
        AppState, BroadcastConfirmState, BroadcastSendTarget, CategoryInputModalState,
        ChannelInfoConfirm, ChannelInfoModalState, MediaPreviewContent, MediaPreviewState,
        MediaPreviewTextCache, Overlay, PinnedModalState, QuickSwitcherState, RemindPickerState,
        SearchModalState, StatusPickerState, WorkspacePickerState,
    },
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn draw_and_capture(state: &AppState) -> Result<(String, String), std::convert::Infallible> {
    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
    terminal.draw(|frame| crate::ui::draw(frame, state))?;
    let buf = terminal.backend().buffer();
    let cancel_rect = state.layout.get().modal_cancel_btn;
    let cancel_slice = if cancel_rect.height > 0 {
        (cancel_rect.x..cancel_rect.right())
            .map(|x| buf[(x, cancel_rect.y)].symbol())
            .collect::<String>()
    } else {
        String::new()
    };
    let rendered = crate::test_helpers::render_app_to_string(state, 80, 24)?;
    Ok((rendered, cancel_slice))
}

fn load_keymap(preset: KeymapPreset, toml: &str) -> ChatKeymap {
    ChatKeymap::load(preset, &KeymapFile::parse_toml(toml))
}

fn sample_text_preview() -> Result<MediaPreviewState, Box<dyn std::error::Error>> {
    Ok(MediaPreviewState {
        request_id: 1,
        subdomain: Subdomain::parse("acme")?,
        gallery: Vec::new(),
        gallery_index: 0,
        title: "notes.txt".to_owned(),
        subtitle: "1.2 KB".to_owned(),
        content: MediaPreviewContent::Text {
            raw: "hello world".to_owned(),
            is_markdown: false,
            scroll: 0,
            scroll_x: 0,
            truncated: false,
        },
        open_file: Some(("file1".to_owned(), "notes.txt".to_owned())),
        open_url: None,
        text_cache: MediaPreviewTextCache::default(),
    })
}

#[test]
fn media_preview_footer_updates_copy_keycap_and_cancel_hit_rect_in_en_and_fr() -> TestResult {
    let custom = load_keymap(
        KeymapPreset::Default,
        "[common.global]\ndismiss = [\"Ctrl+Q\"]\n\
         [common.nav]\ncancel = []\n\
         [chat.messages]\ncopy = [\"c\"]\nopen_media = [\"e\"]\nsave_media = [\"w\"]\n",
    );
    let unbound = load_keymap(
        KeymapPreset::Default,
        "[common.global]\ndismiss = []\n\
         [common.nav]\nmove_up = []\nmove_down = []\ncancel = []\n\
         [chat.messages]\ncopy = []\nopen_media = []\nsave_media = []\n",
    );

    for (locale, copy_lbl, open_lbl, save_lbl, close_lbl) in [
        ("en", "Copy", "Open", "Save", "Close"),
        ("fr", "Copier", "Ouvrir", "Sauver", "Fermer"),
    ] {
        let _locale = TestLocaleGuard::set(locale);
        let mut state = AppState::new(ThemePreset::Kerm);
        state.keymap = custom.clone();
        state.open_overlay(Overlay::MediaPreview(Box::new(sample_text_preview()?)));

        let (text, cancel_slice) = draw_and_capture(&state)?;
        assert!(
            text.contains(&format!("c {copy_lbl}")),
            "expected c {copy_lbl} in {locale}:\n{text}"
        );
        assert!(
            text.contains(&format!("e {open_lbl}")),
            "expected e {open_lbl} in {locale}:\n{text}"
        );
        assert!(
            text.contains(&format!("w {save_lbl}")),
            "expected w {save_lbl} in {locale}:\n{text}"
        );
        assert!(!text.contains(&format!("y {copy_lbl}")));
        assert_eq!(cancel_slice, format!("Ctrl+Q {close_lbl}"));

        state.keymap = unbound.clone();
        let (unbound_text, unbound_cancel) = draw_and_capture(&state)?;
        assert_eq!(state.layout.get().modal_cancel_btn, Rect::default());
        assert_eq!(unbound_cancel, "");
        assert!(!unbound_text.contains(copy_lbl));
        assert!(!unbound_text.contains(close_lbl));
    }
    Ok(())
}

#[test]
fn pinned_modal_footer_resolves_custom_and_unbound_keymap_in_en_and_fr() -> TestResult {
    let custom = load_keymap(
        KeymapPreset::Default,
        "[common.global]\ndismiss = [\"Ctrl+Q\"]\n\
         [common.nav]\nconfirm = [\"Ctrl+Y\"]\nmove_up = [\"p\"]\nmove_down = [\"n\"]\ncancel = []\n",
    );
    let unbound_confirm = load_keymap(
        KeymapPreset::Default,
        "[common.global]\ndismiss = []\n\
         [common.nav]\nconfirm = []\nmove_up = []\nmove_down = []\ncancel = []\n",
    );

    for (locale, jump_lbl, nav_lbl, close_lbl) in [
        ("en", "Jump", "Navigate", "Close"),
        ("fr", "Aller", "Naviguer", "Fermer"),
    ] {
        let _locale = TestLocaleGuard::set(locale);
        let mut state = AppState::new(ThemePreset::Kerm);
        state.keymap = custom.clone();
        state.open_overlay(Overlay::PinnedPosts(Box::new(PinnedModalState {
            channel_id: Uuid::from_u128(1),
            channel_label: "#General".to_owned(),
            loading: false,
            posts: Vec::new(),
            selected: 0,
            error: None,
            request_id: 1,
        })));

        let (text, cancel_slice) = draw_and_capture(&state)?;
        assert!(text.contains(&format!("Ctrl+Y/g {jump_lbl}")));
        assert!(text.contains(&format!("p/n {nav_lbl}")));
        assert_eq!(cancel_slice, format!("Ctrl+Q {close_lbl}"));

        state.keymap = unbound_confirm.clone();
        let (unbound_text, _) = draw_and_capture(&state)?;
        assert!(unbound_text.contains(&format!("g {jump_lbl}")));
        assert!(!unbound_text.contains(nav_lbl));
        assert!(!unbound_text.contains(close_lbl));
        assert_eq!(state.layout.get().modal_cancel_btn, Rect::default());
    }
    Ok(())
}

#[test]
fn status_picker_footer_resolves_clear_custom_status_override_and_unbinding() -> TestResult {
    let custom = load_keymap(
        KeymapPreset::Default,
        "[common.global]\ndismiss = [\"q\"]\n\
         [common.nav]\nconfirm = [\"y\"]\ncancel = []\n\
         [chat.modals]\nclear_custom_status = [\"X\"]\n",
    );
    let unbound = load_keymap(
        KeymapPreset::Default,
        "[common.global]\ndismiss = []\n\
         [common.nav]\nconfirm = []\ncancel = []\n\
         [chat.modals]\nclear_custom_status = []\n",
    );

    for (locale, apply_lbl, clear_lbl, cancel_lbl) in [
        ("en", "Apply", "Clear custom", "Cancel"),
        ("fr", "Appliquer", "Effacer perso", "Annuler"),
    ] {
        let _locale = TestLocaleGuard::set(locale);
        let mut state = AppState::new(ThemePreset::Kerm);
        state.my_custom_status = Some(CustomStatus {
            emoji: "coffee".to_owned(),
            text: "Coffee break".to_owned(),
        });
        state.keymap = custom.clone();
        state.open_overlay(Overlay::StatusPicker(StatusPickerState { selected: 0 }));

        let (text, cancel_slice) = draw_and_capture(&state)?;
        assert!(text.contains(&format!("y {apply_lbl}")));
        assert!(text.contains(&format!("X {clear_lbl}")));
        assert_eq!(cancel_slice, format!("q {cancel_lbl}"));

        state.keymap = unbound.clone();
        let (unbound_text, _) = draw_and_capture(&state)?;
        assert!(!unbound_text.contains(clear_lbl));
        assert!(!unbound_text.contains(cancel_lbl));
        assert_eq!(state.layout.get().modal_cancel_btn, Rect::default());
    }
    Ok(())
}

#[test]
fn search_saved_tab_footer_resolves_unsave_post_focus_and_dismiss_in_en_and_fr() -> TestResult {
    let custom = load_keymap(
        KeymapPreset::Default,
        "[common.global]\ndismiss = [\"q\"]\nfocus_next = [\"F6\"]\n\
         [common.nav]\ncancel = []\n\
         [chat.modals]\nunsave_post = [\"Ctrl+X\"]\n",
    );
    let unbound = load_keymap(
        KeymapPreset::Default,
        "[common.global]\ndismiss = []\nfocus_next = []\n\
         [common.nav]\nconfirm = []\nmove_up = []\nmove_down = []\ncancel = []\n\
         [chat.modals]\nunsave_post = []\n",
    );

    for (locale, unsave_lbl, close_lbl) in [("en", "Unsave", "Close"), ("fr", "Retirer", "Fermer")]
    {
        let _locale = TestLocaleGuard::set(locale);
        let mut state = AppState::new(ThemePreset::Kerm);
        state.keymap = custom.clone();
        let modal = SearchModalState::open_saved(&state.theme, &state.keymap.common);
        state.open_overlay(Overlay::Search(Box::new(modal)));

        let (text, cancel_slice) = draw_and_capture(&state)?;
        assert!(
            text.contains(&format!("Ctrl+X {unsave_lbl}")),
            "expected Ctrl+X {unsave_lbl} in {locale}:\n{text}"
        );
        assert!(text.contains("F6 "));
        assert_eq!(cancel_slice, format!("q {close_lbl}"));

        state.keymap = unbound.clone();
        let (unbound_text, _) = draw_and_capture(&state)?;
        assert!(!unbound_text.contains(unsave_lbl));
        assert!(!unbound_text.contains(close_lbl));
        assert_eq!(state.layout.get().modal_cancel_btn, Rect::default());

        // Bare-printable unsave_post falls through to non-printable binding, or is omitted if only bare.
        state.keymap = load_keymap(
            KeymapPreset::Default,
            "[chat.modals]\nunsave_post = [\"x\", \"Ctrl+U\"]\n",
        );
        let (fallback_text, _) = draw_and_capture(&state)?;
        assert!(fallback_text.contains(&format!("Ctrl+U {unsave_lbl}")));
        assert!(!fallback_text.contains(&format!("x {unsave_lbl}")));

        state.keymap = load_keymap(
            KeymapPreset::Default,
            "[chat.modals]\nunsave_post = [\"x\"]\n",
        );
        let (bare_only_text, _) = draw_and_capture(&state)?;
        assert!(!bare_only_text.contains(unsave_lbl));
    }
    Ok(())
}

#[test]
fn filterable_and_channel_info_confirm_footers_resolve_vim_keymap() -> TestResult {
    let vim_bare_confirm = load_keymap(
        KeymapPreset::Vim,
        "[common.global]\ndismiss = [\"q\"]\n\
         [common.nav]\nconfirm = [\"y\"]\ncancel = []\n",
    );
    let vim_ctrl_confirm = load_keymap(
        KeymapPreset::Vim,
        "[common.global]\ndismiss = [\"Ctrl+Q\"]\n\
         [common.nav]\nconfirm = [\"Ctrl+Y\"]\ncancel = []\n",
    );

    for (locale, cancel_lbl) in [("en", "Cancel"), ("fr", "Annuler")] {
        let _locale = TestLocaleGuard::set(locale);

        // QuickSwitcher (filterable): Vim skips bare k/j -> ↑/↓, omits bare-char confirm y
        let mut state = AppState::new(ThemePreset::Kerm);
        state.keymap = vim_bare_confirm.clone();
        state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState::default()));
        let (sw_bare, sw_bare_cancel) = draw_and_capture(&state)?;
        assert!(sw_bare.contains("↑/↓ ") && !sw_bare.contains("k/j ") && !sw_bare.contains(" y "));
        assert_eq!(sw_bare_cancel, format!("q {cancel_lbl}"));

        // QuickSwitcher (filterable): non-printable confirm Ctrl+Y is displayed
        state.keymap = vim_ctrl_confirm.clone();
        let (sw_ctrl, sw_ctrl_cancel) = draw_and_capture(&state)?;
        assert!(sw_ctrl.contains("↑/↓ ") && sw_ctrl.contains("Ctrl+Y "));
        assert_eq!(sw_ctrl_cancel, format!("Ctrl+Q {cancel_lbl}"));

        // ChannelInfo (inline pending_confirm): dynamic ConfirmNoOrCancel -> n/Ctrl+Q
        let mut info_confirm =
            ChannelInfoModalState::open(Uuid::from_u128(1), ChannelInfoTab::Members);
        info_confirm.pending_confirm = Some(ChannelInfoConfirm::RemoveMember {
            user_id: Uuid::from_u128(9),
            label: "bob".to_owned(),
        });
        state.open_overlay(Overlay::ChannelInfo(Box::new(info_confirm)));
        let (ci_confirm_text, ci_confirm_cancel) = draw_and_capture(&state)?;
        assert!(
            ci_confirm_text.contains(&format!("n/Ctrl+Q {cancel_lbl}")),
            "expected n/Ctrl+Q {cancel_lbl} in {locale}:\n{ci_confirm_text}"
        );
        assert_ne!(state.layout.get().modal_cancel_btn, Rect::default());
        assert_eq!(ci_confirm_cancel, format!("n/Ctrl+Q {cancel_lbl}"));
    }
    Ok(())
}

#[test]
fn text_input_form_modals_omit_bare_confirm_while_confirm_dialogs_keep_it() -> TestResult {
    let bare_confirm = load_keymap(
        KeymapPreset::Default,
        "[common.global]\ndismiss = [\"Ctrl+Q\"]\n\
         [common.nav]\nconfirm = [\"y\"]\ncancel = []\n",
    );
    let ctrl_confirm = load_keymap(
        KeymapPreset::Default,
        "[common.global]\ndismiss = [\"Ctrl+Q\"]\n\
         [common.nav]\nconfirm = [\"Ctrl+Y\"]\ncancel = []\n",
    );

    for (locale, cancel_lbl) in [("en", "Cancel"), ("fr", "Annuler")] {
        let _locale = TestLocaleGuard::set(locale);
        let mut state = AppState::new(ThemePreset::Kerm);
        state.keymap = bare_confirm.clone();

        // CategoryInput (text-input form modal): omits bare-printable y confirm keycap.
        state.open_overlay(Overlay::CategoryInput(Box::new(
            CategoryInputModalState::open_create(),
        )));
        let (input_bare, input_cancel) = draw_and_capture(&state)?;
        assert!(
            !input_bare.contains(" y "),
            "CategoryInput must omit bare-printable y in {locale}:\n{input_bare}"
        );
        assert_eq!(input_cancel, format!("Ctrl+Q {cancel_lbl}"));

        // Non-printable confirm Ctrl+Y is displayed in CategoryInput.
        state.keymap = ctrl_confirm.clone();
        let (input_ctrl, _) = draw_and_capture(&state)?;
        assert!(
            input_ctrl.contains("Ctrl+Y "),
            "CategoryInput must render non-printable Ctrl+Y in {locale}:\n{input_ctrl}"
        );

        // BroadcastConfirm (non-text confirmation dialog): keeps bare-printable y.
        state.keymap = bare_confirm.clone();
        state.open_overlay(Overlay::BroadcastConfirm(Box::new(BroadcastConfirmState {
            target: BroadcastSendTarget::Channel {
                channel_id: Uuid::from_u128(1),
            },
            channel_name: "general".to_owned(),
            channel_kind: ChannelType::Public,
            member_count: 42,
            raw_trimmed: "@all hello".to_owned(),
            message: "@all hello".to_owned(),
            mentions: vec![BroadcastMention::All],
        })));
        let (broadcast_text, broadcast_cancel) = draw_and_capture(&state)?;
        assert!(
            broadcast_text.contains(" y "),
            "BroadcastConfirm must render y in {locale}:\n{broadcast_text}"
        );
        assert_eq!(broadcast_cancel, format!("Ctrl+Q {cancel_lbl}"));
    }
    Ok(())
}

#[test]
fn non_filterable_modal_footers_retain_vim_nav_and_bare_confirm_in_en_and_fr() -> TestResult {
    let vim_bare_confirm = load_keymap(
        KeymapPreset::Vim,
        "[common.global]\ndismiss = [\"q\"]\n\
         [common.nav]\nconfirm = [\"y\"]\ncancel = []\n",
    );

    for (locale, cancel_lbl, close_lbl) in [("en", "Cancel", "Close"), ("fr", "Annuler", "Fermer")]
    {
        let _locale = TestLocaleGuard::set(locale);
        let mut state = AppState::new(ThemePreset::Kerm);
        state.keymap = vim_bare_confirm.clone();

        let info = ChannelInfoModalState::open(Uuid::from_u128(1), ChannelInfoTab::Info);
        state.open_overlay(Overlay::ChannelInfo(Box::new(info)));
        let (ci_text, ci_cancel) = draw_and_capture(&state)?;
        assert!(ci_text.contains("k/j ") && ci_text.contains(" y "));
        assert_eq!(ci_cancel, format!("q {close_lbl}"));

        let remind =
            RemindPickerState::open(Uuid::from_u128(2), "hi".to_owned(), true, &state.theme);
        state.open_overlay(Overlay::RemindPicker(Box::new(remind)));
        let (rm_text, rm_cancel) = draw_and_capture(&state)?;
        assert!(rm_text.contains("k/j ") && rm_text.contains("Tab ") && rm_text.contains(" y "));
        assert_eq!(rm_cancel, format!("q {cancel_lbl}"));

        state.open_overlay(Overlay::WorkspacePicker(WorkspacePickerState {
            selected: 0,
        }));
        let (ws_text, ws_cancel) = draw_and_capture(&state)?;
        assert!(ws_text.contains("Tab/k/j ") && ws_text.contains(" y "));
        assert_eq!(ws_cancel, format!("q {cancel_lbl}"));
    }
    Ok(())
}

#[test]
fn scroll_badge_renders_vim_g_and_omits_key_when_unbound() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let ch_id = Uuid::from_u128(10);
    let mut state = AppState::new(ThemePreset::Kerm);
    state
        .channels
        .push(kerm_chat_api::models::channel::Channel {
            id: ch_id,
            team_id: Some(Uuid::from_u128(1)),
            kind: ChannelType::Public,
            name: "general".to_owned(),
            display_name: "General".to_owned(),
            header: None,
            purpose: None,
            creator_id: None,
            last_post_at: 0,
            last_root_post_at: 0,
            total_msg_count: 0,
            total_msg_count_root: 0,
            delete_at: 0,
        });
    state.rebuild_sidebar();
    state.active_channel_id = Some(ch_id);
    state.stream.scroll_from_bottom.set(5);

    let (default_out, _) = draw_and_capture(&state)?;
    assert!(
        default_out.contains("↑ 5l · End"),
        "default scroll badge:\n{default_out}"
    );

    state.keymap = ChatKeymap::from_preset(KeymapPreset::Vim);
    let (vim_out, _) = draw_and_capture(&state)?;
    assert!(vim_out.contains("↑ 5l · G"), "vim scroll badge:\n{vim_out}");

    state.keymap = load_keymap(KeymapPreset::Default, "[chat.messages]\njump_bottom = []\n");
    let (unbound_out, _) = draw_and_capture(&state)?;
    assert!(
        unbound_out.contains("↑ 5l") && !unbound_out.contains("↑ 5l ·"),
        "unbound scroll badge must omit key suffix:\n{unbound_out}"
    );
    Ok(())
}

#[test]
fn dynamic_toasts_and_modal_footers_reflect_custom_overrides() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let custom = load_keymap(
        KeymapPreset::Default,
        "[common.global]\nfocus_next = [\"F6\"]\ndismiss = [\"Ctrl+Q\"]\n\
         [common.modal]\nfilter_prev = [\"Ctrl+Left\"]\nfilter_next = [\"Ctrl+Right\"]\n\
         [chat.modals]\nfile_open = [\"F8\"]\nfile_jump_to_post = [\"F9\"]\n\
         [chat.channel_info]\nfile_save = [\"w\"]\n",
    );

    let mut state = AppState::new(ThemePreset::Kerm);
    state.keymap = custom.clone();
    state.set_info("Saved!".to_owned());
    let (toast_custom, _) = draw_and_capture(&state)?;
    assert!(toast_custom.contains("Ctrl+Q Dismiss"), "{toast_custom}");

    state.keymap = load_keymap(KeymapPreset::Default, "[common.global]\ndismiss = []\n");
    let (toast_unbound, _) = draw_and_capture(&state)?;
    assert!(
        toast_unbound.contains("Saved!") && !toast_unbound.contains("Esc Dismiss"),
        "{toast_unbound}"
    );

    state.clear_banner();
    state.keymap = custom;
    state.open_overlay(Overlay::ScheduleModal(Box::new(
        crate::state::ScheduleModalState::open_create(crate::state::ScheduleModalMode::Create {
            channel_id: Uuid::from_u128(1),
            root_id: None,
            message: "hi".to_owned(),
            attachments: Vec::new(),
            priority: None,
            source: crate::state::ScheduleSource::ChannelComposer,
        }),
    )));
    let (sched_out, _) = draw_and_capture(&state)?;
    assert!(
        sched_out.contains("F6 Custom") && !sched_out.contains("Tab Custom"),
        "{sched_out}"
    );

    let info = ChannelInfoModalState::open(Uuid::from_u128(1), ChannelInfoTab::Files);
    state.open_overlay(Overlay::ChannelInfo(Box::new(info)));
    let (files_out, _) = draw_and_capture(&state)?;
    assert!(
        files_out.contains("Ctrl+←/→")
            && files_out.contains("F8 Open")
            && files_out.contains("w Save")
            && files_out.contains("F9 Post"),
        "{files_out}"
    );
    Ok(())
}

#[test]
fn unbound_drafts_and_priority_omit_literal_keycaps() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    state.keymap = load_keymap(
        KeymapPreset::Default,
        "[chat.composer]\nschedule_message = []\nmessage_priority = []\n",
    );

    state.main_view = crate::state::MainView::Drafts;
    state.drafts_view.tab = crate::state::DraftsTab::Scheduled;
    let (drafts_out, _) = draw_and_capture(&state)?;
    assert!(
        !drafts_out.contains("Alt+Shift+S") && drafts_out.contains("/schedule"),
        "{drafts_out}"
    );

    state.main_view = crate::state::MainView::Channel;
    state.composer_priority = kerm_chat_core::messages::ComposerPriority {
        level: kerm_chat_api::models::post::PostPriorityLevel::Urgent,
        requested_ack: true,
        persistent_notifications: false,
    };
    let (prio_out, _) = draw_and_capture(&state)?;
    assert!(
        prio_out.contains("URGENT") && !prio_out.contains("Alt+m"),
        "{prio_out}"
    );
    Ok(())
}

#[test]
fn schedule_usage_and_draft_delete_badge_omit_literals_when_unbound() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let ch_id = Uuid::from_u128(11);
    let mut state = AppState::new(ThemePreset::Kerm);
    state.keymap = load_keymap(
        KeymapPreset::Default,
        "[chat.composer]\nschedule_message = []\n[chat.drafts]\ndelete = []\n",
    );
    state.active_channel_id = Some(ch_id);
    state.focus = crate::state::FocusPane::Composer;
    state.composer.insert_str("/schedule");
    let _ = crate::action::reduce(
        &mut state,
        crate::action::Action::Key(kerm_tui::event::KeyEvent::new(
            kerm_tui::event::KeyCode::Enter,
            kerm_tui::event::Modifiers::NONE,
        )),
    );
    let banner = state.banner.as_ref().map(|b| b.text.as_str());
    assert_eq!(banner, Some("Usage: /schedule <when> <message>."));

    state.clear_banner();
    state
        .drafts
        .restore_failed_delete(crate::state::DraftEntry {
            channel_id: ch_id,
            root_id: None,
            message: "unsent draft".to_owned(),
            priority: None,
            update_at: 1_700_000_000_000,
            delete_failed: true,
        });
    state.main_view = crate::state::MainView::Drafts;
    state.drafts_view.tab = crate::state::DraftsTab::Drafts;
    let (drafts_out, _) = draw_and_capture(&state)?;
    assert!(
        drafts_out.contains("[delete failed]") && !drafts_out.contains("press d to retry"),
        "{drafts_out}"
    );
    Ok(())
}

#[test]
fn file_save_error_open_blocked_resolves_key_by_active_overlay() {
    use kerm_chat_core::attachments::FileSaveError;

    let _locale = TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    state.keymap = load_keymap(
        KeymapPreset::Default,
        "[chat.messages]\nsave_media = [\"S\"]\n[chat.channel_info]\nfile_save = [\"w\"]\n",
    );
    let trigger = |s: &mut AppState| {
        let _ = crate::action::reduce(
            s,
            crate::action::Action::Media(crate::action::MediaAction::FileSaveError(
                FileSaveError::OpenBlocked("run.sh".to_owned()),
            )),
        );
        s.banner.as_ref().map(|b| b.text.clone())
    };

    assert_eq!(
        trigger(&mut state).as_deref(),
        Some("Refused to execute run.sh — press S to save it instead.")
    );

    let info = ChannelInfoModalState::open(Uuid::from_u128(1), ChannelInfoTab::Files);
    state.open_overlay(Overlay::ChannelInfo(Box::new(info)));
    assert_eq!(
        trigger(&mut state).as_deref(),
        Some("Refused to execute run.sh — press w to save it instead.")
    );

    let search = SearchModalState::open_search("", &state.theme, &state.keymap.common);
    state.open_overlay(Overlay::Search(Box::new(search)));
    assert_eq!(
        trigger(&mut state).as_deref(),
        Some("Refused to execute run.sh — save it instead.")
    );
}
