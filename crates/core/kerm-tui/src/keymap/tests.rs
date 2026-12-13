use std::{collections::BTreeMap, str::FromStr};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};

use super::{
    CommonComposerAction, CommonGlobalAction, CommonKeymap, CommonModalAction, CommonNavAction,
    DispatchOutcome, Keymap, KeymapFile, KeymapPreset, ensure_keymap_file, format_key_seq,
    open_target_in_os, parse_key_seq,
};

const fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

const fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
}

#[test]
fn preset_parsing_and_display_names() {
    assert_eq!(
        KeymapPreset::parse_name("default"),
        Some(KeymapPreset::Default)
    );
    assert_eq!(KeymapPreset::parse_name("VIM"), Some(KeymapPreset::Vim));
    assert_eq!(
        KeymapPreset::parse_name(" VsCode "),
        Some(KeymapPreset::Vscode)
    );
    assert_eq!(KeymapPreset::parse_name("emacs"), None);
    assert_eq!(KeymapPreset::Default.display_name(), "Default");
    assert_eq!(KeymapPreset::Vim.display_name(), "Vim");
    assert_eq!(KeymapPreset::Vscode.display_name(), "VS Code");
    assert_eq!(KeymapPreset::available_names(), "default, vim, vscode");
}

#[test]
fn semantic_actions_roundtrip_as_str_and_from_str() {
    for action in [
        CommonGlobalAction::Quit,
        CommonGlobalAction::FocusNext,
        CommonGlobalAction::FocusPrev,
        CommonGlobalAction::Dismiss,
        CommonGlobalAction::Redraw,
    ] {
        assert_eq!(CommonGlobalAction::from_str(action.as_str()), Ok(action));
    }
    for action in [
        CommonNavAction::MoveUp,
        CommonNavAction::MoveDown,
        CommonNavAction::MoveLeft,
        CommonNavAction::MoveRight,
        CommonNavAction::PageUp,
        CommonNavAction::PageDown,
        CommonNavAction::HalfPageUp,
        CommonNavAction::HalfPageDown,
        CommonNavAction::JumpTop,
        CommonNavAction::JumpBottom,
        CommonNavAction::Confirm,
        CommonNavAction::Cancel,
    ] {
        assert_eq!(CommonNavAction::from_str(action.as_str()), Ok(action));
    }
    for action in [
        CommonComposerAction::Send,
        CommonComposerAction::Newline,
        CommonComposerAction::ClearInput,
        CommonComposerAction::HistoryPrev,
        CommonComposerAction::HistoryNext,
    ] {
        assert_eq!(CommonComposerAction::from_str(action.as_str()), Ok(action));
    }
    for action in [
        CommonModalAction::Toggle,
        CommonModalAction::TestNotification,
        CommonModalAction::ConfirmYes,
        CommonModalAction::ConfirmNo,
    ] {
        assert_eq!(CommonModalAction::from_str(action.as_str()), Ok(action));
    }
    assert!(CommonNavAction::from_str("unknown_action").is_err());
}

#[test]
fn compact_keycap_formatting_covers_arrows_modifiers_chords_and_special_keys()
-> Result<(), keybinds::Error> {
    let cases = [
        ("Enter", "↵"),
        ("Shift+Enter", "Shift+↵"),
        ("Alt+Enter", "Alt+↵"),
        ("Up", "↑"),
        ("Down", "↓"),
        ("Left", "←"),
        ("Right", "→"),
        ("PageUp", "PgUp"),
        ("PageDown", "PgDn"),
        ("BackTab", "Shift+Tab"),
        ("Shift+Tab", "Shift+Tab"),
        ("Space", "Space"),
        ("Ctrl+k", "Ctrl+K"),
        ("Ctrl+K", "Ctrl+K"),
        ("Ctrl+Shift+C", "Ctrl+Shift+C"),
        ("Shift+Ctrl+c", "Ctrl+Shift+C"),
        ("Ctrl+Alt+Shift+c", "Ctrl+Alt+Shift+C"),
        ("g g", "g g"),
        ("}", "}"),
    ];
    for (spec, expected) in cases {
        let seq = parse_key_seq(spec)?;
        assert_eq!(format_key_seq(&seq), expected, "spec={spec}");
    }
    Ok(())
}

#[test]
fn ctrl_shift_letter_stays_distinct_from_ctrl_letter_in_dispatch() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    enum TestAction {
        Quit,
        Copy,
    }

    let mut map = Keymap::from_defaults(&[
        (TestAction::Quit, &["Ctrl+C"]),
        (TestAction::Copy, &["Ctrl+Shift+C"]),
    ]);
    assert_eq!(map.primary_key(TestAction::Quit).as_deref(), Some("Ctrl+C"));
    assert_eq!(
        map.primary_key(TestAction::Copy).as_deref(),
        Some("Ctrl+Shift+C")
    );

    // Ctrl+C -> Quit
    assert_eq!(
        map.dispatch(ctrl('c')),
        DispatchOutcome::Matched(TestAction::Quit)
    );
    // Ctrl+Shift+C with uppercase 'C' (standard crossterm) -> Copy
    assert_eq!(
        map.dispatch(KeyEvent::new(
            KeyCode::Char('C'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT
        )),
        DispatchOutcome::Matched(TestAction::Copy)
    );
    // Ctrl+Shift+C with lowercase 'c' (terminals/tests sending lowercase + SHIFT) -> Copy
    assert_eq!(
        map.dispatch(KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT
        )),
        DispatchOutcome::Matched(TestAction::Copy)
    );
}

#[test]
fn default_preset_dispatches_expected_keys() {
    let mut def = CommonKeymap::from_preset(KeymapPreset::Default);
    assert_eq!(
        def.global.dispatch(ctrl('c')),
        DispatchOutcome::Matched(CommonGlobalAction::Quit)
    );
    assert_eq!(
        def.global
            .dispatch(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)),
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev)
    );
    assert_eq!(
        def.nav.dispatch(key(KeyCode::Char('G'))),
        DispatchOutcome::Matched(CommonNavAction::JumpBottom)
    );
    assert_eq!(
        def.composer
            .dispatch(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT)),
        DispatchOutcome::Matched(CommonComposerAction::Newline)
    );
    assert_eq!(
        def.composer.dispatch(ctrl('j')),
        DispatchOutcome::Matched(CommonComposerAction::Newline)
    );
}

#[test]
fn vim_and_vscode_presets_dispatch_expected_keys() {
    let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
    assert_eq!(
        vim.nav.dispatch(ctrl('u')),
        DispatchOutcome::Matched(CommonNavAction::HalfPageUp)
    );
    assert_eq!(
        vim.nav.dispatch(ctrl('d')),
        DispatchOutcome::Matched(CommonNavAction::HalfPageDown)
    );
    assert_eq!(
        vim.nav.dispatch(ctrl('b')),
        DispatchOutcome::Matched(CommonNavAction::PageUp)
    );
    assert_eq!(
        vim.nav.dispatch(key(KeyCode::Char('{'))),
        DispatchOutcome::Matched(CommonNavAction::JumpTop)
    );
    assert_eq!(
        vim.nav.dispatch(key(KeyCode::Char('}'))),
        DispatchOutcome::Matched(CommonNavAction::JumpBottom)
    );

    let mut vscode = CommonKeymap::from_preset(KeymapPreset::Vscode);
    assert_eq!(
        vscode.global.dispatch(ctrl('q')),
        DispatchOutcome::Matched(CommonGlobalAction::Quit)
    );
    assert_eq!(
        vscode.nav.dispatch(key(KeyCode::Char('j'))),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        vscode.nav.dispatch(key(KeyCode::Char('q'))),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        vscode.nav.dispatch(key(KeyCode::Down)),
        DispatchOutcome::Matched(CommonNavAction::MoveDown)
    );
}

#[test]
fn multi_key_chord_reports_pending_ignores_release_and_resets_on_esc_or_explicit_reset() {
    let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
    assert!(!vim.nav.is_pending());

    assert_eq!(
        vim.nav.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert!(vim.nav.is_pending());
    assert_eq!(vim.nav.pending_prefix().as_deref(), Some("g"));

    // Key release events must not disturb the active chord.
    let release = KeyEvent {
        code: KeyCode::Char('g'),
        modifiers: KeyModifiers::NONE,
        kind: KeyEventKind::Release,
        state: KeyEventState::NONE,
    };
    assert_eq!(vim.nav.dispatch(release), DispatchOutcome::Unmatched);
    assert!(vim.nav.is_pending());

    // Completing the chord dispatches JumpTop and clears pending state.
    assert_eq!(
        vim.nav.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Matched(CommonNavAction::JumpTop)
    );
    assert!(!vim.nav.is_pending());

    // Pressing Esc while pending cancels the chord without triggering Cancel.
    assert_eq!(
        vim.nav.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert_eq!(
        vim.nav.dispatch(key(KeyCode::Esc)),
        DispatchOutcome::Unmatched
    );
    assert!(!vim.nav.is_pending());
    // Next Esc triggers Cancel normally.
    assert_eq!(
        vim.nav.dispatch(key(KeyCode::Esc)),
        DispatchOutcome::Matched(CommonNavAction::Cancel)
    );

    // Explicit reset_pending clears pending state.
    assert_eq!(
        vim.nav.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    vim.reset_pending();
    assert!(!vim.nav.is_pending());
}

#[test]
fn overrides_evict_exact_prefix_and_extension_conflicts_and_support_unbind() {
    let mut nav = CommonKeymap::from_preset(KeymapPreset::Vim).nav;

    // 1. Rebind MoveDown to "g" -> evicts "g g" from JumpTop (prefix conflict) and unbinds old "j".
    let mut overrides = BTreeMap::new();
    overrides.insert(CommonNavAction::MoveDown, vec!["g".to_owned()]);
    // 2. Unbind Cancel with empty list [].
    overrides.insert(CommonNavAction::Cancel, Vec::new());
    nav.apply_overrides(&overrides);

    assert_eq!(
        nav.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Matched(CommonNavAction::MoveDown)
    );
    assert!(
        !nav.display_keys(CommonNavAction::JumpTop)
            .contains(&"g g".to_owned())
    );
    assert_eq!(nav.primary_key(CommonNavAction::Cancel), None);
    assert_eq!(nav.dispatch(key(KeyCode::Esc)), DispatchOutcome::Unmatched);

    // 3. Rebind JumpTop to "g g" -> evicts "g" from MoveDown (extension conflict).
    let mut ext_overrides = BTreeMap::new();
    ext_overrides.insert(CommonNavAction::JumpTop, vec!["g g".to_owned()]);
    nav.apply_overrides(&ext_overrides);
    assert_eq!(nav.primary_key(CommonNavAction::MoveDown), None);
    assert_eq!(
        nav.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert_eq!(
        nav.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Matched(CommonNavAction::JumpTop)
    );
}

#[test]
fn invalid_override_preserves_previous_binding_and_reverse_lookup_formats_keys() {
    let mut map: Keymap<CommonGlobalAction> =
        Keymap::from_defaults(&[(CommonGlobalAction::Quit, &["Ctrl+C", "Ctrl+Q"])]);
    assert_eq!(
        map.primary_key(CommonGlobalAction::Quit).as_deref(),
        Some("Ctrl+C")
    );
    assert_eq!(
        map.formatted_keys(CommonGlobalAction::Quit, "/").as_deref(),
        Some("Ctrl+C/Ctrl+Q")
    );

    let mut bad = BTreeMap::new();
    bad.insert(CommonGlobalAction::Quit, vec!["NotAMod+NotAKey".to_owned()]);
    map.apply_overrides(&bad);
    assert_eq!(
        map.primary_key(CommonGlobalAction::Quit).as_deref(),
        Some("Ctrl+C")
    );
}

#[test]
fn keymap_file_parses_single_array_unbind_and_app_sections() {
    let raw = r#"
[common.global]
quit = "Ctrl+Q"

[common.nav]
jump_top = ["g g", "Home"]
cancel = []
bad_entry = 42

[chat.navigation]
quick_switcher = "Ctrl+P"
"#;
    let file = KeymapFile::parse_toml(raw);
    assert!(!file.is_empty());

    let loaded = CommonKeymap::load(KeymapPreset::Default, &file);
    assert_eq!(
        loaded
            .global
            .primary_key(CommonGlobalAction::Quit)
            .as_deref(),
        Some("Ctrl+Q")
    );
    assert_eq!(
        loaded.nav.display_keys(CommonNavAction::JumpTop),
        vec!["g g", "Home"]
    );
    assert_eq!(loaded.nav.primary_key(CommonNavAction::Cancel), None);

    let chat_nav = file.section_overrides("chat", "navigation");
    assert_eq!(
        chat_nav.get("quick_switcher"),
        Some(&vec!["Ctrl+P".to_owned()])
    );

    // Malformed TOML degrades cleanly to empty.
    let broken = KeymapFile::parse_toml("[common.global\nquit = \"Ctrl+C\"");
    assert!(broken.is_empty());
}

#[test]
fn ensure_keymap_file_creates_starter_once_and_rejects_empty_os_open_target()
-> Result<(), std::io::Error> {
    let dir = std::env::temp_dir().join(format!("kerm-keymap-test-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    let path = dir.join("keymap.toml");

    assert!(ensure_keymap_file(&path)?);
    assert!(!ensure_keymap_file(&path)?);
    let content = std::fs::read_to_string(&path)?;
    assert!(content.contains("[common.global]"));
    assert!(KeymapFile::load(&path).is_empty());

    assert!(open_target_in_os("   ").is_err());
    assert!(open_target_in_os("bad\npath").is_err());

    std::fs::remove_dir_all(&dir)?;
    Ok(())
}
