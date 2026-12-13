//! Unit, reducer, and 80×24 UI render tests for [`MeetKeymap`] integration in `kerm-meet`.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_meet_rt::{ConnectionState, RoomMessage};
use kerm_tui::{
    BannerKind, CommonComposerAction, DispatchOutcome, KeymapFile, KeymapPreset, ThemePreset,
};
use ratatui::{Terminal, backend::TestBackend};

use super::{MeetControlsAction, MeetGlobalAction, MeetKeymap};
use crate::{
    action::{Action, Effect, reduce},
    state::{AppState, Overlay, RoomFocus, Screen},
    ui,
};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn connected_room_state() -> AppState {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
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
            km.global.dispatch(ctrl('t')),
            DispatchOutcome::Matched(MeetGlobalAction::OpenThemePicker),
        );
        for (ch, action) in expected {
            assert_eq!(
                km.controls.dispatch(key(KeyCode::Char(ch))),
                DispatchOutcome::Matched(action),
                "preset {preset:?} char {ch:?}"
            );
        }
    }
    let mut vscode = MeetKeymap::from_preset(KeymapPreset::Vscode);
    assert_eq!(
        vscode.controls.dispatch(key(KeyCode::F(1))),
        DispatchOutcome::Matched(MeetControlsAction::OpenHelp),
    );
}

#[test]
fn vim_preset_inherits_gg_chord_and_half_page_scrolls_into_controls() {
    let mut vim = MeetKeymap::from_preset(KeymapPreset::Vim);
    assert_eq!(
        vim.controls.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned()),
    );
    assert_eq!(vim.pending_prefix().as_deref(), Some("g"));
    assert_eq!(
        vim.controls.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Matched(MeetControlsAction::JumpTop),
    );
    assert_eq!(vim.pending_prefix(), None);

    assert_eq!(
        vim.controls.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned()),
    );
    assert_eq!(
        vim.controls.dispatch(key(KeyCode::Esc)),
        DispatchOutcome::Unmatched,
    );
    assert_eq!(vim.pending_prefix(), None);
    assert_eq!(
        vim.controls.dispatch(key(KeyCode::Char('G'))),
        DispatchOutcome::Matched(MeetControlsAction::JumpBottom),
    );
    assert_eq!(
        vim.controls.dispatch(ctrl('u')),
        DispatchOutcome::Matched(MeetControlsAction::HalfPageUp),
    );
    assert_eq!(
        vim.controls.dispatch(ctrl('d')),
        DispatchOutcome::Matched(MeetControlsAction::HalfPageDown),
    );
}

#[test]
fn three_layer_cascade_inherits_common_nav_and_applies_meet_overrides_and_unbinds() {
    let file = KeymapFile::parse_toml(
        "[common.nav]\njump_bottom = [\"}\"]\nmove_left = [\"h\"]\nmove_right = [\"l\"]\n\
         [common.composer]\nsend = [\"Ctrl+Enter\"]\n\
         [meet.global]\nopen_theme_picker = [\"Alt+t\"]\n\
         [meet.controls]\ntoggle_mic = [\"Space\"]\ntoggle_video_stage = []\n\
         [meet.composer]\nclear_input = [\"Ctrl+L\"]\n",
    );
    let mut km = MeetKeymap::load(KeymapPreset::Default, &file);

    assert_eq!(
        km.controls.dispatch(key(KeyCode::Char('}'))),
        DispatchOutcome::Matched(MeetControlsAction::JumpBottom),
    );
    assert_eq!(
        km.controls.dispatch(key(KeyCode::Char('h'))),
        DispatchOutcome::Matched(MeetControlsAction::ToggleHand),
    );
    assert_eq!(
        km.controls.dispatch(key(KeyCode::Char('l'))),
        DispatchOutcome::Matched(MeetControlsAction::LeaveRoom),
    );
    assert_eq!(km.global.dispatch(ctrl('t')), DispatchOutcome::Unmatched);
    assert_eq!(
        km.global
            .dispatch(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::ALT)),
        DispatchOutcome::Matched(MeetGlobalAction::OpenThemePicker),
    );
    assert_eq!(
        km.controls.dispatch(key(KeyCode::Char('m'))),
        DispatchOutcome::Unmatched,
    );
    assert_eq!(
        km.controls.dispatch(key(KeyCode::Char(' '))),
        DispatchOutcome::Matched(MeetControlsAction::ToggleMic),
    );
    assert_eq!(
        km.controls
            .primary_key(MeetControlsAction::ToggleVideoStage),
        None
    );
    assert_eq!(
        km.composer
            .dispatch(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL)),
        DispatchOutcome::Matched(CommonComposerAction::Send),
    );
    assert_eq!(
        km.composer.dispatch(ctrl('l')),
        DispatchOutcome::Matched(CommonComposerAction::ClearInput),
    );
}

#[test]
fn slash_keymap_picker_and_mouse_click_switch_preset() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = connected_room_state();

    assert_eq!(run_slash_command(&mut state, "/keymap"), Vec::new());
    assert!(matches!(state.overlay, Overlay::KeymapPicker(_)));

    let picker_frame = render_to_string(&state, 80, 24);
    assert!(
        picker_frame.contains("Default")
            && picker_frame.contains("Vim")
            && picker_frame.contains("VS Code")
    );
    assert!(state.layout.get().keymap_list.height >= 3);

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.keymap.preset, KeymapPreset::Vim);
    assert_eq!(effects, vec![Effect::SaveKeymap(KeymapPreset::Vim)]);
    assert_eq!(state.banner_kind, BannerKind::Info);

    state.open_keymap_picker();
    let _ = render_to_string(&state, 80, 24);
    let list = state.layout.get().keymap_list;
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: list.x.saturating_add(1),
        row: list.y.saturating_add(2),
        modifiers: KeyModifiers::NONE,
    };
    let effects = reduce(&mut state, Action::Mouse(click));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.keymap.preset, KeymapPreset::Vscode);
    assert_eq!(effects, vec![Effect::SaveKeymap(KeymapPreset::Vscode)]);
}

#[test]
fn slash_keymap_edit_reload_and_unknown_args_work() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = connected_room_state();

    assert_eq!(
        run_slash_command(&mut state, "/keymap edit"),
        vec![Effect::EditKeymap]
    );
    let _ = reduce(
        &mut state,
        Action::KeymapEditResult(Ok(PathBuf::from("/tmp/kerm/keymap.toml"))),
    );
    assert_eq!(state.banner_kind, BannerKind::Info);
    assert!(
        state
            .banner
            .as_deref()
            .is_some_and(|b| b.contains("/keymap reload"))
    );

    assert_eq!(
        run_slash_command(&mut state, "/keymap reload"),
        vec![Effect::ReloadKeymap]
    );
    let file = KeymapFile::parse_toml("[meet.controls]\ntoggle_mic = [\"Space\"]\n");
    let _ = reduce(&mut state, Action::KeymapReloaded(file));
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
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Esc)));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert_eq!(state.banner.as_deref(), Some("Keep me"));

    state.reload_keymap_file(KeymapFile::parse_toml(
        "[meet.controls]\ntoggle_mic = [\"Space\"]\ntoggle_video_stage = []\n",
    ));
    let bar_frame = render_to_string(&state, 120, 24);
    assert!(bar_frame.contains("Space Mic") && !bar_frame.contains("w Video"));

    state.overlay = Overlay::Help { scroll: 0 };
    let help_frame = render_to_string(&state, 80, 24);
    assert!(help_frame.contains("Space / v / h") && help_frame.contains("/keymap"));
}
