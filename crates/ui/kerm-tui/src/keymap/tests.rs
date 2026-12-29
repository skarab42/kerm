use std::{collections::BTreeMap, str::FromStr};

use termina::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, Modifiers};

use super::{
    ChordState, CommonComposerAction, CommonGlobalAction, CommonKeymap, CommonModalAction,
    CommonNavAction, DispatchOutcome, Keymap, KeymapCommandArg, KeymapFile, KeymapFileOutcome,
    KeymapPreset, KeymapRegistry, KeymapScaffoldEntry, KeymapScaffoldSection, KeymapTargetError,
    ParseKeyError, create_keymap_file, format_key_seq, format_key_seq_toml,
    normalize_custom_keymap_name, parse_key_seq, parse_keymap_command_arg, render_keymap_scaffold,
    resolve_keymap_custom_target, update_keymap_file,
};

const fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

const fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), Modifiers::CONTROL)
}

#[test]
fn preset_parsing_and_display_names() {
    assert_eq!(
        KeymapPreset::parse_name("default"),
        Some(KeymapPreset::Default)
    );
    assert_eq!(KeymapPreset::parse_name("VIM"), Some(KeymapPreset::Vim));
    assert_eq!(KeymapPreset::parse_name("vscode"), None);
    assert_eq!(KeymapPreset::parse_name("emacs"), None);
    assert_eq!(KeymapPreset::Default.display_name(), "Default");
    assert_eq!(KeymapPreset::Vim.display_name(), "Vim");
    assert_eq!(KeymapPreset::available_names(), "default, vim");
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
        CommonModalAction::ToggleAutoTheme,
        CommonModalAction::TestNotification,
        CommonModalAction::ConfirmYes,
        CommonModalAction::ConfirmNo,
        CommonModalAction::FilterPrev,
        CommonModalAction::FilterNext,
        CommonModalAction::Tab1,
        CommonModalAction::Tab2,
        CommonModalAction::Tab3,
        CommonModalAction::Tab4,
    ] {
        assert_eq!(CommonModalAction::from_str(action.as_str()), Ok(action));
    }
    assert!(CommonNavAction::from_str("unknown_action").is_err());
}

#[test]
fn compact_keycap_formatting_covers_arrows_modifiers_chords_and_special_keys()
-> Result<(), ParseKeyError> {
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

    let map = Keymap::from_defaults(&[
        (TestAction::Quit, &["Ctrl+C"]),
        (TestAction::Copy, &["Ctrl+Shift+C"]),
    ]);
    assert_eq!(map.primary_key(TestAction::Quit).as_deref(), Some("Ctrl+C"));
    assert_eq!(
        map.primary_key(TestAction::Copy).as_deref(),
        Some("Ctrl+Shift+C")
    );

    // Ctrl+C -> Quit
    let mut chord = ChordState::default();
    assert_eq!(
        chord.dispatch_one(&map, ctrl('c')),
        DispatchOutcome::Matched(TestAction::Quit)
    );
    // Ctrl+Shift+C with uppercase 'C' -> Copy
    assert_eq!(
        chord.dispatch_one(
            &map,
            KeyEvent::new(KeyCode::Char('C'), Modifiers::CONTROL | Modifiers::SHIFT)
        ),
        DispatchOutcome::Matched(TestAction::Copy)
    );
    // Ctrl+Shift+C with lowercase 'c' (terminals/tests sending lowercase + SHIFT) -> Copy
    assert_eq!(
        chord.dispatch_one(
            &map,
            KeyEvent::new(KeyCode::Char('c'), Modifiers::CONTROL | Modifiers::SHIFT)
        ),
        DispatchOutcome::Matched(TestAction::Copy)
    );
}

#[test]
fn default_preset_dispatches_expected_keys() {
    let mut def = CommonKeymap::from_preset(KeymapPreset::Default);
    assert_eq!(
        def.chord.dispatch_one(&def.global, ctrl('c')),
        DispatchOutcome::Matched(CommonGlobalAction::Quit)
    );
    let back_tab = KeyEvent::new(KeyCode::BackTab, Modifiers::SHIFT);
    assert_eq!(
        def.chord.dispatch_one(&def.global, back_tab),
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev)
    );
    assert_eq!(
        def.chord.dispatch_one(&def.nav, key(KeyCode::Down)),
        DispatchOutcome::Matched(CommonNavAction::MoveDown)
    );
    assert_eq!(
        def.chord.dispatch_one(&def.nav, key(KeyCode::End)),
        DispatchOutcome::Matched(CommonNavAction::JumpBottom)
    );
    // Default preset uses pure arrows/Home/End/Esc (no Vim single-letter nav or Ctrl+P/N).
    for vim_key in [
        key(KeyCode::Char('h')),
        key(KeyCode::Char('j')),
        key(KeyCode::Char('k')),
        key(KeyCode::Char('l')),
        key(KeyCode::Char('G')),
        key(KeyCode::Char('q')),
        ctrl('p'),
        ctrl('n'),
    ] {
        assert_eq!(
            def.chord.dispatch_one(&def.nav, vim_key),
            DispatchOutcome::Unmatched,
            "default nav must not bind {vim_key:?}"
        );
    }
    assert_eq!(
        def.chord.dispatch_one(
            &def.composer,
            KeyEvent::new(KeyCode::Enter, Modifiers::SHIFT)
        ),
        DispatchOutcome::Matched(CommonComposerAction::Newline)
    );
    assert_eq!(
        def.chord.dispatch_one(&def.composer, ctrl('j')),
        DispatchOutcome::Matched(CommonComposerAction::Newline)
    );
    assert_eq!(
        def.chord.dispatch_one(&def.modal, key(KeyCode::Char('a'))),
        DispatchOutcome::Matched(CommonModalAction::ToggleAutoTheme)
    );
}

#[test]
fn vim_preset_dispatches_expected_keys_and_removed_vscode_falls_back_to_default() {
    let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, key(KeyCode::Char('j'))),
        DispatchOutcome::Matched(CommonNavAction::MoveDown)
    );
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, key(KeyCode::Char('q'))),
        DispatchOutcome::Matched(CommonNavAction::Cancel)
    );
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, ctrl('u')),
        DispatchOutcome::Matched(CommonNavAction::HalfPageUp)
    );
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, ctrl('d')),
        DispatchOutcome::Matched(CommonNavAction::HalfPageDown)
    );
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, ctrl('b')),
        DispatchOutcome::Matched(CommonNavAction::PageUp)
    );
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, key(KeyCode::Char('{'))),
        DispatchOutcome::Matched(CommonNavAction::JumpTop)
    );
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, key(KeyCode::Char('}'))),
        DispatchOutcome::Matched(CommonNavAction::JumpBottom)
    );

    // Removed/unknown preset name ("vscode") falls back cleanly to Default in file & registry.
    let legacy_file = KeymapFile::parse_toml("base = \"vscode\"\n");
    assert_eq!(legacy_file.base(), KeymapPreset::Default);

    let registry = KeymapRegistry::built_in();
    let (resolved_preset, resolved_file) = registry.resolve("vscode");
    assert_eq!(resolved_preset, KeymapPreset::Default);
    assert!(resolved_file.is_empty());

    let (canonical, named_preset, named_file) = registry.resolve_named("vscode");
    assert_eq!(canonical, "default");
    assert_eq!(named_preset, KeymapPreset::Default);
    assert!(named_file.is_empty());
}

#[test]
fn multi_key_chord_reports_pending_ignores_release_and_resets_on_esc_or_explicit_reset() {
    let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
    assert!(!vim.chord.is_pending());

    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert!(vim.chord.is_pending());
    assert_eq!(vim.chord.pending_prefix().as_deref(), Some("g"));

    // Key release events must not disturb the active chord.
    let release = KeyEvent {
        code: KeyCode::Char('g'),
        modifiers: Modifiers::NONE,
        kind: KeyEventKind::Release,
        state: KeyEventState::NONE,
    };
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, release),
        DispatchOutcome::Unmatched
    );
    assert!(vim.chord.is_pending());

    // Completing the chord dispatches JumpTop and clears pending state.
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, key(KeyCode::Char('g'))),
        DispatchOutcome::Matched(CommonNavAction::JumpTop)
    );
    assert!(!vim.chord.is_pending());

    // Pressing Esc while pending cancels the chord with Aborted without triggering Cancel.
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, key(KeyCode::Escape)),
        DispatchOutcome::Aborted
    );
    assert!(!vim.chord.is_pending());
    // Next Esc triggers Cancel normally.
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, key(KeyCode::Escape)),
        DispatchOutcome::Matched(CommonNavAction::Cancel)
    );

    // Explicit reset_pending clears pending state.
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    vim.reset_pending();
    assert!(!vim.chord.is_pending());
}

#[test]
fn overrides_evict_exact_prefix_and_extension_conflicts_and_support_unbind() {
    let mut nav = CommonKeymap::from_preset(KeymapPreset::Vim).nav;
    let mut chord = ChordState::default();

    // 1. Rebind MoveDown to "g" -> evicts "g g" from JumpTop (prefix conflict) and unbinds old "j".
    let mut overrides = BTreeMap::new();
    overrides.insert(CommonNavAction::MoveDown, vec!["g".to_owned()]);
    // 2. Unbind Cancel with empty list [].
    overrides.insert(CommonNavAction::Cancel, Vec::new());
    nav.apply_overrides(&overrides);

    assert_eq!(
        chord.dispatch_one(&nav, key(KeyCode::Char('g'))),
        DispatchOutcome::Matched(CommonNavAction::MoveDown)
    );
    assert!(
        !nav.display_keys(CommonNavAction::JumpTop)
            .contains(&"g g".to_owned())
    );
    assert_eq!(nav.primary_key(CommonNavAction::Cancel), None);
    assert_eq!(
        chord.dispatch_one(&nav, key(KeyCode::Escape)),
        DispatchOutcome::Unmatched
    );

    // 3. Rebind JumpTop to "g g" -> evicts "g" from MoveDown (extension conflict).
    let mut ext_overrides = BTreeMap::new();
    ext_overrides.insert(CommonNavAction::JumpTop, vec!["g g".to_owned()]);
    nav.apply_overrides(&ext_overrides);
    assert_eq!(nav.primary_key(CommonNavAction::MoveDown), None);
    assert_eq!(
        chord.dispatch_one(&nav, key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert_eq!(
        chord.dispatch_one(&nav, key(KeyCode::Char('g'))),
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
fn format_key_seq_toml_roundtrips_special_keys_modifiers_and_chords() -> Result<(), ParseKeyError> {
    let cases = [
        ("Enter", "Enter"),
        ("Shift+Enter", "Shift+Enter"),
        ("Alt+Enter", "Alt+Enter"),
        ("Up", "Up"),
        ("Down", "Down"),
        ("Left", "Left"),
        ("Right", "Right"),
        ("PageUp", "PageUp"),
        ("PageDown", "PageDown"),
        ("Space", "Space"),
        ("Tab", "Tab"),
        ("Shift+Tab", "Shift+Tab"),
        ("Esc", "Esc"),
        ("Home", "Home"),
        ("End", "End"),
        ("F5", "F5"),
        ("Ctrl+C", "Ctrl+C"),
        ("Ctrl+Shift+C", "Ctrl+Shift+C"),
        ("g g", "g g"),
        ("Ctrl+X Ctrl+S", "Ctrl+X Ctrl+S"),
        ("{", "{"),
        ("G", "G"),
    ];
    for (input, expected) in cases {
        let seq = parse_key_seq(input)?;
        let formatted = format_key_seq_toml(&seq);
        assert_eq!(formatted, expected, "input={input}");
        let reparsed = parse_key_seq(&formatted)?;
        assert_eq!(reparsed, seq, "roundtrip failed for {formatted}");
    }
    Ok(())
}

#[test]
fn keymap_command_arg_parses_all_subcommands() {
    assert_eq!(parse_keymap_command_arg(""), KeymapCommandArg::Picker);
    assert_eq!(parse_keymap_command_arg("   "), KeymapCommandArg::Picker);
    assert_eq!(parse_keymap_command_arg("RELOAD"), KeymapCommandArg::Reload);
    assert_eq!(parse_keymap_command_arg("new"), KeymapCommandArg::New(None));
    assert_eq!(
        parse_keymap_command_arg("new my-vim"),
        KeymapCommandArg::New(Some("my-vim"))
    );
    assert_eq!(
        parse_keymap_command_arg("edit"),
        KeymapCommandArg::Edit(None)
    );
    assert_eq!(
        parse_keymap_command_arg("edit my-vim"),
        KeymapCommandArg::Edit(Some("my-vim"))
    );
    assert_eq!(
        parse_keymap_command_arg("update"),
        KeymapCommandArg::Update(None)
    );
    assert_eq!(
        parse_keymap_command_arg("update my-vim"),
        KeymapCommandArg::Update(Some("my-vim"))
    );
    assert_eq!(
        parse_keymap_command_arg("vim"),
        KeymapCommandArg::Select("vim")
    );
}

#[test]
fn keymap_name_validation_and_target_resolution_work() {
    assert_eq!(
        normalize_custom_keymap_name("  My-Vim  ").as_deref(),
        Some("my-vim")
    );
    for invalid in [
        "", "default", "vim", "new", "edit", "reload", "update", "../x", ".hidden", "a/b", "a b",
    ] {
        assert_eq!(
            normalize_custom_keymap_name(invalid),
            None,
            "expected {invalid:?} to be rejected"
        );
    }

    let registry = KeymapRegistry::built_in();
    assert_eq!(
        resolve_keymap_custom_target(&registry, "default", None),
        Err(KeymapTargetError::BuiltInActive)
    );
    assert_eq!(
        resolve_keymap_custom_target(&registry, "default", Some("vim")),
        Err(KeymapTargetError::BuiltInExplicit("vim"))
    );
    assert_eq!(
        resolve_keymap_custom_target(&registry, "default", Some("update")),
        Err(KeymapTargetError::InvalidName("update"))
    );
    assert_eq!(
        resolve_keymap_custom_target(&registry, "default", Some("My-Vim")),
        Ok("my-vim".to_owned())
    );
}

#[test]
fn keymap_registry_loads_builtins_and_valid_custom_files() -> Result<(), std::io::Error> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();

    std::fs::write(
        dir.join("ergo.toml"),
        "base = \"vim\"\n[common.global]\nquit = \"Ctrl+Q\"\n",
    )?;
    std::fs::write(dir.join("vim.toml"), "base = \"default\"\n")?; // shadows built-in -> skipped
    std::fs::write(dir.join("update.toml"), "base = \"default\"\n")?; // reserved -> skipped
    std::fs::write(dir.join("broken.toml"), "[common.global\nquit = 1\n")?; // malformed -> skipped

    let registry = KeymapRegistry::load_from_dir(dir);
    assert_eq!(registry.custom_count(), 1);
    assert_eq!(registry.names(), vec!["default", "vim", "ergo"]);

    let (base, file) = registry.resolve("ergo");
    assert_eq!(base, KeymapPreset::Vim);
    assert!(!file.is_empty());
    assert_eq!(
        CommonKeymap::load(base, file)
            .global
            .primary_key(CommonGlobalAction::Quit)
            .as_deref(),
        Some("Ctrl+Q")
    );

    // Built-in entries stay pure (empty overrides).
    let (vim_base, vim_file) = registry.resolve("vim");
    assert_eq!(vim_base, KeymapPreset::Vim);
    assert!(vim_file.is_empty());

    // Resolve target succeeds when custom keymap is active.
    assert_eq!(
        resolve_keymap_custom_target(&registry, "ergo", None),
        Ok("ergo".to_owned())
    );

    Ok(())
}

#[test]
fn scaffold_roundtrips_all_presets() {
    for &preset in KeymapPreset::ALL {
        let scaffold = render_keymap_scaffold("my-map", preset, None, &[]);
        let parsed = KeymapFile::parse_toml(&scaffold);
        assert_eq!(parsed.base(), preset);
        assert!(parsed.is_empty(), "all-commented scaffold must be empty");

        let uncommented: String = scaffold
            .lines()
            .map(|line| {
                if let Some(rest) = line.strip_prefix("# ")
                    && rest.contains(" = ")
                    && !rest.starts_with("Syntax:")
                {
                    rest
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let active_file = KeymapFile::parse_toml(&uncommented);
        assert!(!active_file.is_empty());
        let expected = CommonKeymap::from_preset(preset);
        let actual = CommonKeymap::load(preset, &active_file);
        for &action in CommonGlobalAction::ALL {
            assert_eq!(
                actual.global.toml_keys(action),
                expected.global.toml_keys(action)
            );
        }
        for &action in CommonNavAction::ALL {
            assert_eq!(actual.nav.toml_keys(action), expected.nav.toml_keys(action));
        }
        for &action in CommonComposerAction::ALL {
            assert_eq!(
                actual.composer.toml_keys(action),
                expected.composer.toml_keys(action)
            );
        }
        for &action in CommonModalAction::ALL {
            assert_eq!(
                actual.modal.toml_keys(action),
                expected.modal.toml_keys(action)
            );
        }
    }
}

#[test]
fn scaffold_cloning_preserves_active_overrides_uncommented() {
    let source = KeymapFile::parse_toml(
        "base = \"vim\"\n[common.global]\nquit = \"Ctrl+Q\"\n[common.nav]\ncancel = []\n",
    );
    let cloned = render_keymap_scaffold("cloned", KeymapPreset::Vim, Some(&source), &[]);
    let parsed_cloned = KeymapFile::parse_toml(&cloned);
    assert_eq!(parsed_cloned.base(), KeymapPreset::Vim);
    assert_eq!(
        parsed_cloned
            .section_overrides("common", "global")
            .get("quit"),
        Some(&vec!["Ctrl+Q".to_owned()])
    );
    assert_eq!(
        parsed_cloned
            .section_overrides("common", "nav")
            .get("cancel"),
        Some(&Vec::<String>::new())
    );
}

fn demo_app_sections(_base: KeymapPreset) -> Vec<KeymapScaffoldSection> {
    vec![KeymapScaffoldSection {
        app: "demo",
        section: "extra",
        note: Some("Demo section note"),
        entries: vec![KeymapScaffoldEntry {
            action: "do_thing",
            keys: vec!["Ctrl+K".to_owned()],
            description: "Do a thing",
        }],
    }]
}

#[test]
fn update_keymap_file_is_non_destructive_and_idempotent() -> Result<(), Box<dyn std::error::Error>>
{
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();

    let initial = "# My personal header\nbase = \"vim\"\n\n[common.global]\n# Keep note\nquit = \"Ctrl+Q\"\n\n";
    let path = dir.join("ergo.toml");
    std::fs::write(&path, initial)?;

    match update_keymap_file(dir, "ergo", demo_app_sections) {
        KeymapFileOutcome::Updated {
            name,
            added_actions,
            added_sections,
            ..
        } => {
            assert_eq!(name, "ergo");
            assert!(added_actions.iter().any(|a| a == "common.global.redraw"));
            assert!(!added_actions.iter().any(|a| a == "common.global.quit"));
            assert!(added_sections.iter().any(|s| s == "[common.nav]"));
            assert!(added_sections.iter().any(|s| s == "[demo.extra]"));
        }
        other => return Err(format!("expected Updated, got {other:?}").into()),
    }

    let updated = std::fs::read_to_string(&path)?;
    assert!(updated.contains("# My personal header"));
    assert!(updated.contains("# Keep note"));
    assert!(updated.contains("quit = \"Ctrl+Q\""));
    assert!(updated.contains("# redraw = "));
    assert!(updated.contains("# do_thing = \"Ctrl+K\"  # Do a thing"));
    assert!(toml::from_str::<toml::Table>(&updated).is_ok());

    assert_eq!(
        update_keymap_file(dir, "ergo", demo_app_sections),
        KeymapFileOutcome::AlreadyUpToDate("ergo".to_owned())
    );
    assert!(create_keymap_file(dir, "ergo", KeymapPreset::Vim, None, &[]).is_err());

    Ok(())
}

#[test]
fn update_keymap_file_rejects_malformed_and_missing_files() -> Result<(), Box<dyn std::error::Error>>
{
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();

    let broken_path = dir.join("broken.toml");
    let broken_src = "[common.global\nquit = \"Ctrl+Q\"\n";
    std::fs::write(&broken_path, broken_src)?;
    assert!(matches!(
        update_keymap_file(dir, "broken", demo_app_sections),
        KeymapFileOutcome::InvalidToml { name, .. } if name == "broken"
    ));
    assert_eq!(std::fs::read_to_string(&broken_path)?, broken_src);
    assert_eq!(
        update_keymap_file(dir, "missing", demo_app_sections),
        KeymapFileOutcome::NotFound("missing".to_owned())
    );

    Ok(())
}

#[test]
fn updated_banner_includes_both_existing_and_new_sections_when_over_four_actions() {
    let outcome = KeymapFileOutcome::Updated {
        name: "ergo".to_owned(),
        path: std::path::PathBuf::from("/tmp/ergo.toml"),
        added_actions: vec![
            "common.global.focus_next".to_owned(),
            "common.global.redraw".to_owned(),
            "chat.sidebar.mute".to_owned(),
            "chat.modals.clear_custom_status".to_owned(),
            "chat.modals.unsave_post".to_owned(),
        ],
        added_sections: vec!["[chat.modals]".to_owned()],
    };
    let banner = outcome.into_banner();
    assert_eq!(banner.suffix, "updated_summary");
    assert_eq!(banner.count, 5);
    assert_eq!(
        banner.detail,
        "[common.global], [chat.sidebar], [chat.modals]"
    );
}

#[test]
fn formatting_shortcut_specs_parse_and_roundtrip_toml() -> Result<(), ParseKeyError> {
    let specs = [
        ("Ctrl+B", "Ctrl+B"),
        ("Ctrl+I", "Ctrl+I"),
        ("Ctrl+Alt+K", "Ctrl+Alt+K"),
        ("Ctrl+Alt+C", "Ctrl+Alt+C"),
        ("Shift+Alt+X", "Alt+Shift+X"),
        ("Shift+Alt+7", "Alt+Shift+7"),
        ("Shift+Alt+8", "Alt+Shift+8"),
        ("Shift+Alt+9", "Alt+Shift+9"),
        ("Ctrl+Alt+P", "Ctrl+Alt+P"),
        ("Alt+K", "Alt+Shift+K"),
        ("Alt+k", "Alt+k"),
        ("Ctrl+Shift+1", "Ctrl+Shift+1"),
        ("Shift+Space", "Shift+Space"),
        ("Ctrl+Space", "Ctrl+Space"),
        ("+", "+"),
        ("Ctrl++", "Ctrl++"),
        ("Alt++", "Alt++"),
        ("Alt+Shift++", "Alt+Shift++"),
    ];
    for (raw, expected_toml) in specs {
        let seq = parse_key_seq(raw)?;
        let toml = format_key_seq_toml(&seq);
        assert_eq!(toml, expected_toml, "raw={raw}");
        assert_eq!(parse_key_seq(&toml)?, seq, "roundtrip raw={raw}");
    }
    assert_eq!(parse_key_seq("Alt+Shift+X")?, parse_key_seq("Shift+Alt+X")?);
    assert_eq!(parse_key_seq("Alt+Shift+x")?, parse_key_seq("Shift+Alt+X")?);
    assert_eq!(parse_key_seq("Shift+g")?, parse_key_seq("G")?);
    assert_eq!(parse_key_seq("Shift+G")?, parse_key_seq("G")?);
    Ok(())
}

#[test]
fn formatting_shortcut_specs_dispatch_cleanly() {
    let map: Keymap<u8> = Keymap::from_defaults(&[
        (1, &["Ctrl+B"]),
        (2, &["Ctrl+I"]),
        (3, &["Ctrl+Alt+K"]),
        (4, &["Ctrl+Alt+C"]),
        (5, &["Shift+Alt+X"]),
        (6, &["Shift+Alt+7"]),
        (7, &["Shift+Alt+8"]),
        (8, &["Shift+Alt+9"]),
        (9, &["Ctrl+Alt+P"]),
        (10, &["Alt+7"]),
    ]);
    let ca = Modifiers::CONTROL | Modifiers::ALT;
    let as_mod = Modifiers::ALT | Modifiers::SHIFT;
    let ev = |ch, m| KeyEvent::new(KeyCode::Char(ch), m);
    let mut chord = ChordState::default();
    for (event, expected) in [
        (ctrl('b'), 1),
        (ctrl('i'), 2),
        (ev('k', ca), 3),
        (ev('c', ca), 4),
        (ev('X', as_mod), 5),
        (ev('x', as_mod), 5),
        (ev('7', as_mod), 6),
        (ev('8', as_mod), 7),
        (ev('9', as_mod), 8),
        (ev('p', ca), 9),
        (ev('7', Modifiers::ALT), 10),
    ] {
        assert_eq!(
            chord.dispatch_one(&map, event),
            DispatchOutcome::Matched(expected)
        );
    }
    assert_eq!(
        chord.dispatch_one(&map, ev('x', Modifiers::ALT)),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        chord.dispatch_one(&map, ev('8', Modifiers::ALT)),
        DispatchOutcome::Unmatched
    );
}

#[test]
fn lossless_shift_digits_plus_and_space_dispatch_cleanly() {
    let map: Keymap<u8> = Keymap::from_defaults(&[
        (1, &["Ctrl+1"]),
        (2, &["Ctrl+Shift+1"]),
        (3, &["+"]),
        (4, &["Ctrl++"]),
        (5, &["Shift+Space"]),
        (6, &["Ctrl+Space"]),
    ]);
    let mut chord = ChordState::default();
    let cs = Modifiers::CONTROL | Modifiers::SHIFT;
    let ev = |ch, m| KeyEvent::new(KeyCode::Char(ch), m);
    for (event, expected) in [
        (ev('1', Modifiers::CONTROL), 1),
        (ev('1', cs), 2),
        (ev('+', Modifiers::NONE), 3),
        (ev('+', Modifiers::SHIFT), 3),
        (ev('+', Modifiers::CONTROL), 4),
        (ev(' ', Modifiers::SHIFT), 5),
        (ev(' ', Modifiers::CONTROL), 6),
    ] {
        assert_eq!(
            chord.dispatch_one(&map, event),
            DispatchOutcome::Matched(expected)
        );
    }
}

#[test]
fn parse_key_seq_rejects_invalid_specs_and_mismatched_chord_aborts_pending() {
    for invalid in [
        "",
        "   ",
        "Ctrl+",
        "++",
        "Ctrl+++",
        "+a",
        "NotAMod+a",
        "Ctrl+NotAKey",
        "F0",
        "F36",
    ] {
        assert!(
            parse_key_seq(invalid).is_err(),
            "expected error for {invalid:?}"
        );
    }

    let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert_eq!(
        vim.chord.dispatch_one(&vim.nav, key(KeyCode::Char('x'))),
        DispatchOutcome::Aborted
    );
    assert!(!vim.chord.is_pending());
}

#[test]
fn chord_state_dispatch_layers_respects_priority_and_aborts_cleanly() {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Combined {
        Primary(u8),
        Secondary(u8),
    }

    let primary: Keymap<u8> = Keymap::from_defaults(&[(1, &["g g"]), (2, &["x"])]);
    let secondary: Keymap<u8> = Keymap::from_defaults(&[(10, &["t"]), (11, &["x"])]);
    let mut chord = ChordState::default();

    let dispatch = |chord: &mut ChordState, ev: KeyEvent| {
        chord.dispatch_layers(ev, |seq| {
            primary
                .probe(seq)
                .map(Combined::Primary)
                .or_else(|| secondary.probe(seq).map(Combined::Secondary))
        })
    };

    // Unmatched key with empty pending returns Unmatched.
    assert_eq!(
        dispatch(&mut chord, key(KeyCode::Char('z'))),
        DispatchOutcome::Unmatched
    );

    // Primary wins on overlapping single-key binding `x`.
    assert_eq!(
        dispatch(&mut chord, key(KeyCode::Char('x'))),
        DispatchOutcome::Matched(Combined::Primary(2))
    );

    // Secondary matches when primary has no binding.
    assert_eq!(
        dispatch(&mut chord, key(KeyCode::Char('t'))),
        DispatchOutcome::Matched(Combined::Secondary(10))
    );

    // Pending `g` followed by `t` (which is bound in secondary!) must return Aborted, not Secondary(10).
    assert_eq!(
        dispatch(&mut chord, key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert_eq!(
        dispatch(&mut chord, key(KeyCode::Char('t'))),
        DispatchOutcome::Aborted
    );
    assert!(!chord.is_pending());

    // Pending `g` followed by `g` matches Primary(1).
    assert_eq!(
        dispatch(&mut chord, key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert_eq!(
        dispatch(&mut chord, key(KeyCode::Char('g'))),
        DispatchOutcome::Matched(Combined::Primary(1))
    );
    assert!(!chord.is_pending());
}

#[test]
fn dispatch_modal_nav_ignores_unrelated_modal_chord_prefixes() {
    let file = KeymapFile::parse_toml("[common.modal]\ntest_notification = \"j t\"\n");
    let mut vim = CommonKeymap::load(KeymapPreset::Vim, &file);

    assert_eq!(
        vim.dispatch_modal_nav(key(KeyCode::Char('j'))),
        DispatchOutcome::Matched(super::TwoLayerAction::Second(CommonNavAction::MoveDown))
    );
    assert!(!vim.chord.is_pending());
}
