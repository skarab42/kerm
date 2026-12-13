//! Unit, reducer, and 80×24 TUI rendering tests for `kerm-chat` keymaps.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::{channel::Channel, post::Post};
use kerm_tui::{CommonGlobalAction, DispatchOutcome, KeymapFile, KeymapPreset, ThemePreset};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;
use uuid::Uuid;

use super::{
    ChatComposerAction, ChatGlobalAction, ChatKeymap, ChatMessagesAction, ChatSidebarAction,
};
use crate::{
    action::{Action, Effect, SessionEffect, WorkspaceAction, reduce},
    state::{AppState, FocusPane, Overlay},
    ui,
};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL)
}

fn alt(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::ALT)
}

fn make_post(id: u128, channel_id: Uuid, message: &str, ts: u64) -> Post {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(99),
        "message": message,
        "create_at": ts,
    }))
    .unwrap_or_else(|err| unreachable!("valid post fixture: {err}"))
}

fn make_channel(id: u128, name: &str) -> Channel {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "name": name,
        "display_name": name,
        "type": "O",
    }))
    .unwrap_or_else(|err| unreachable!("valid channel fixture: {err}"))
}

fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
    let buf = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

#[test]
fn default_and_vscode_presets_expose_expected_bindings() {
    let mut default_km = ChatKeymap::from_preset(KeymapPreset::Default);
    assert_eq!(
        default_km.global.dispatch(ctrl('k')),
        DispatchOutcome::Matched(ChatGlobalAction::QuickSwitcher)
    );
    assert_eq!(
        default_km.messages.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Matched(ChatMessagesAction::JumpPermalink)
    );
    assert_eq!(
        default_km.messages.dispatch(key(KeyCode::Char('/'))),
        DispatchOutcome::Unmatched
    );

    let mut vscode_km = ChatKeymap::from_preset(KeymapPreset::Vscode);
    assert_eq!(
        vscode_km.common.global.dispatch(ctrl('q')),
        DispatchOutcome::Matched(CommonGlobalAction::Quit)
    );
    assert_eq!(
        vscode_km.global.dispatch(ctrl('p')),
        DispatchOutcome::Matched(ChatGlobalAction::QuickSwitcher)
    );
    assert_eq!(
        vscode_km.messages.dispatch(key(KeyCode::F(2))),
        DispatchOutcome::Matched(ChatMessagesAction::Edit)
    );
    assert_eq!(
        vscode_km.messages.dispatch(key(KeyCode::Delete)),
        DispatchOutcome::Matched(ChatMessagesAction::Delete)
    );
    assert_eq!(
        vscode_km.sidebar.dispatch(key(KeyCode::Char('j'))),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        vscode_km.sidebar.dispatch(key(KeyCode::Delete)),
        DispatchOutcome::Matched(ChatSidebarAction::DeleteDraft)
    );
}

#[test]
fn vscode_ctrl_shift_c_copies_without_triggering_quit() {
    let mut vscode_km = ChatKeymap::from_preset(KeymapPreset::Vscode);
    assert_eq!(
        vscode_km
            .messages
            .primary_key(ChatMessagesAction::Copy)
            .as_deref(),
        Some("Ctrl+Shift+C")
    );
    let ctrl_shift_c = KeyEvent::new(
        KeyCode::Char('C'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(
        vscode_km.common.global.dispatch(ctrl_shift_c),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        vscode_km.messages.dispatch(ctrl_shift_c),
        DispatchOutcome::Matched(ChatMessagesAction::Copy)
    );
    assert_eq!(
        vscode_km.common.global.dispatch(ctrl('c')),
        DispatchOutcome::Matched(CommonGlobalAction::Quit)
    );
}

#[test]
fn vim_preset_exposes_expected_bindings() {
    let mut vim_km = ChatKeymap::from_preset(KeymapPreset::Vim);
    assert_eq!(
        vim_km.global.dispatch(alt(KeyCode::Char('k'))),
        DispatchOutcome::Matched(ChatGlobalAction::PrevChannel)
    );
    assert_eq!(
        vim_km.global.dispatch(alt(KeyCode::Char('j'))),
        DispatchOutcome::Matched(ChatGlobalAction::NextChannel)
    );
    assert_eq!(
        vim_km.messages.dispatch(ctrl('u')),
        DispatchOutcome::Matched(ChatMessagesAction::HalfPageUp)
    );
    assert_eq!(
        vim_km.messages.dispatch(ctrl('d')),
        DispatchOutcome::Matched(ChatMessagesAction::HalfPageDown)
    );
    assert_eq!(
        vim_km.messages.dispatch(key(KeyCode::Char('{'))),
        DispatchOutcome::Matched(ChatMessagesAction::JumpTop)
    );
    assert_eq!(
        vim_km.messages.dispatch(key(KeyCode::Char('}'))),
        DispatchOutcome::Matched(ChatMessagesAction::JumpBottom)
    );
    assert_eq!(
        vim_km.messages.dispatch(key(KeyCode::Char('/'))),
        DispatchOutcome::Matched(ChatMessagesAction::SearchLocal)
    );
    assert_eq!(
        vim_km.sidebar.dispatch(key(KeyCode::Char('/'))),
        DispatchOutcome::Matched(ChatSidebarAction::SearchLocal)
    );
}

#[test]
fn vim_multi_key_chords_work_for_gg_gf_and_za() {
    let mut vim = ChatKeymap::from_preset(KeymapPreset::Vim);

    assert_eq!(
        vim.messages.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert_eq!(vim.pending_prefix().as_deref(), Some("g"));
    assert_eq!(
        vim.messages.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Matched(ChatMessagesAction::JumpTop)
    );
    assert_eq!(vim.pending_prefix(), None);

    assert_eq!(
        vim.messages.dispatch(key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert_eq!(
        vim.messages.dispatch(key(KeyCode::Char('f'))),
        DispatchOutcome::Matched(ChatMessagesAction::JumpPermalink)
    );

    assert_eq!(
        vim.sidebar.dispatch(key(KeyCode::Char('z'))),
        DispatchOutcome::Pending("z".to_owned())
    );
    assert_eq!(
        vim.sidebar.dispatch(key(KeyCode::Char('a'))),
        DispatchOutcome::Matched(ChatSidebarAction::ToggleSection)
    );
}

#[test]
fn three_layer_cascade_inherits_common_overrides_and_supports_unbind() {
    let file = KeymapFile::parse_toml(
        r#"
[common.nav]
move_up = "w"
jump_top = []

[common.composer]
clear_input = []

[chat.sidebar]
jump_top = "Home"

[chat.messages]
edit = "i"
copy = []
"#,
    );
    let mut km = ChatKeymap::load(KeymapPreset::Default, &file);

    // Layer 2 ([common.nav]) inherited into both sidebar and messages.
    assert_eq!(
        km.sidebar.dispatch(key(KeyCode::Char('w'))),
        DispatchOutcome::Matched(ChatSidebarAction::MoveUp)
    );
    assert_eq!(
        km.messages.dispatch(key(KeyCode::Char('w'))),
        DispatchOutcome::Matched(ChatMessagesAction::MoveUp)
    );
    // Layer 2 unbind of jump_top applies to messages, while Layer 3 re-binds sidebar.
    assert_eq!(km.messages.primary_key(ChatMessagesAction::JumpTop), None);
    assert_eq!(
        km.sidebar.dispatch(key(KeyCode::Home)),
        DispatchOutcome::Matched(ChatSidebarAction::JumpTop)
    );
    // Layer 2 unbind of clear_input propagates to chat.composer.
    assert_eq!(
        km.composer.primary_key(ChatComposerAction::ClearInput),
        None
    );
    // Layer 3 app-specific override and unbind.
    assert_eq!(
        km.messages.dispatch(key(KeyCode::Char('i'))),
        DispatchOutcome::Matched(ChatMessagesAction::Edit)
    );
    assert_eq!(km.messages.primary_key(ChatMessagesAction::Copy), None);
}

#[test]
fn pending_chord_cancels_on_esc_without_clearing_selection_and_resets_on_focus_change() {
    let mut state = AppState::new(ThemePreset::default());
    state.apply_keymap(KeymapPreset::Vim);
    let ch_id = Uuid::from_u128(1);
    let p1 = make_post(10, ch_id, "first", 1000);
    let p2 = make_post(11, ch_id, "second", 2000);
    state.active_channel_id = Some(ch_id);
    state.stream.posts = vec![p1.clone(), p2.clone()];
    state.stream.selected_post_id = Some(p2.id);
    state.focus = FocusPane::Messages;

    // Press `g` -> pending chord, selection preserved.
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    assert_eq!(state.stream.selected_post_id, Some(p2.id));

    // Press `Esc` -> cancels pending chord WITHOUT clearing selected_post_id.
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Esc)));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert_eq!(state.stream.selected_post_id, Some(p2.id));

    // Press `g` then `g` -> jumps to top (oldest post `p1`).
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert_eq!(state.stream.selected_post_id, Some(p1.id));

    // Press `g` then `Tab` (wait: pending chord swallows unrelated key; focus change via sync resets).
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    state.focus = FocusPane::Sidebar;
    state.sync_composer_focus();
    assert_eq!(state.keymap.pending_prefix(), None);
}

#[test]
fn sidebar_jump_top_and_bottom_and_slash_search_work_in_vim_preset() {
    let mut state = AppState::new(ThemePreset::default());
    state.apply_keymap(KeymapPreset::Vim);
    state.channels = vec![make_channel(1, "alpha"), make_channel(2, "zeta")];
    state.rebuild_sidebar();
    state.focus = FocusPane::Sidebar;

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('G'))));
    let last_row = state.selected_row;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('{'))));
    assert!(state.selected_row < last_row);

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('/'))));
    assert!(matches!(state.overlay, Overlay::Search(_)));
}

#[test]
fn slash_keymap_command_picker_edit_and_reload_flow() {
    let mut state = AppState::new(ThemePreset::default());

    // `/keymap` opens KeymapPicker (and persists `/keymap` in command history).
    state.replace_composer_text("/keymap");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(state.overlay, Overlay::KeymapPicker(_)));
    assert!(
        effects
            .iter()
            .all(|e| matches!(e, Effect::Session(SessionEffect::SaveCommandHistory(_))))
    );

    // Down + Enter applies Vim preset and emits SaveKeymap(Vim).
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.keymap.preset, KeymapPreset::Vim);
    assert!(effects.contains(&Effect::Session(SessionEffect::SaveKeymap(
        KeymapPreset::Vim
    ))));

    // `/keymap edit` emits EditKeymap; result sets localized info banner.
    state.replace_composer_text("/keymap edit");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(effects.contains(&Effect::Session(SessionEffect::EditKeymap)));
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::KeymapEditResult(Ok(PathBuf::from(
            "/tmp/kerm/keymap.toml",
        )))),
    );
    assert!(state.banner.is_some());

    // `/keymap reload` emits ReloadKeymap; KeymapReloaded applies overrides.
    state.replace_composer_text("/keymap reload");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(effects.contains(&Effect::Session(SessionEffect::ReloadKeymap)));
    let file = KeymapFile::parse_toml("[chat.global]\nquick_switcher = \"Ctrl+G\"\n");
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::KeymapReloaded(file)),
    );
    assert_eq!(
        state
            .keymap
            .global
            .primary_key(ChatGlobalAction::QuickSwitcher)
            .as_deref(),
        Some("Ctrl+G")
    );
}

#[test]
fn renders_keymap_picker_help_modal_and_pending_indicator_at_80x24()
-> Result<(), std::convert::Infallible> {
    let mut state = AppState::new(ThemePreset::default());
    state.apply_keymap(KeymapPreset::Vim);
    state.focus = FocusPane::Messages;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));

    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
    let _frame = terminal.draw(|frame| ui::draw(frame, &state))?;
    let text = buffer_text(&terminal);
    assert!(
        text.contains("g …"),
        "expected pending chord indicator in 80x24 footer:\n{text}"
    );
    assert!(
        text.contains("k/j"),
        "expected vim primary keys in 80x24 help bar:\n{text}"
    );

    // Keymap picker modal renders cleanly at 80x24.
    state.open_overlay(Overlay::KeymapPicker(kerm_tui::KeymapPickerState::open(
        KeymapPreset::Vim,
    )));
    let _frame = terminal.draw(|frame| ui::draw(frame, &state))?;
    let picker_text = buffer_text(&terminal);
    assert!(picker_text.contains("Default") && picker_text.contains("Vim"));

    // Help modal renders dynamic keymap bindings (including VS Code `Ctrl+P`) at 80x24.
    state.apply_keymap(KeymapPreset::Vscode);
    state.open_overlay(Overlay::Help);
    let _frame = terminal.draw(|frame| ui::draw(frame, &state))?;
    let help_text = buffer_text(&terminal);
    assert!(
        help_text.contains("Ctrl+P"),
        "expected vscode Ctrl+P in /help modal:\n{help_text}"
    );
    assert!(
        help_text.contains("/keymap"),
        "expected /keymap command in /help modal:\n{help_text}"
    );
    Ok(())
}
