//! Deterministic `TestBackend` UI rendering tests for the `Move to…` category picker modal.

use kerm_chat_core::sidebar::MoveTarget;
use kerm_tui::ThemePreset;
use uuid::Uuid;

use crate::{
    state::{AppState, MoveChannelModalState, Overlay},
    test_helpers::render_app_to_string,
};

fn state_with_move_modal(channel_label: &str) -> AppState {
    let mut state = AppState::new(ThemePreset::default());
    let targets = vec![
        MoveTarget {
            category_id: "fav_1".to_owned(),
            kind: "favorites".to_owned(),
            display_name: "Favorites".to_owned(),
            is_current: false,
        },
        MoveTarget {
            category_id: "cat_ops".to_owned(),
            kind: "custom".to_owned(),
            display_name: "Ops & Infra".to_owned(),
            is_current: true,
        },
        MoveTarget {
            category_id: "ch_1".to_owned(),
            kind: "channels".to_owned(),
            display_name: "Channels".to_owned(),
            is_current: false,
        },
    ];
    state.open_overlay(Overlay::MoveChannel(Box::new(MoveChannelModalState::open(
        Uuid::from_u128(10),
        channel_label.to_owned(),
        targets,
    ))));
    state
}

#[test]
fn move_channel_modal_renders_cleanly_at_80x24_and_120x36() -> Result<(), std::convert::Infallible>
{
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let state = state_with_move_modal("general");

    for (width, height) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, width, height)?;

        assert!(
            text.contains("Move #general to…"),
            "missing modal title at {width}x{height}:\n{text}"
        );
        assert!(
            text.contains("★ Favorites"),
            "missing Favorites star row at {width}x{height}:\n{text}"
        );
        assert!(
            text.contains("Ops & Infra") && text.contains("● (current)"),
            "missing current custom category tag at {width}x{height}:\n{text}"
        );
        assert!(
            text.contains("# Channels"),
            "missing Channels row at {width}x{height}:\n{text}"
        );
        assert!(
            text.contains("↵") && text.contains("Move") && text.contains("Cancel"),
            "missing footer hints at {width}x{height}:\n{text}"
        );

        let regions = state.layout.get();
        assert!(regions.overlay_modal.width > 0);
        assert!(regions.overlay_list.height > 0);
        assert!(regions.modal_cancel_btn.width > 0);
    }
    Ok(())
}

#[test]
fn move_channel_modal_truncates_and_sanitizes_long_channel_titles()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let state = state_with_move_modal(
        "very-long-channel-name-with-\x1b[31mansi\x1b[0m-and-extra-padding-to-truncate",
    );
    let text = render_app_to_string(&state, 80, 24)?;
    assert!(!text.contains('\x1b'));
    assert!(text.contains("Move #very-long-channel"));
    assert!(text.contains('…'));
    Ok(())
}

#[test]
fn help_modal_displays_category_reorder_and_sidebar_actions_at_80x24()
-> Result<(), std::convert::Infallible> {
    for (preset, expected_reorder) in [
        (kerm_tui::KeymapPreset::Default, "Shift+↑/↓"),
        (kerm_tui::KeymapPreset::Vim, "K/J"),
    ] {
        for locale in ["en", "fr"] {
            let _locale = crate::i18n::TestLocaleGuard::set(locale);
            let mut state = AppState::new(ThemePreset::default());
            state.apply_keymap(preset);
            state.open_overlay(Overlay::Help);
            let text = render_app_to_string(&state, 80, 24)?;
            assert!(
                text.contains("f/M") && text.contains(expected_reorder),
                "missing sidebar category bindings ({preset:?}, {locale}):\n{text}"
            );
            state.help_scroll = state.layout.get().overlay_max_scroll;
            let bottom = render_app_to_string(&state, 80, 24)?;
            assert!(
                bottom.contains("/quit | /q"),
                "/help modal missing /quit | /q ({preset:?}, {locale}):\n{bottom}"
            );
        }
    }
    Ok(())
}

#[test]
fn simple_picker_footer_resolves_custom_keymap_and_unbinding_in_en_and_fr()
-> Result<(), std::convert::Infallible> {
    let custom_file = kerm_tui::KeymapFile::parse_toml(
        "[common.global]\ndismiss = [\"Ctrl+G\"]\n\
         [common.nav]\nconfirm = [\"Ctrl+Y\"]\ncancel = []\n",
    );
    let unbound_file = kerm_tui::KeymapFile::parse_toml(
        "[common.global]\ndismiss = []\n\
         [common.nav]\ncancel = []\n",
    );

    for (locale, confirm_lbl, cancel_lbl) in
        [("en", "Move", "Cancel"), ("fr", "Déplacer", "Annuler")]
    {
        let _locale = crate::i18n::TestLocaleGuard::set(locale);
        let mut state = state_with_move_modal("general");
        state.keymap =
            crate::keymap::ChatKeymap::load(kerm_tui::KeymapPreset::Default, &custom_file);

        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24))?;
        terminal.draw(|frame| crate::ui::draw(frame, &state))?;
        let regions = state.layout.get();
        let buf = terminal.backend().buffer();
        let cancel_slice: String = (regions.modal_cancel_btn.x..regions.modal_cancel_btn.right())
            .map(|x| buf[(x, regions.modal_cancel_btn.y)].symbol())
            .collect();
        assert_eq!(cancel_slice, format!("Ctrl+G {cancel_lbl}"));
        let text = render_app_to_string(&state, 80, 24)?;
        assert!(
            text.contains(&format!("Ctrl+Y {confirm_lbl}"))
                && text.contains(&format!("Ctrl+G {cancel_lbl}")),
            "expected custom footer in {locale}:\n{text}"
        );
        assert!(
            !text.contains(&format!("Esc {cancel_lbl}"))
                && !text.contains(&format!("↵ {confirm_lbl}"))
        );

        state.keymap =
            crate::keymap::ChatKeymap::load(kerm_tui::KeymapPreset::Default, &unbound_file);
        let unbound_text = render_app_to_string(&state, 80, 24)?;
        assert_eq!(
            state.layout.get().modal_cancel_btn,
            ratatui::layout::Rect::default()
        );
        assert!(!unbound_text.contains(cancel_lbl));
    }
    Ok(())
}
