//! Unit, reducer, and 80×24 UI render tests for [`MeetKeymap`] integration in `kerm-meet`.

use std::path::PathBuf;

use kerm_meet_rt::{ConnectionState, RoomMessage};
use kerm_tui::{
    BannerKind, ChordEventExt, CommonComposerAction, DispatchOutcome, KeymapFile, KeymapPreset,
    ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::{Terminal, backend::TestBackend};

use super::{MeetControlsAction, MeetGlobalAction, MeetKeymap};
use crate::{
    action::{Action, Effect, reduce},
    state::{AppState, Overlay, RoomFocus, Screen},
    ui,
};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), Modifiers::CONTROL)
}

fn connected_room_state() -> AppState {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    state.active_room = Some("standup-dev".to_owned());
    state.connection = ConnectionState::Connected;
    state.session_generation = 1;
    state
}

fn run_slash_command(state: &mut AppState, cmd: &str) -> Vec<Effect> {
    state.room_focus = RoomFocus::Chat;
    state.replace_composer_text(cmd);
    reduce(state, Action::Key(key(KeyCode::Enter)))
}

fn render_to_string(state: &AppState, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap_or_else(|_| unreachable!());
    let _ = terminal.draw(|f| ui::draw(f, state));
    let buf = terminal.backend().buffer();
    (0..height)
        .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn presets_preserve_meet_controls_without_h_or_l_collisions() {
    let expected = [
        ('h', MeetControlsAction::ToggleHand),
        ('l', MeetControlsAction::LeaveRoom),
        ('m', MeetControlsAction::ToggleMic),
        ('v', MeetControlsAction::ToggleCamera),
        ('w', MeetControlsAction::ToggleVideoStage),
        ('n', MeetControlsAction::NextSpeaker),
        ('p', MeetControlsAction::PrevSpeaker),
        ('a', MeetControlsAction::OpenAudioPicker),
        ('c', MeetControlsAction::OpenCameraPicker),
        ('?', MeetControlsAction::OpenHelp),
    ];
    for &preset in KeymapPreset::ALL {
        let mut km = MeetKeymap::from_preset(preset);
        assert_eq!(
            km.common.chord.dispatch_key(&km.global, ctrl('t')),
            DispatchOutcome::Matched(MeetGlobalAction::OpenThemePicker),
        );
        for (ch, action) in expected {
            assert_eq!(
                km.common
                    .chord
                    .dispatch_key(&km.controls, key(KeyCode::Char(ch))),
                DispatchOutcome::Matched(action),
                "preset {preset:?} char {ch:?}"
            );
        }
    }
}

#[test]
fn vim_preset_inherits_gg_chord_and_half_page_scrolls_into_controls() {
    let mut vim = MeetKeymap::from_preset(KeymapPreset::Vim);
    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.controls, key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned()),
    );
    assert_eq!(vim.pending_prefix().as_deref(), Some("g"));
    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.controls, key(KeyCode::Char('g'))),
        DispatchOutcome::Matched(MeetControlsAction::JumpTop),
    );
    assert_eq!(vim.pending_prefix(), None);

    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.controls, key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned()),
    );
    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.controls, key(KeyCode::Escape)),
        DispatchOutcome::Aborted,
    );
    assert_eq!(vim.pending_prefix(), None);
    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.controls, key(KeyCode::Char('G'))),
        DispatchOutcome::Matched(MeetControlsAction::JumpBottom),
    );
    assert_eq!(
        vim.common.chord.dispatch_key(&vim.controls, ctrl('u')),
        DispatchOutcome::Matched(MeetControlsAction::HalfPageUp),
    );
    assert_eq!(
        vim.common.chord.dispatch_key(&vim.controls, ctrl('d')),
        DispatchOutcome::Matched(MeetControlsAction::HalfPageDown),
    );
}

#[test]
fn three_layer_cascade_inherits_common_nav_and_applies_meet_overrides_and_unbinds() {
    use DispatchOutcome::{Matched, Unmatched};
    use MeetControlsAction as C;

    let file = KeymapFile::parse_toml(
        "[common.nav]\njump_bottom = [\"}\"]\nmove_left = [\"h\"]\nmove_right = [\"l\"]\n\
         [common.composer]\nsend = [\"Ctrl+Enter\"]\n\
         [meet.global]\nopen_theme_picker = [\"Alt+t\"]\n\
         [meet.controls]\ntoggle_mic = [\"Space\"]\ntoggle_video_stage = []\n\
         [meet.composer]\nclear_input = [\"Ctrl+L\"]\n",
    );
    let mut km = MeetKeymap::load(KeymapPreset::Default, &file);
    let chord = &mut km.common.chord;
    for (ch, expected) in [
        ('}', Matched(C::JumpBottom)),
        ('h', Matched(C::ToggleHand)),
        ('l', Matched(C::LeaveRoom)),
        ('m', Unmatched),
        (' ', Matched(C::ToggleMic)),
    ] {
        assert_eq!(
            chord.dispatch_key(&km.controls, key(KeyCode::Char(ch))),
            expected
        );
    }
    assert_eq!(chord.dispatch_key(&km.global, ctrl('t')), Unmatched);
    let alt_t = KeyEvent::new(KeyCode::Char('t'), Modifiers::ALT);
    assert_eq!(
        chord.dispatch_key(&km.global, alt_t),
        Matched(MeetGlobalAction::OpenThemePicker)
    );
    assert_eq!(km.controls.primary_key(C::ToggleVideoStage), None);
    let ctrl_enter = KeyEvent::new(KeyCode::Enter, Modifiers::CONTROL);
    assert_eq!(
        chord.dispatch_key(&km.composer, ctrl_enter),
        Matched(CommonComposerAction::Send)
    );
    assert_eq!(
        chord.dispatch_key(&km.composer, ctrl('l')),
        Matched(CommonComposerAction::ClearInput)
    );
}

#[test]
fn slash_keymap_picker_and_mouse_click_switch_preset() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = connected_room_state();

    assert_eq!(run_slash_command(&mut state, "/keymap"), Vec::new());
    assert!(matches!(state.overlay, Overlay::KeymapPicker(_)));

    let picker_frame = render_to_string(&state, 80, 24);
    assert!(picker_frame.contains("Default") && picker_frame.contains("Vim"));
    assert!(state.layout.get().keymap_list.height >= 2);

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.keymap.preset, KeymapPreset::Vim);
    assert_eq!(effects, vec![Effect::SaveKeymap("vim".to_owned())]);
    assert_eq!(state.banner_kind, BannerKind::Info);

    state.open_keymap_picker();
    let _ = render_to_string(&state, 80, 24);
    let list = state.layout.get().keymap_list;
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: list.x.saturating_add(1),
        row: list.y,
        modifiers: Modifiers::NONE,
    };
    let effects = reduce(&mut state, Action::Mouse(click));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.keymap.preset, KeymapPreset::Default);
    assert_eq!(state.keymap_name, "default");
    assert_eq!(effects, vec![Effect::SaveKeymap("default".to_owned())]);
}

#[test]
fn slash_keymap_new_edit_and_update_work() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = connected_room_state();

    assert_eq!(run_slash_command(&mut state, "/keymap edit"), Vec::new());
    assert_eq!(state.banner_kind, BannerKind::Error);
    assert_eq!(
        run_slash_command(&mut state, "/keymap update vim"),
        Vec::new()
    );
    assert_eq!(state.banner_kind, BannerKind::Error);

    assert_eq!(
        run_slash_command(&mut state, "/keymap new ergo"),
        vec![Effect::CreateKeymap {
            name: "ergo".to_owned(),
            base: KeymapPreset::Default,
            source_overrides: None,
        }]
    );

    assert_eq!(
        run_slash_command(&mut state, "/keymap edit ergo"),
        vec![Effect::EditKeymap {
            name: "ergo".to_owned(),
        }]
    );
    let _ = reduce(
        &mut state,
        Action::KeymapFileResult(kerm_tui::KeymapFileOutcome::Opened(PathBuf::from(
            "/tmp/kerm/keymaps/ergo.toml",
        ))),
    );
    assert_eq!(state.banner_kind, BannerKind::Info);
    assert!(
        state
            .banner
            .as_deref()
            .is_some_and(|b| b.contains("/keymap reload"))
    );
}

#[test]
fn slash_keymap_update_emits_effect_and_formats_banner() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = connected_room_state();
    assert_eq!(
        run_slash_command(&mut state, "/keymap update ergo"),
        vec![Effect::UpdateKeymap {
            name: "ergo".to_owned(),
        }]
    );
    let _ = reduce(
        &mut state,
        Action::KeymapFileResult(kerm_tui::KeymapFileOutcome::Updated {
            name: "ergo".to_owned(),
            path: PathBuf::from("/tmp/kerm/keymaps/ergo.toml"),
            added_actions: vec!["meet.controls.toggle_mic".to_owned()],
            added_sections: Vec::new(),
        }),
    );
    assert!(
        state
            .banner
            .as_deref()
            .is_some_and(|b| b.contains("meet.controls.toggle_mic"))
    );
}

fn keymap_file_outcome_cases(
    ergo_path: &std::path::Path,
    registry: &kerm_tui::KeymapRegistry,
) -> Vec<(&'static str, kerm_tui::KeymapFileOutcome, BannerKind, bool)> {
    use kerm_tui::{BannerKind as K, KeymapFileOutcome as O};
    let p = ergo_path.to_path_buf();
    let upd = |a, s| O::Updated {
        name: "ergo".into(),
        path: p.clone(),
        added_actions: a,
        added_sections: s,
    };
    let info = |l, o| (l, o, K::Info, false);
    let err = |l, o| (l, o, K::Error, false);
    let created = O::Created {
        name: "ergo".into(),
        path: p.clone(),
        registry: registry.clone(),
    };
    let invalid = O::InvalidToml {
        name: "ergo".into(),
        detail: "expected `=`".into(),
    };
    let many = (0..5).map(|i| format!("meet.controls.a{i}")).collect();
    vec![
        ("created", created, K::Info, true),
        info("opened", O::Opened(p.clone())),
        info(
            "updated_list",
            upd(vec!["meet.controls.toggle_mic".into()], vec![]),
        ),
        info("updated_summary", upd(many, vec!["[meet.controls]".into()])),
        info("up_to_date", O::AlreadyUpToDate("ergo".into())),
        err("already_exists", O::AlreadyExists("ergo".into())),
        err("not_found", O::NotFound("ergo".into())),
        err("invalid_toml", invalid),
        err("open_failed", O::Failed("permission denied".into())),
    ]
}

#[test]
fn keymap_file_outcomes_format_all_variants() -> Result<(), std::io::Error> {
    let tmp = tempfile::tempdir()?;
    let ergo_path = tmp.path().join("ergo.toml");
    std::fs::write(
        &ergo_path,
        "base = \"default\"\n[meet.controls]\ntoggle_mic = [\"Space\"]\n",
    )?;
    let registry = kerm_tui::KeymapRegistry::load_from_dir(tmp.path());

    let _locale = crate::i18n::TestLocaleGuard::set("en");
    for (label, outcome, expected_kind, expects_save) in
        keymap_file_outcome_cases(&ergo_path, &registry)
    {
        let mut state = connected_room_state();
        let effects = reduce(&mut state, Action::KeymapFileResult(outcome));
        assert_eq!(state.banner_kind, expected_kind, "{label}");
        let text = state.banner.as_deref().unwrap_or("");
        assert!(!text.is_empty(), "missing banner for {label}");
        assert!(
            !text.starts_with("cmd.keymap_") && !text.starts_with("keymap."),
            "untranslated key for {label}: {text}"
        );
        assert!(
            !text.contains("%{"),
            "unresolved placeholder for {label}: {text}"
        );
        let expected_effects = if expects_save {
            vec![Effect::SaveKeymap("ergo".to_owned())]
        } else {
            Vec::new()
        };
        assert_eq!(effects, expected_effects, "{label}");
    }
    Ok(())
}

#[test]
fn slash_keymap_reload_and_unknown_args_work() -> Result<(), std::io::Error> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = connected_room_state();

    assert_eq!(
        run_slash_command(&mut state, "/keymap reload"),
        vec![Effect::ReloadKeymaps]
    );
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    std::fs::write(
        dir.join("ergo.toml"),
        "base = \"default\"\n[meet.controls]\ntoggle_mic = [\"Space\"]\n",
    )?;
    let registry = kerm_tui::KeymapRegistry::load_from_dir(dir);
    let _ = reduce(&mut state, Action::KeymapsReloaded(registry));
    assert_eq!(
        run_slash_command(&mut state, "/keymap ergo"),
        vec![Effect::SaveKeymap("ergo".to_owned())]
    );
    assert_eq!(
        state
            .keymap
            .controls
            .primary_key(MeetControlsAction::ToggleMic)
            .as_deref(),
        Some("Space")
    );

    assert_eq!(run_slash_command(&mut state, "/keymap emacs"), Vec::new());
    assert_eq!(state.banner_kind, BannerKind::Error);
    Ok(())
}

#[test]
fn meet_keymap_scaffold_is_exhaustive_and_roundtrips_all_presets() {
    for &preset in KeymapPreset::ALL {
        let sections = MeetKeymap::scaffold_sections(preset);
        let scaffold = kerm_tui::render_keymap_scaffold("test-meet", preset, None, &sections);
        let parsed = KeymapFile::parse_toml(&scaffold);
        assert_eq!(parsed.base(), preset);
        assert!(parsed.is_empty());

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
        let expected = MeetKeymap::from_preset(preset);
        let actual = MeetKeymap::load(preset, &active_file);

        for &a in MeetGlobalAction::ALL {
            assert_eq!(actual.global.toml_keys(a), expected.global.toml_keys(a));
        }
        for &a in super::MeetLobbyAction::ALL {
            assert_eq!(actual.lobby.toml_keys(a), expected.lobby.toml_keys(a));
        }
        for &a in MeetControlsAction::ALL {
            assert_eq!(actual.controls.toml_keys(a), expected.controls.toml_keys(a));
        }
        for &a in CommonComposerAction::ALL {
            assert_eq!(actual.composer.toml_keys(a), expected.composer.toml_keys(a));
        }
    }
}

#[test]
fn reducer_routes_vim_gg_chord_esc_cancel_and_renders_pending_and_dynamic_help() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = connected_room_state();
    for idx in 0..14 {
        state.push_message(RoomMessage {
            sender_id: format!("peer{idx}"),
            sender_nick: format!("Peer{idx}"),
            body: format!("Line {idx}: {}", "scroll-word ".repeat(10)),
            timestamp_ms: 1_765_026_000_000 + i64::from(idx) * 1_000,
            is_self: false,
        });
    }
    state.apply_keymap(KeymapPreset::Vim);
    let _ = render_to_string(&state, 80, 24);
    let max_scroll = state.layout.get().chat_max_scroll;
    assert!(max_scroll > 5);

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    assert!(render_to_string(&state, 80, 24).contains("Keys: g…"));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert_eq!(state.chat_scroll_offset, max_scroll);

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('G'))));
    assert_eq!(state.chat_scroll_offset, 0);

    state.set_info_banner("Keep me".to_owned());
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert_eq!(state.banner.as_deref(), Some("Keep me"));

    state.reload_keymap_file(&KeymapFile::parse_toml(
        "[meet.controls]\ntoggle_mic = [\"Space\"]\ntoggle_video_stage = []\n",
    ));
    let bar_frame = render_to_string(&state, 120, 24);
    assert!(bar_frame.contains("Space Mic") && !bar_frame.contains("w Video"));

    state.overlay = Overlay::Help { scroll: 0 };
    let help_frame = render_to_string(&state, 80, 24);
    assert!(help_frame.contains("Space / v / h"));
    assert!(help_frame.contains("↵ / Shift+↵ / Ctrl+U"));
    assert!(help_frame.contains("Ctrl+N"));
    assert!(help_frame.contains("F5"));
    assert!(help_frame.contains('?'));
    state.overlay = Overlay::Help {
        scroll: state.layout.get().help_max_scroll,
    };
    let help_bottom = render_to_string(&state, 80, 24);
    assert!(help_bottom.contains("/keymap"));
}

#[test]
fn normalized_redraw_and_lobby_actions_respect_keymap_overrides() {
    let mut state = AppState::new(
        ThemePreset::default(),
        "Alice".to_owned(),
        vec!["alpha".to_owned(), "beta".to_owned()],
    );
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Function(5)))),
        vec![Effect::Redraw]
    );
    assert_eq!(
        reduce(&mut state, Action::Key(ctrl('l'))),
        vec![Effect::Redraw]
    );

    state.reload_keymap_file(&KeymapFile::parse_toml(
        "[common.global]\nredraw = \"F6\"\n[meet.lobby]\nrandom_room = \"Ctrl+R\"\n",
    ));
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Function(5)))),
        Vec::new()
    );
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Function(6)))),
        vec![Effect::Redraw]
    );

    let _ = reduce(&mut state, Action::Key(ctrl('n')));
    assert_eq!(state.room_input, "");
    let _ = reduce(&mut state, Action::Key(ctrl('r')));
    assert!(state.room_input.starts_with("kerm-"));
}

#[test]
fn common_global_multi_key_chord_dispatches_once_in_theme_and_audio_pickers() {
    let mut state = connected_room_state();
    state.reload_keymap_file(&KeymapFile::parse_toml(
        "[common.global]\nfocus_next = [\"g n\", \"g g\"]\n",
    ));

    // ThemePicker: `g` once stays pending without moving; second key completes `g g` and `g n`.
    state.open_theme_picker();
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    assert!(matches!(&state.overlay, Overlay::ThemePicker(p) if p.selected == 0));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(&state.overlay, Overlay::ThemePicker(p) if p.selected == 1));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('n'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(&state.overlay, Overlay::ThemePicker(p) if p.selected == 2));

    // AudioPicker: `g` once stays pending without switching section; `n` / `g` toggles section.
    state.overlay = Overlay::AudioPicker(crate::state::AudioPickerState {
        devices: kerm_meet_media::AudioDevices::default(),
        section: crate::state::AudioPickerSection::Input,
        input_selected: 0,
        output_selected: 0,
    });
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    assert!(matches!(
        &state.overlay,
        Overlay::AudioPicker(p) if p.section == crate::state::AudioPickerSection::Input
    ));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('n'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(
        &state.overlay,
        Overlay::AudioPicker(p) if p.section == crate::state::AudioPickerSection::Output
    ));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(
        &state.overlay,
        Overlay::AudioPicker(p) if p.section == crate::state::AudioPickerSection::Input
    ));
}

#[test]
fn custom_common_global_dismiss_closes_overlays_and_reverts_theme_preview() {
    let mut state = connected_room_state();
    state.reload_keymap_file(&KeymapFile::parse_toml(
        "[common.global]\ndismiss = \"Ctrl+G\"\n",
    ));

    state.overlay = Overlay::Help { scroll: 0 };
    let _ = reduce(&mut state, Action::Key(ctrl('g')));
    assert_eq!(state.overlay, Overlay::None);

    state.overlay = Overlay::NotifySettings(kerm_tui::NotifySettingsState::open(0));
    let _ = reduce(&mut state, Action::Key(ctrl('g')));
    assert_eq!(state.overlay, Overlay::None);

    // ThemePicker: move selection to preview a different theme, then Ctrl+G closes & reverts.
    let original_theme = state.theme_name.clone();
    state.open_theme_picker();
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    assert_ne!(state.theme_name, original_theme);
    let _ = reduce(&mut state, Action::Key(ctrl('g')));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_name, original_theme);
}

#[test]
fn lobby_random_room_chord_holds_pending_without_typing_and_triggers_on_second_key() {
    let mut state = AppState::new(ThemePreset::default(), "Alice".to_owned(), Vec::new());
    state.reload_keymap_file(&KeymapFile::parse_toml(
        "[meet.lobby]\nrandom_room = \"Ctrl+X r\"\n",
    ));

    // First key of chord (`Ctrl+X`): holds pending without mutating room_input.
    let effects = reduce(&mut state, Action::Key(ctrl('x')));
    assert_eq!(effects, Vec::new());
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("Ctrl+X"));
    assert_eq!(state.room_input, "");

    // Second key (`r`): completes RandomRoom without inserting `'r'` as literal text.
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('r'))));
    assert_eq!(effects, Vec::new());
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(state.room_input.starts_with("kerm-"));
}

#[test]
fn lobby_dismiss_clears_pending_lobby_chord_so_next_key_types_literally() {
    let mut state = AppState::new(ThemePreset::default(), "Alice".to_owned(), Vec::new());
    state.reload_keymap_file(&KeymapFile::parse_toml(
        "[meet.lobby]\nrandom_room = \"Ctrl+X r\"\n",
    ));

    let _ = reduce(&mut state, Action::Key(ctrl('x')));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("Ctrl+X"));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert_eq!(state.keymap.pending_prefix(), None);

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('r'))));
    assert_eq!(state.room_input, "r");
}

#[test]
fn lobby_recent_list_ctrl_n_moves_selection_in_vim_instead_of_random_room() {
    let mut state = AppState::new(
        ThemePreset::default(),
        "Alice".to_owned(),
        vec!["room-alpha".to_owned(), "room-beta".to_owned()],
    );
    state.apply_keymap(KeymapPreset::Vim);
    state.lobby_field = crate::state::LobbyField::Recent;
    state.recent_selected = 0;
    state.room_input.clear();

    let _ = reduce(&mut state, Action::Key(ctrl('n')));
    assert_eq!(state.lobby_field, crate::state::LobbyField::Recent);
    assert_eq!(state.recent_selected, 1);
    assert_eq!(state.room_input, "");

    let _ = reduce(&mut state, Action::Key(ctrl('p')));
    assert_eq!(state.recent_selected, 0);

    // In Default preset, Ctrl+N is unbound in `[common.nav]` so it falls through to RandomRoom.
    state.apply_keymap(KeymapPreset::Default);
    state.lobby_field = crate::state::LobbyField::Recent;
    state.room_input.clear();
    let _ = reduce(&mut state, Action::Key(ctrl('n')));
    assert_eq!(state.lobby_field, crate::state::LobbyField::Room);
    assert!(state.room_input.starts_with("kerm-"));
}

#[test]
fn lossless_shifted_overrides_stay_distinct_and_display_in_help() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let file = KeymapFile::parse_toml(
        "[meet.global]\nopen_theme_picker = \"Ctrl+Shift+1\"\n\
         [meet.controls]\ntoggle_mic = \"Shift+Alt+7\"\n\
         toggle_camera = \"Alt+Shift+/\"\nleave_room = \"Shift+Alt+X\"\n",
    );
    let mut km = MeetKeymap::load(KeymapPreset::Default, &file);
    let alt_shift = |ch| KeyEvent::new(KeyCode::Char(ch), Modifiers::ALT | Modifiers::SHIFT);
    let alt_plain = |ch| KeyEvent::new(KeyCode::Char(ch), Modifiers::ALT);
    let ctrl_shift_1 = KeyEvent::new(KeyCode::Char('1'), Modifiers::CONTROL | Modifiers::SHIFT);
    let chord = &mut km.common.chord;
    assert_eq!(
        chord.dispatch_key(&km.global, ctrl_shift_1),
        DispatchOutcome::Matched(MeetGlobalAction::OpenThemePicker)
    );
    assert_eq!(
        chord.dispatch_key(&km.global, ctrl('1')),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        km.global
            .primary_key(MeetGlobalAction::OpenThemePicker)
            .as_deref(),
        Some("Ctrl+Shift+1")
    );

    for (action, shifted, plain, label) in [
        (MeetControlsAction::ToggleMic, '7', '7', "Alt+Shift+7"),
        (MeetControlsAction::ToggleCamera, '/', '/', "Alt+Shift+/"),
        (MeetControlsAction::LeaveRoom, 'X', 'x', "Alt+Shift+X"),
    ] {
        let matched = DispatchOutcome::Matched(action);
        let chord = &mut km.common.chord;
        assert_eq!(
            chord.dispatch_key(&km.controls, alt_shift(shifted)),
            matched
        );
        assert_eq!(
            chord.dispatch_key(&km.controls, alt_plain(plain)),
            DispatchOutcome::Unmatched
        );
        assert_eq!(km.controls.primary_key(action).as_deref(), Some(label));
    }

    let mut state = connected_room_state();
    state.reload_keymap_file(&file);
    state.overlay = Overlay::Help { scroll: 0 };
    let help_frame = render_to_string(&state, 100, 24);
    for expected in ["Ctrl+Shift+1", "Alt+Shift+7", "Alt+Shift+/", "Alt+Shift+X"] {
        assert!(help_frame.contains(expected), "missing {expected}");
    }
}

#[test]
fn lossless_shifted_overrides_roundtrip_through_toml_scaffold() {
    let source = KeymapFile::parse_toml(
        "[meet.global]\nopen_theme_picker = \"Ctrl+Shift+1\"\n\
         [meet.controls]\ntoggle_mic = \"Shift+Alt+7\"\n\
         toggle_camera = \"Alt+Shift+/\"\nleave_room = \"Shift+Alt+X\"\n",
    );
    let sections = MeetKeymap::scaffold_sections(KeymapPreset::Default);
    let scaffold = kerm_tui::render_keymap_scaffold(
        "shifted",
        KeymapPreset::Default,
        Some(&source),
        &sections,
    );
    let reparsed = KeymapFile::parse_toml(&scaffold);
    let mut km = MeetKeymap::load(KeymapPreset::Default, &reparsed);

    assert_eq!(
        km.global.toml_keys(MeetGlobalAction::OpenThemePicker),
        vec!["Ctrl+Shift+1".to_owned()]
    );
    assert_eq!(
        km.controls.toml_keys(MeetControlsAction::ToggleMic),
        vec!["Alt+Shift+7".to_owned()]
    );
    assert_eq!(
        km.controls.toml_keys(MeetControlsAction::ToggleCamera),
        vec!["Alt+Shift+/".to_owned()]
    );
    assert_eq!(
        km.controls.toml_keys(MeetControlsAction::LeaveRoom),
        vec!["Alt+Shift+X".to_owned()]
    );
    assert_eq!(
        km.common.chord.dispatch_key(
            &km.controls,
            KeyEvent::new(KeyCode::Char('7'), Modifiers::ALT | Modifiers::SHIFT)
        ),
        DispatchOutcome::Matched(MeetControlsAction::ToggleMic)
    );
    assert_eq!(
        km.common.chord.dispatch_key(
            &km.controls,
            KeyEvent::new(KeyCode::Char('7'), Modifiers::ALT)
        ),
        DispatchOutcome::Unmatched
    );
}

#[test]
fn focus_lost_clears_pending_chord_state() {
    let mut state = connected_room_state();
    state.apply_keymap(KeymapPreset::Vim);
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    let _ = reduce(&mut state, Action::FocusChanged(false));
    assert_eq!(state.keymap.pending_prefix(), None);
}
