//! Deterministic `TestBackend` UI rendering tests for the contextual sidebar Actions modal (`a`).

use kerm_chat_core::sidebar::SidebarMenuAction;
use kerm_tui::{KeymapFile, KeymapPreset, ThemePreset};

use crate::{
    keymap::ChatKeymap,
    state::{AppState, Overlay, SidebarActionsModalState},
    test_helpers::render_app_to_string,
};

fn state_with_actions_modal(
    target_label: &str,
    actions: Vec<SidebarMenuAction>,
    preset: KeymapPreset,
) -> AppState {
    let mut state = AppState::new(ThemePreset::default());
    state.apply_keymap(preset);
    state.open_overlay(Overlay::SidebarActions(Box::new(
        SidebarActionsModalState {
            target_label: target_label.to_owned(),
            actions,
            selected: 0,
        },
    )));
    state
}

fn sample_custom_category_actions() -> Vec<SidebarMenuAction> {
    vec![
        SidebarMenuAction::RenameCategory,
        SidebarMenuAction::SortCategory,
        SidebarMenuAction::ToggleMute {
            currently_muted: false,
        },
        SidebarMenuAction::MarkCategoryRead,
        SidebarMenuAction::MoveReorder,
        SidebarMenuAction::DeleteCategory,
        SidebarMenuAction::CreateCategory,
        SidebarMenuAction::ToggleUnreadsSection {
            currently_enabled: true,
        },
    ]
}

#[test]
fn sidebar_actions_modal_renders_channel_actions_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let state = state_with_actions_modal(
        "general",
        vec![
            SidebarMenuAction::MoveChannel,
            SidebarMenuAction::ToggleFavorite {
                currently_favorited: false,
            },
            SidebarMenuAction::ToggleMute {
                currently_muted: true,
            },
            SidebarMenuAction::ChannelNotifications,
            SidebarMenuAction::CreateCategory,
        ],
        KeymapPreset::Default,
    );
    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&state, w, h)?;
        for needle in [
            "Actions: general",
            "Move to…",
            " M",
            "Add to Favorites",
            " f",
            "Unmute",
            " m",
            "Notification preferences…",
            " n",
            "Create new category…",
            " c",
            "Run",
            "Cancel",
        ] {
            assert!(
                text.contains(needle),
                "missing {needle:?} at {w}x{h}:\n{text}"
            );
        }
        assert!(!text.contains("[M]"), "unexpected brackets in:\n{text}");
        let regions = state.layout.get();
        assert!(regions.overlay_modal.width > 0);
        assert!(regions.overlay_list.height > 0);
        assert!(regions.modal_cancel_btn.width > 0);
    }
    Ok(())
}

#[test]
fn sidebar_actions_modal_renders_custom_category_in_fr_at_80x24()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("fr");
    let state = state_with_actions_modal(
        "Ops",
        sample_custom_category_actions(),
        KeymapPreset::Default,
    );
    let text = render_app_to_string(&state, 80, 24)?;
    for needle in [
        "Actions : Ops",
        "Renommer la catégorie…",
        " r",
        "Déplacer / Réordonner",
        "Shift+↑/↓",
        "Masquer la section Non lus",
        " u",
        "Exécuter",
        "Annuler",
    ] {
        assert!(
            text.contains(needle),
            "missing {needle:?} at 80x24 (fr):\n{text}"
        );
    }
    Ok(())
}

#[test]
fn sidebar_actions_modal_reflects_preset_and_unbound_keybindings()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");

    let vim_state =
        state_with_actions_modal("Ops", sample_custom_category_actions(), KeymapPreset::Vim);
    let vim_text = render_app_to_string(&vim_state, 80, 24)?;
    assert!(
        vim_text.contains("K/J") && !vim_text.contains("[K/J]"),
        "{vim_text}"
    );

    let vscode_state = state_with_actions_modal(
        "Ops",
        sample_custom_category_actions(),
        KeymapPreset::Vscode,
    );
    let vscode_text = render_app_to_string(&vscode_state, 80, 24)?;
    assert!(
        vscode_text.contains("F2")
            && vscode_text.contains("Delete")
            && !vscode_text.contains("[F2]"),
        "{vscode_text}"
    );

    let mut custom_state = state_with_actions_modal(
        "general",
        vec![
            SidebarMenuAction::MoveChannel,
            SidebarMenuAction::CreateCategory,
        ],
        KeymapPreset::Default,
    );
    let file = KeymapFile::parse_toml("base = \"default\"\n[chat.sidebar]\nmove_channel = []\n");
    custom_state.keymap = ChatKeymap::load(KeymapPreset::Default, &file);
    let custom_text = render_app_to_string(&custom_state, 80, 24)?;
    assert!(
        find_trimmed_row(&custom_text, "Move to…").is_some_and(|row| !row.ends_with(" M")),
        "unbound Move to… row should not show ' M' hint:\n{custom_text}"
    );
    assert!(
        find_trimmed_row(&custom_text, "Create new category…")
            .is_some_and(|row| row.ends_with(" c")),
        "bound Create new category… row should end with ' c' hint:\n{custom_text}"
    );
    Ok(())
}

fn find_trimmed_row<'a>(text: &'a str, needle: &str) -> Option<&'a str> {
    text.lines()
        .find(|line| line.contains(needle))
        .map(|line| line.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '│' | '┃')))
}

#[test]
fn sidebar_actions_modal_sanitizes_and_truncates_long_emoji_target_names()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let state = state_with_actions_modal(
        "🚀🔥 very-long-emoji-category-\x1b[31mansi\x1b[0m-name-that-must-truncate-cleanly",
        vec![SidebarMenuAction::MoveChannel],
        KeymapPreset::Default,
    );
    let text = render_app_to_string(&state, 80, 24)?;
    assert!(!text.contains('\x1b'));
    assert!(text.contains("Actions: 🚀") && text.contains('🔥'));
    assert!(text.contains('…'));
    assert!(text.contains('┃'));

    let mut mono_state = state;
    mono_state.theme = kerm_tui::Theme::monochrome();
    let mono_text = render_app_to_string(&mono_state, 80, 24)?;
    assert!(
        mono_text.contains('╭')
            && mono_text.contains('╮')
            && mono_text.contains('╰')
            && mono_text.contains('╯')
    );
    Ok(())
}

#[test]
fn help_modal_includes_sidebar_open_actions_and_fits_80x24_in_en_and_fr()
-> Result<(), std::convert::Infallible> {
    let cases = [
        (KeymapPreset::Default, true),
        (KeymapPreset::Vim, true),
        (KeymapPreset::Vscode, false),
    ];
    for locale in ["en", "fr"] {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        for (preset, check_bottom) in cases {
            let mut state = AppState::new(ThemePreset::default());
            state.apply_keymap(preset);
            state.open_overlay(Overlay::Help);
            let rendered = render_app_to_string(&state, 80, 24)?;
            assert!(
                rendered.contains("a/m/n") && rendered.contains("·Ord"),
                "missing 'a/m/n' or '·Ord' ({preset:?}, {locale}):\n{rendered}"
            );
            if check_bottom {
                state.help_scroll = state.layout.get().overlay_max_scroll;
                let bottom = render_app_to_string(&state, 80, 24)?;
                assert!(
                    bottom.contains("/quit | /q"),
                    "missing /quit | /q at 80x24 ({preset:?}, {locale}):\n{bottom}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn sidebar_actions_modal_renders_lifecycle_entries_for_public_channel()
-> Result<(), std::convert::Infallible> {
    use kerm_chat_api::models::channel::ChannelType;
    use kerm_chat_core::sidebar::{SidebarRowContext, available_sidebar_actions};

    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let public_actions = available_sidebar_actions(
        &SidebarRowContext::Channel {
            id: uuid::Uuid::from_u128(1),
            kind: ChannelType::Public,
            favorited: false,
            muted: false,
            can_move_reorder: true,
        },
        false,
        false,
    );
    let pub_state = state_with_actions_modal("general", public_actions, KeymapPreset::Default);
    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&pub_state, w, h)?;
        for needle in [
            "Rename channel…",
            "Edit channel header…",
            "Edit channel purpose…",
            "Convert to private…",
            "Archive channel…",
            "Browse channels…",
            "Create channel…",
        ] {
            assert!(
                text.contains(needle),
                "missing {needle:?} on public row at {w}x{h}:\n{text}"
            );
        }
    }
    Ok(())
}

#[test]
fn sidebar_actions_modal_renders_lifecycle_entries_for_private_and_dm()
-> Result<(), std::convert::Infallible> {
    use kerm_chat_api::models::channel::ChannelType;
    use kerm_chat_core::sidebar::{SidebarRowContext, available_sidebar_actions};

    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let private_actions = available_sidebar_actions(
        &SidebarRowContext::Channel {
            id: uuid::Uuid::from_u128(2),
            kind: ChannelType::Private,
            favorited: false,
            muted: false,
            can_move_reorder: true,
        },
        false,
        false,
    );
    let priv_state = state_with_actions_modal("secret", private_actions, KeymapPreset::Default);
    let priv_text = render_app_to_string(&priv_state, 120, 36)?;
    assert!(priv_text.contains("Convert to public…"), "{priv_text}");

    let dm_actions = available_sidebar_actions(
        &SidebarRowContext::Channel {
            id: uuid::Uuid::from_u128(3),
            kind: ChannelType::Direct,
            favorited: false,
            muted: false,
            can_move_reorder: true,
        },
        false,
        false,
    );
    let dm_state = state_with_actions_modal("alice", dm_actions, KeymapPreset::Default);
    let dm_text = render_app_to_string(&dm_state, 80, 24)?;
    assert!(dm_text.contains("Browse channels…") && dm_text.contains("Create channel…"));
    assert!(!dm_text.contains("Rename channel…") && !dm_text.contains("Archive channel…"));
    Ok(())
}

#[test]
fn sidebar_actions_modal_renders_convert_gm_only_for_non_guest()
-> Result<(), std::convert::Infallible> {
    use kerm_chat_api::models::channel::ChannelType;
    use kerm_chat_core::sidebar::{SidebarRowContext, available_sidebar_actions};

    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let gm_ctx = SidebarRowContext::Channel {
        id: uuid::Uuid::from_u128(4),
        kind: ChannelType::Group,
        favorited: false,
        muted: false,
        can_move_reorder: true,
    };

    let member_actions = available_sidebar_actions(&gm_ctx, false, false);
    let member_state =
        state_with_actions_modal("alice, bob", member_actions, KeymapPreset::Default);
    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&member_state, w, h)?;
        assert!(
            text.contains("Convert to private channel…"),
            "missing convert action for non-guest at {w}x{h}:\n{text}"
        );
    }

    let guest_actions = available_sidebar_actions(&gm_ctx, false, true);
    let guest_state = state_with_actions_modal("alice, bob", guest_actions, KeymapPreset::Default);
    for (w, h) in [(80, 24), (120, 36)] {
        let text = render_app_to_string(&guest_state, w, h)?;
        assert!(
            !text.contains("Convert to private channel…"),
            "guest should not see convert action at {w}x{h}:\n{text}"
        );
    }
    Ok(())
}
