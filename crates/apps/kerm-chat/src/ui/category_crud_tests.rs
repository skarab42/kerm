//! Deterministic `TestBackend` UI rendering tests for Create/Rename/Delete category modals
//! and `/help` modal 80×24 fit across all keymap presets and locales.

use kerm_tui::{KeymapPreset, ThemePreset};

use crate::{
    state::{AppState, CategoryDeleteConfirmState, CategoryInputModalState, Overlay},
    test_helpers::render_app_to_string,
};

#[test]
fn create_and_rename_category_modals_render_cleanly_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");

    let mut create_state = AppState::new(ThemePreset::default());
    let mut create_modal = CategoryInputModalState::open_create();
    create_modal.error = Some("Category name cannot be empty.".to_owned());
    create_state.open_overlay(Overlay::CategoryInput(Box::new(create_modal)));

    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&create_state, w, h)?;
        assert!(
            text.contains("New category"),
            "missing create title:\n{text}"
        );
        assert!(
            text.contains("Category name cannot be empty."),
            "missing inline error:\n{text}"
        );
        assert!(
            text.contains("Create") && text.contains("Cancel"),
            "missing footer buttons:\n{text}"
        );
        let regions = create_state.layout.get();
        assert!(regions.overlay_modal.width > 0);
        assert!(regions.modal_confirm_btn.width > 0);
        assert!(regions.modal_cancel_btn.width > 0);
    }

    let mut rename_state = AppState::new(ThemePreset::default());
    let rename_modal =
        CategoryInputModalState::open_rename("cat_ops".to_owned(), "Ops & Infra".to_owned());
    rename_state.open_overlay(Overlay::CategoryInput(Box::new(rename_modal)));

    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&rename_state, w, h)?;
        assert!(
            text.contains("Rename category"),
            "missing rename title:\n{text}"
        );
        assert!(
            text.contains("Ops & Infra"),
            "missing prefilled name:\n{text}"
        );
        assert!(
            text.contains("Rename") && text.contains("Cancel"),
            "missing rename footer:\n{text}"
        );
    }
    Ok(())
}

#[test]
fn delete_category_confirm_modal_renders_and_sanitizes_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::default());
    state.open_overlay(Overlay::CategoryDeleteConfirm(CategoryDeleteConfirmState {
        category_id: "cat_ops".to_owned(),
        display_name: "Ops \x1b[31mAlerts\x1b[0m".to_owned(),
    }));

    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        assert!(!text.contains('\x1b'));
        assert!(text.contains("Delete category"), "missing title:\n{text}");
        assert!(
            text.contains("Ops Alerts"),
            "missing sanitized name:\n{text}"
        );
        let normalized = text
            .replace(['│', '┃'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            normalized.contains("Channels / Direct Messages (no channels are deleted)."),
            "missing channel relocation reassurance:\n{text}"
        );
        assert!(
            text.contains("Delete") && text.contains("Cancel"),
            "missing confirm/cancel footer:\n{text}"
        );
        let regions = state.layout.get();
        assert!(regions.overlay_modal.width > 0);
        assert!(regions.modal_confirm_btn.width > 0);
        assert!(regions.modal_cancel_btn.width > 0);
    }
    Ok(())
}

#[test]
fn help_modal_shows_category_crud_bindings_and_fits_80x24_in_en_and_fr()
-> Result<(), std::convert::Infallible> {
    for (preset, expected_crud) in [
        (KeymapPreset::Default, "c/r/d"),
        (KeymapPreset::Vim, "c/r/d"),
        (KeymapPreset::Vscode, "c/F2/Delete"),
    ] {
        for locale in ["en", "fr"] {
            let _locale = crate::i18n::TestLocaleGuard::set(locale);
            let mut state = AppState::new(ThemePreset::default());
            state.apply_keymap(preset);
            state.open_overlay(Overlay::Help);
            let text = render_app_to_string(&state, 80, 24)?;
            assert!(
                text.contains(expected_crud) && text.contains("s/R/u") && text.contains("/unreads"),
                "missing category CRUD/ops keys ({preset:?}, {locale}):\n{text}"
            );
            if preset != KeymapPreset::Vscode {
                state.help_scroll = state.layout.get().overlay_max_scroll;
                let bottom = render_app_to_string(&state, 80, 24)?;
                assert!(
                    bottom.contains("/quit | /q"),
                    "/help modal missing /quit | /q ({preset:?}, {locale}):\n{bottom}"
                );
            }
        }
    }
    Ok(())
}
