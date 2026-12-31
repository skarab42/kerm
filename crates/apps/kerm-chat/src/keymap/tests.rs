//! Unit, reducer, and 80×24 TUI rendering tests for `kerm-chat` keymaps.

use std::path::PathBuf;

use kerm_chat_api::models::{channel::Channel, post::Post};
use kerm_tui::{
    ChordEventExt, CommonGlobalAction, DispatchOutcome, KeymapFile, KeymapPreset, ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers},
};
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
    KeyEvent::new(code, Modifiers::NONE)
}

fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), Modifiers::CONTROL)
}

fn alt(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::ALT)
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
fn default_preset_exposes_expected_bindings() {
    let mut default_km = ChatKeymap::from_preset(KeymapPreset::Default);
    assert_eq!(
        default_km
            .common
            .chord
            .dispatch_key(&default_km.global, ctrl('k')),
        DispatchOutcome::Matched(ChatGlobalAction::QuickSwitcher)
    );
    for (ch, expected) in [
        ('g', ChatMessagesAction::JumpPermalink),
        ('Y', ChatMessagesAction::CopyCode),
        ('C', ChatMessagesAction::ViewInfoCard),
    ] {
        assert_eq!(
            default_km
                .common
                .chord
                .dispatch_key(&default_km.messages, key(KeyCode::Char(ch))),
            DispatchOutcome::Matched(expected)
        );
    }
    assert_eq!(
        default_km
            .common
            .chord
            .dispatch_key(&default_km.messages, key(KeyCode::Char('/'))),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        default_km
            .common
            .chord
            .dispatch_key(&default_km.sidebar, key(KeyCode::Char('j'))),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        default_km.common.chord.dispatch_key(
            &default_km.global,
            KeyEvent::new(KeyCode::Char('d'), Modifiers::ALT)
        ),
        DispatchOutcome::Matched(ChatGlobalAction::OpenDrafts)
    );
    assert_eq!(
        default_km.common.chord.dispatch_key(
            &default_km.composer,
            KeyEvent::new(KeyCode::Char('s'), Modifiers::ALT)
        ),
        DispatchOutcome::Matched(ChatComposerAction::ScheduleMessage)
    );
}

#[test]
fn vim_preset_exposes_expected_bindings() {
    let mut km = ChatKeymap::from_preset(KeymapPreset::Vim);
    let chord = &mut km.common.chord;
    for (ev, expected) in [
        (alt(KeyCode::Char('k')), ChatGlobalAction::PrevChannel),
        (alt(KeyCode::Char('j')), ChatGlobalAction::NextChannel),
    ] {
        assert_eq!(
            chord.dispatch_key(&km.global, ev),
            DispatchOutcome::Matched(expected)
        );
    }
    for (ev, expected) in [
        (ctrl('u'), ChatMessagesAction::HalfPageUp),
        (ctrl('d'), ChatMessagesAction::HalfPageDown),
        (key(KeyCode::Char('{')), ChatMessagesAction::JumpTop),
        (key(KeyCode::Char('}')), ChatMessagesAction::JumpBottom),
        (key(KeyCode::Char('/')), ChatMessagesAction::SearchLocal),
        (key(KeyCode::Char('Y')), ChatMessagesAction::CopyCode),
        (key(KeyCode::Char('C')), ChatMessagesAction::ViewInfoCard),
    ] {
        assert_eq!(
            chord.dispatch_key(&km.messages, ev),
            DispatchOutcome::Matched(expected)
        );
    }
    assert_eq!(
        chord.dispatch_key(&km.sidebar, key(KeyCode::Char('/'))),
        DispatchOutcome::Matched(ChatSidebarAction::SearchLocal)
    );
}

#[test]
fn sidebar_category_actions_are_bound_across_all_presets() {
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.sidebar, key(KeyCode::Char('f'))),
            DispatchOutcome::Matched(ChatSidebarAction::Favorite)
        );
        assert_eq!(
            km.common.chord.dispatch_key(
                &km.sidebar,
                KeyEvent::new(KeyCode::Char('M'), Modifiers::SHIFT)
            ),
            DispatchOutcome::Matched(ChatSidebarAction::MoveChannel)
        );
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.sidebar, KeyEvent::new(KeyCode::Up, Modifiers::SHIFT)),
            DispatchOutcome::Matched(ChatSidebarAction::ReorderCategoryUp)
        );
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.sidebar, KeyEvent::new(KeyCode::Down, Modifiers::SHIFT)),
            DispatchOutcome::Matched(ChatSidebarAction::ReorderCategoryDown)
        );
    }

    let mut vim = ChatKeymap::from_preset(KeymapPreset::Vim);
    assert_eq!(
        vim.common.chord.dispatch_key(
            &vim.sidebar,
            KeyEvent::new(KeyCode::Char('K'), Modifiers::SHIFT)
        ),
        DispatchOutcome::Matched(ChatSidebarAction::ReorderCategoryUp)
    );
    assert_eq!(
        vim.common.chord.dispatch_key(
            &vim.sidebar,
            KeyEvent::new(KeyCode::Char('J'), Modifiers::SHIFT)
        ),
        DispatchOutcome::Matched(ChatSidebarAction::ReorderCategoryDown)
    );
}

#[test]
fn remind_action_is_bound_to_m_across_all_presets() {
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.messages, key(KeyCode::Char('m'))),
            DispatchOutcome::Matched(ChatMessagesAction::Remind)
        );
    }
}

#[test]
fn ack_actions_are_bound_across_all_presets() {
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.messages, key(KeyCode::Char('a'))),
            DispatchOutcome::Matched(ChatMessagesAction::AcknowledgePost)
        );
        assert_eq!(
            km.common.chord.dispatch_key(
                &km.messages,
                KeyEvent::new(KeyCode::Char('A'), Modifiers::SHIFT)
            ),
            DispatchOutcome::Matched(ChatMessagesAction::ViewAcknowledgements)
        );
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.composer, alt(KeyCode::Char('m'))),
            DispatchOutcome::Matched(ChatComposerAction::MessagePriority)
        );
    }
}

#[test]
fn toggle_transcript_action_is_bound_to_space_across_all_presets() {
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.messages, key(KeyCode::Char(' '))),
            DispatchOutcome::Matched(ChatMessagesAction::ToggleTranscript)
        );
        assert_eq!(
            km.messages
                .primary_key(ChatMessagesAction::ToggleTranscript)
                .as_deref(),
            Some("Space")
        );
    }
}

#[test]
fn vim_multi_key_chords_work_for_gg_gf_and_za() {
    let mut vim = ChatKeymap::from_preset(KeymapPreset::Vim);

    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.messages, key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert_eq!(vim.pending_prefix().as_deref(), Some("g"));
    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.messages, key(KeyCode::Char('g'))),
        DispatchOutcome::Matched(ChatMessagesAction::JumpTop)
    );
    assert_eq!(vim.pending_prefix(), None);

    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.messages, key(KeyCode::Char('g'))),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.messages, key(KeyCode::Char('f'))),
        DispatchOutcome::Matched(ChatMessagesAction::JumpPermalink)
    );

    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.sidebar, key(KeyCode::Char('z'))),
        DispatchOutcome::Pending("z".to_owned())
    );
    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.sidebar, key(KeyCode::Char('a'))),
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
        km.common
            .chord
            .dispatch_key(&km.sidebar, key(KeyCode::Char('w'))),
        DispatchOutcome::Matched(ChatSidebarAction::MoveUp)
    );
    assert_eq!(
        km.common
            .chord
            .dispatch_key(&km.messages, key(KeyCode::Char('w'))),
        DispatchOutcome::Matched(ChatMessagesAction::MoveUp)
    );
    // Layer 2 unbind of jump_top applies to messages, while Layer 3 re-binds sidebar.
    assert_eq!(km.messages.primary_key(ChatMessagesAction::JumpTop), None);
    assert_eq!(
        km.common
            .chord
            .dispatch_key(&km.sidebar, key(KeyCode::Home)),
        DispatchOutcome::Matched(ChatSidebarAction::JumpTop)
    );
    // Layer 2 unbind of clear_input propagates to chat.composer.
    assert_eq!(
        km.composer.primary_key(ChatComposerAction::ClearInput),
        None
    );
    // Layer 3 app-specific override and unbind.
    assert_eq!(
        km.common
            .chord
            .dispatch_key(&km.messages, key(KeyCode::Char('i'))),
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
    state.stream.buffer.posts = vec![p1.clone(), p2.clone()];
    state.stream.selected_post_id = Some(p2.id);
    state.focus = FocusPane::Messages;

    // Press `g` -> pending chord, selection preserved.
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    assert_eq!(state.stream.selected_post_id, Some(p2.id));

    // Press `Esc` -> cancels pending chord WITHOUT clearing selected_post_id.
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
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

    // Down + Enter applies Vim preset and emits SaveKeymap("vim").
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.keymap.preset, KeymapPreset::Vim);
    assert_eq!(state.keymap_name, "vim");
    assert!(effects.contains(&Effect::Session(SessionEffect::SaveKeymap(
        "vim".to_owned()
    ))));

    // `/keymap edit` and `/keymap update` on a built-in preset show error banners (no effect).
    state.replace_composer_text("/keymap edit");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::EditKeymap { .. })))
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(kerm_tui::BannerKind::Error)
    );

    state.replace_composer_text("/keymap update vim");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::UpdateKeymap { .. })))
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(kerm_tui::BannerKind::Error)
    );

    // `/keymap new ergo` emits CreateKeymap with base = Vim.
    // `/keymap new ergo` emits CreateKeymap with base = Vim.
    state.replace_composer_text("/keymap new ergo");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(
        effects.contains(&Effect::Session(SessionEffect::CreateKeymap {
            name: "ergo".to_owned(),
            base: KeymapPreset::Vim,
            source_overrides: None,
        }))
    );
}

#[test]
fn slash_keymap_edit_and_update_flow() {
    let mut state = AppState::new(ThemePreset::default());

    state.replace_composer_text("/keymap edit ergo");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(
        effects.contains(&Effect::Session(SessionEffect::EditKeymap {
            name: "ergo".to_owned(),
        }))
    );
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::KeymapFileResult(
            kerm_tui::KeymapFileOutcome::Opened(PathBuf::from("/tmp/kerm/keymaps/ergo.toml")),
        )),
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(kerm_tui::BannerKind::Info)
    );

    state.replace_composer_text("/keymap update ergo");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(
        effects.contains(&Effect::Session(SessionEffect::UpdateKeymap {
            name: "ergo".to_owned(),
        }))
    );
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::KeymapFileResult(
            kerm_tui::KeymapFileOutcome::Updated {
                name: "ergo".to_owned(),
                path: PathBuf::from("/tmp/kerm/keymaps/ergo.toml"),
                added_actions: vec!["chat.global.search".to_owned()],
                added_sections: Vec::new(),
            },
        )),
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text.contains("chat.global.search"))
    );
}

fn chat_keymap_file_outcome_cases(
    ergo_path: &std::path::Path,
    registry: &kerm_tui::KeymapRegistry,
) -> Vec<(
    &'static str,
    kerm_tui::KeymapFileOutcome,
    kerm_tui::BannerKind,
    bool,
)> {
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
    let many = (0..5).map(|i| format!("chat.global.a{i}")).collect();
    vec![
        ("created", created, K::Info, true),
        info("opened", O::Opened(p.clone())),
        info(
            "updated_list",
            upd(vec!["chat.global.search".into()], vec![]),
        ),
        info("updated_summary", upd(many, vec!["[chat.global]".into()])),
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
        "base = \"vim\"\n[chat.global]\nquick_switcher = \"Ctrl+G\"\n",
    )?;
    let registry = kerm_tui::KeymapRegistry::load_from_dir(tmp.path());

    let _locale = crate::i18n::TestLocaleGuard::set("en");
    for (label, outcome, expected_kind, expects_save) in
        chat_keymap_file_outcome_cases(&ergo_path, &registry)
    {
        let mut state = AppState::new(ThemePreset::default());
        let effects = reduce(
            &mut state,
            Action::Workspace(WorkspaceAction::KeymapFileResult(outcome)),
        );
        assert_eq!(
            state.banner.as_ref().map(|b| b.kind),
            Some(expected_kind),
            "{label}"
        );
        let text = state.banner.as_ref().map_or("", |b| b.text.as_str());
        assert!(!text.is_empty(), "{label}");
        assert!(
            !text.starts_with("cmd.keymap_") && !text.starts_with("keymap."),
            "untranslated key for {label}: {text}"
        );
        assert!(
            !text.contains("%{"),
            "unresolved placeholder for {label}: {text}"
        );
        let expected_effects = if expects_save {
            vec![Effect::Session(SessionEffect::SaveKeymap(
                "ergo".to_owned(),
            ))]
        } else {
            Vec::new()
        };
        assert_eq!(effects, expected_effects, "{label}");
    }
    Ok(())
}

#[test]
fn slash_keymap_reload_and_select_custom_flow() -> Result<(), std::io::Error> {
    let mut state = AppState::new(ThemePreset::default());

    state.replace_composer_text("/keymap reload");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(effects.contains(&Effect::Session(SessionEffect::ReloadKeymaps)));

    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    std::fs::write(
        dir.join("ergo.toml"),
        "base = \"vim\"\n[chat.global]\nquick_switcher = \"Ctrl+G\"\n",
    )?;
    let registry = kerm_tui::KeymapRegistry::load_from_dir(dir);
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::KeymapsReloaded(registry)),
    );
    state.replace_composer_text("/keymap ergo");
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(effects.contains(&Effect::Session(SessionEffect::SaveKeymap(
        "ergo".to_owned()
    ))));
    assert_eq!(state.keymap_name, "ergo");
    assert_eq!(
        state
            .keymap
            .global
            .primary_key(ChatGlobalAction::QuickSwitcher)
            .as_deref(),
        Some("Ctrl+G")
    );
    Ok(())
}

fn assert_table_eq<A: Copy + Eq + Ord + std::hash::Hash + std::fmt::Debug>(
    all: &[A],
    actual: &kerm_tui::Keymap<A>,
    expected: &kerm_tui::Keymap<A>,
) {
    for &a in all {
        assert_eq!(actual.toml_keys(a), expected.toml_keys(a));
    }
}

fn assert_all_chat_tables_match(actual: &ChatKeymap, expected: &ChatKeymap) {
    assert_table_eq(ChatGlobalAction::ALL, &actual.global, &expected.global);
    assert_table_eq(ChatSidebarAction::ALL, &actual.sidebar, &expected.sidebar);
    assert_table_eq(
        ChatMessagesAction::ALL,
        &actual.messages,
        &expected.messages,
    );
    assert_table_eq(
        super::ChatThreadsAction::ALL,
        &actual.threads,
        &expected.threads,
    );
    assert_table_eq(
        super::ChatDraftsAction::ALL,
        &actual.drafts,
        &expected.drafts,
    );
    assert_table_eq(
        ChatComposerAction::ALL,
        &actual.composer,
        &expected.composer,
    );
    assert_table_eq(
        super::ChatModalAction::ALL,
        &actual.modals,
        &expected.modals,
    );
    assert_table_eq(
        super::ChatPinnedAction::ALL,
        &actual.pinned,
        &expected.pinned,
    );
    assert_table_eq(
        super::ChatRemindersAction::ALL,
        &actual.reminders,
        &expected.reminders,
    );
    assert_table_eq(
        super::ChatChannelInfoAction::ALL,
        &actual.channel_info,
        &expected.channel_info,
    );
    assert_table_eq(
        super::ChatEditHistoryAction::ALL,
        &actual.edit_history,
        &expected.edit_history,
    );
}

#[test]
fn chat_keymap_scaffold_is_exhaustive_and_roundtrips_all_presets() {
    for &preset in KeymapPreset::ALL {
        let sections = ChatKeymap::scaffold_sections(preset);
        let scaffold = kerm_tui::render_keymap_scaffold("test-chat", preset, None, &sections);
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
        let expected = ChatKeymap::from_preset(preset);
        let actual = ChatKeymap::load(preset, &active_file);
        assert_all_chat_tables_match(&actual, &expected);
    }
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
        "vim",
        &state.keymap_registry,
    )));
    let _frame = terminal.draw(|frame| ui::draw(frame, &state))?;
    let picker_text = buffer_text(&terminal);
    assert!(picker_text.contains("Default") && picker_text.contains("Vim"));

    // Help modal renders dynamic keymap bindings at 80x24.
    state.apply_keymap(KeymapPreset::Default);
    state.open_overlay(Overlay::Help);
    let help_text = crate::test_helpers::render_full_help_modal(&mut state, 80, 24)?;
    assert!(
        help_text.contains("Ctrl+K"),
        "expected default Ctrl+K in /help modal:\n{help_text}"
    );
    assert!(
        help_text.contains("/keymap"),
        "expected /keymap command in /help modal:\n{help_text}"
    );
    Ok(())
}

#[test]
fn normalized_redraw_and_modal_actions_respect_keymap_overrides() {
    let mut state = AppState::new(ThemePreset::default());
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Function(5))));
    assert_eq!(effects, vec![Effect::Session(SessionEffect::Redraw)]);

    let effects = reduce(&mut state, Action::Key(ctrl('l')));
    assert_eq!(effects, vec![Effect::Session(SessionEffect::Redraw)]);

    state.reload_keymap(&KeymapFile::parse_toml(
        "[common.global]\nredraw = \"F6\"\n\
         [common.modal]\nconfirm_no = \"x\"\n\
         [chat.modals]\nclear_custom_status = \"c\"\nunsave_post = \"Ctrl+X\"\n",
    ));
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Function(5)))),
        Vec::new()
    );
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Function(6)))),
        vec![Effect::Session(SessionEffect::Redraw)]
    );

    state.open_overlay(Overlay::DeleteConfirm(crate::state::DeleteConfirmState {
        post_id: Uuid::from_u128(1),
        channel_id: Uuid::from_u128(2),
        preview: "hi".to_owned(),
    }));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('n'))));
    assert!(matches!(state.overlay, Overlay::DeleteConfirm(_)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('x'))));
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn common_global_multi_key_chord_dispatches_once_in_theme_picker_and_search() {
    let mut state = AppState::new(ThemePreset::default());
    state.reload_keymap(&KeymapFile::parse_toml(
        "[common.global]\nfocus_next = [\"g n\", \"g g\"]\n",
    ));

    // ThemePicker: pressing `g` once stays pending and does not move; second key completes.
    state.open_overlay(Overlay::ThemePicker(kerm_tui::ThemePickerState::open(
        "kerm",
        &state.theme_registry,
    )));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    assert!(matches!(&state.overlay, Overlay::ThemePicker(p) if p.selected == 0));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(&state.overlay, Overlay::ThemePicker(p) if p.selected == 1));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    assert!(matches!(&state.overlay, Overlay::ThemePicker(p) if p.selected == 1));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('n'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(&state.overlay, Overlay::ThemePicker(p) if p.selected == 2));

    // Search modal: `g` stays pending without typing into input; `n` switches tab.
    state.dismiss_overlay();
    let _ = reduce(&mut state, Action::Key(ctrl('f')));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.tab == crate::state::SearchTab::Search && m.query().is_empty()
    ));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('n'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.tab == crate::state::SearchTab::Files && m.query().is_empty()
    ));
}

#[test]
fn common_global_multi_key_chord_dispatches_once_in_onboarding() {
    let mut onboarding = AppState::onboarding(ThemePreset::default(), ".env".to_owned(), None);
    onboarding.reload_keymap(&KeymapFile::parse_toml(
        "[common.global]\nfocus_next = [\"g n\", \"g g\"]\n",
    ));
    let initial_focus = match &onboarding.screen {
        crate::state::Screen::Onboarding(o) => o.focus,
        crate::state::Screen::Chat => unreachable!("expected onboarding screen"),
    };
    let _ = reduce(&mut onboarding, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(onboarding.keymap.pending_prefix().as_deref(), Some("g"));
    assert!(matches!(
        &onboarding.screen,
        crate::state::Screen::Onboarding(o) if o.focus == initial_focus && o.token_input.is_empty()
    ));
    let _ = reduce(&mut onboarding, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(onboarding.keymap.pending_prefix(), None);
    assert!(matches!(
        &onboarding.screen,
        crate::state::Screen::Onboarding(o) if o.focus != initial_focus && o.token_input.is_empty()
    ));
}

#[test]
fn onboarding_respects_custom_common_composer_clear_input() {
    let mut onboarding = AppState::onboarding(ThemePreset::default(), ".env".to_owned(), None);
    onboarding.reload_keymap(&KeymapFile::parse_toml(
        "[common.composer]\nclear_input = [\"Ctrl+K\"]\n",
    ));
    if let crate::state::Screen::Onboarding(o) = &mut onboarding.screen {
        o.token_input = "secret-token".to_owned();
    }
    let _ = reduce(&mut onboarding, Action::Key(ctrl('k')));
    assert!(matches!(
        &onboarding.screen,
        crate::state::Screen::Onboarding(o) if o.token_input.is_empty()
    ));
}

fn sample_media_preview_state() -> crate::state::MediaPreviewState {
    crate::state::MediaPreviewState {
        request_id: 1,
        subdomain: kerm_chat_api::Subdomain::parse("acme").unwrap_or_else(|_| unreachable!()),
        gallery: Vec::new(),
        gallery_index: 0,
        title: "pic.png".to_owned(),
        subtitle: String::new(),
        content: crate::state::MediaPreviewContent::Loading,
        open_file: None,
        open_url: None,
        text_cache: crate::state::MediaPreviewTextCache::default(),
    }
}

fn sample_channel_notify_state() -> crate::state::ChannelNotifyState {
    crate::state::ChannelNotifyState {
        channel_id: Uuid::from_u128(4),
        channel_label: "general".to_owned(),
        props: kerm_chat_api::ChannelNotifyProps::default(),
        selected: 0,
        saving: false,
        error: None,
        muted_by_category: None,
    }
}

#[test]
fn custom_common_global_dismiss_closes_all_overlays_and_reverts_theme_preview() {
    let mut state = AppState::new(ThemePreset::default());
    state.reload_keymap(&KeymapFile::parse_toml(
        "[common.global]\ndismiss = \"Ctrl+G\"\n",
    ));

    let overlays = [
        Overlay::Help,
        Overlay::QuickSwitcher(crate::state::QuickSwitcherState::default()),
        Overlay::DeleteConfirm(crate::state::DeleteConfirmState {
            post_id: Uuid::from_u128(1),
            channel_id: Uuid::from_u128(2),
            preview: "bye".to_owned(),
        }),
        Overlay::MarkAllReadConfirm(crate::state::MarkAllReadConfirmState {
            channel_ids: vec![Uuid::from_u128(2)],
            include_threads: true,
        }),
        Overlay::MediaPreview(Box::new(sample_media_preview_state())),
        Overlay::NotifySettings(crate::state::NotifySettingsState::open(0)),
        Overlay::ChannelNotify(Box::new(sample_channel_notify_state())),
        Overlay::DmPicker(Box::new(crate::state::DmPickerState {
            request_id: 1,
            ..crate::state::DmPickerState::default()
        })),
        Overlay::ReactionPicker(crate::state::ReactionPickerState {
            post_id: Uuid::from_u128(3),
            query: String::new(),
            selected: 0,
        }),
    ];
    for overlay in overlays {
        state.open_overlay(overlay);
        assert_ne!(state.overlay, Overlay::None);
        let _ = reduce(&mut state, Action::Key(ctrl('g')));
        assert_eq!(state.overlay, Overlay::None);
    }

    // ThemePicker: move to preview a different theme, then Ctrl+G closes & reverts preview.
    let original_theme = state.theme_name.clone();
    let picker = kerm_tui::ThemePickerState::open(&original_theme, &state.theme_registry);
    state.open_overlay(Overlay::ThemePicker(picker));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    assert_ne!(state.theme_name, original_theme);
    let _ = reduce(&mut state, Action::Key(ctrl('g')));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_name, original_theme);
}

#[test]
fn search_modal_unsave_post_chord_holds_pending_without_typing_and_triggers_on_second_key() {
    let mut state = AppState::new(ThemePreset::default());
    state.reload_keymap(&KeymapFile::parse_toml(
        "[chat.modals]\nunsave_post = \"Ctrl+X d\"\n",
    ));
    state.me = Some(
        serde_json::from_value(json!({
            "id": Uuid::from_u128(99),
            "user_id": 42,
            "username": "alice",
            "email": "alice@acme.test",
        }))
        .unwrap_or_else(|err| unreachable!("valid CurrentUser fixture: {err}")),
    );
    state.servers = vec![
        serde_json::from_value(json!({
            "id": Uuid::from_u128(1),
            "name": "acme",
            "display_name": "Acme",
            "team_id": Uuid::from_u128(2),
        }))
        .unwrap_or_else(|err| unreachable!("valid Server fixture: {err}")),
    ];
    let ch_id = Uuid::from_u128(10);
    let post = make_post(20, ch_id, "saved note", 1_000);
    state.flagged_post_ids.insert(post.id);

    let mut modal = crate::state::SearchModalState::open_saved(&state.theme, &state.keymap.common);
    modal.saved_loaded = true;
    modal.saved_posts = vec![post.clone()];
    state.open_overlay(Overlay::Search(Box::new(modal)));

    // First key of chord (`Ctrl+X`): holds pending without typing or emitting effects.
    let effects = reduce(&mut state, Action::Key(ctrl('x')));
    assert_eq!(effects, Vec::new());
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("Ctrl+X"));
    assert!(state.flagged_post_ids.contains(&post.id));
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.query().is_empty()));

    // Pressing `Esc` while chord is pending cancels the chord without closing Search.
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert_eq!(effects, Vec::new());
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(&state.overlay, Overlay::Search(_)));

    // Re-enter chord (`Ctrl+X` then `d`): completes UnsavePost without typing `d`.
    let _ = reduce(&mut state, Action::Key(ctrl('x')));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("Ctrl+X"));
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('d'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.query().is_empty()));
    assert!(!state.flagged_post_ids.contains(&post.id));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(crate::action::PostEffect::SetPostFlagged(p))
            if p.post_id == post.id && !p.flagged
    )));
}

#[test]
fn direct_focus_and_contextual_composer_defaults_work_across_all_presets_without_conflicts() {
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        let mut km = ChatKeymap::from_preset(preset);

        for (digit, expected) in [
            ('1', ChatGlobalAction::FocusSidebar),
            ('2', ChatGlobalAction::FocusMessages),
            ('3', ChatGlobalAction::FocusComposer),
            ('4', ChatGlobalAction::FocusThreadMessages),
            ('5', ChatGlobalAction::FocusThreadComposer),
        ] {
            assert_eq!(
                km.common
                    .chord
                    .dispatch_key(&km.global, alt(KeyCode::Char(digit))),
                DispatchOutcome::Matched(expected),
                "preset {preset:?} Alt+{digit}"
            );
            assert_eq!(
                km.global.primary_key(expected).as_deref(),
                Some(format!("Alt+{digit}").as_str())
            );
        }
        let chord = &mut km.common.chord;
        assert_eq!(
            chord.dispatch_key(&km.sidebar, key(KeyCode::Char('n'))),
            DispatchOutcome::Matched(ChatSidebarAction::ChannelNotifications),
            "preset {preset:?} sidebar n"
        );
        assert_eq!(
            chord.dispatch_key(&km.global, ctrl('f')),
            DispatchOutcome::Matched(ChatGlobalAction::Search)
        );
        assert_eq!(
            chord.dispatch_key(&km.global, ctrl('t')),
            DispatchOutcome::Matched(ChatGlobalAction::OpenThreads)
        );
        assert_eq!(
            chord.dispatch_key(&km.sidebar, key(KeyCode::Char('i'))),
            DispatchOutcome::Matched(ChatSidebarAction::FocusComposer),
            "preset {preset:?} sidebar i"
        );
        assert_eq!(
            chord.dispatch_key(&km.messages, key(KeyCode::Char('i'))),
            DispatchOutcome::Matched(ChatMessagesAction::FocusComposer),
            "preset {preset:?} messages i"
        );
    }
}

#[test]
fn direct_focus_and_contextual_composer_support_keymap_toml_override_and_unbind() {
    let file = KeymapFile::parse_toml(
        r#"
[chat.global]
focus_sidebar = "Alt+s"
focus_thread_composer = []

[chat.sidebar]
focus_composer = []

[chat.messages]
focus_composer = "c"
"#,
    );
    let mut km = ChatKeymap::load(KeymapPreset::Default, &file);

    assert_eq!(
        km.common
            .chord
            .dispatch_key(&km.global, alt(KeyCode::Char('1'))),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        km.common
            .chord
            .dispatch_key(&km.global, alt(KeyCode::Char('s'))),
        DispatchOutcome::Matched(ChatGlobalAction::FocusSidebar)
    );
    assert_eq!(
        km.global.primary_key(ChatGlobalAction::FocusThreadComposer),
        None
    );
    assert_eq!(
        km.common
            .chord
            .dispatch_key(&km.sidebar, key(KeyCode::Char('i'))),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        km.common
            .chord
            .dispatch_key(&km.messages, key(KeyCode::Char('i'))),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        km.common
            .chord
            .dispatch_key(&km.messages, key(KeyCode::Char('c'))),
        DispatchOutcome::Matched(ChatMessagesAction::FocusComposer)
    );
}

#[test]
fn presets_bind_scroll_left_and_scroll_right_without_conflicting_with_pane_focus() {
    let shift = |code| KeyEvent::new(code, Modifiers::SHIFT);
    let mut default_km = ChatKeymap::from_preset(KeymapPreset::Default);
    for (ev, expected) in [
        (shift(KeyCode::Left), ChatMessagesAction::ScrollLeft),
        (shift(KeyCode::Right), ChatMessagesAction::ScrollRight),
        (key(KeyCode::Left), ChatMessagesAction::MoveLeft),
    ] {
        assert_eq!(
            default_km
                .common
                .chord
                .dispatch_key(&default_km.messages, ev),
            DispatchOutcome::Matched(expected)
        );
    }
    for ch in ['H', 'L'] {
        assert_eq!(
            default_km
                .common
                .chord
                .dispatch_key(&default_km.messages, key(KeyCode::Char(ch))),
            DispatchOutcome::Unmatched
        );
    }

    let mut vim_km = ChatKeymap::from_preset(KeymapPreset::Vim);
    assert_eq!(
        vim_km
            .messages
            .primary_key(ChatMessagesAction::ScrollLeft)
            .as_deref(),
        Some("H")
    );
    assert_eq!(
        vim_km
            .messages
            .primary_key(ChatMessagesAction::ScrollRight)
            .as_deref(),
        Some("L")
    );
    assert_eq!(
        vim_km
            .common
            .chord
            .dispatch_key(&vim_km.messages, shift(KeyCode::Left)),
        DispatchOutcome::Matched(ChatMessagesAction::ScrollLeft)
    );
}

#[test]
fn slice1_presets_bind_help_and_dm_picker_cleanly() {
    let ctrl_shift_k = KeyEvent::new(KeyCode::Char('K'), Modifiers::CONTROL | Modifiers::SHIFT);
    let q_keys = [
        key(KeyCode::Char('?')),
        KeyEvent::new(KeyCode::Char('?'), Modifiers::SHIFT),
    ];

    for (preset, help_key) in [
        (KeymapPreset::Default, "Ctrl+/"),
        (KeymapPreset::Vim, "Ctrl+/"),
    ] {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.global
                .primary_key(ChatGlobalAction::ToggleHelp)
                .as_deref(),
            Some(help_key)
        );
        assert_eq!(
            km.global
                .primary_key(ChatGlobalAction::OpenDmPicker)
                .as_deref(),
            Some("Ctrl+Shift+K")
        );
        for (ev, expected) in [
            (ctrl('/'), ChatGlobalAction::ToggleHelp),
            (key(KeyCode::Function(1)), ChatGlobalAction::ToggleHelp),
            (ctrl_shift_k, ChatGlobalAction::OpenDmPicker),
            (ctrl('k'), ChatGlobalAction::QuickSwitcher),
        ] {
            assert_eq!(
                km.common.chord.dispatch_key(&km.global, ev),
                DispatchOutcome::Matched(expected)
            );
        }
        for q in q_keys {
            assert_eq!(
                km.common.chord.dispatch_key(&km.sidebar, q),
                DispatchOutcome::Matched(ChatSidebarAction::OpenHelp)
            );
            assert_eq!(
                km.common.chord.dispatch_key(&km.messages, q),
                DispatchOutcome::Matched(ChatMessagesAction::OpenHelp)
            );
        }
    }
}

#[test]
fn slice1_presets_bind_unread_channel_navigation_cleanly() {
    let alt_shift = |code| KeyEvent::new(code, Modifiers::ALT | Modifiers::SHIFT);
    for (preset, prev_key) in [
        (KeymapPreset::Default, "Alt+Shift+↑"),
        (KeymapPreset::Vim, "Alt+Shift+K"),
    ] {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.global
                .primary_key(ChatGlobalAction::PrevUnreadChannel)
                .as_deref(),
            Some(prev_key)
        );
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.global, alt_shift(KeyCode::Up)),
            DispatchOutcome::Matched(ChatGlobalAction::PrevUnreadChannel)
        );
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.global, alt_shift(KeyCode::Down)),
            DispatchOutcome::Matched(ChatGlobalAction::NextUnreadChannel)
        );
    }
    let mut vim = ChatKeymap::from_preset(KeymapPreset::Vim);
    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.global, alt_shift(KeyCode::Char('K'))),
        DispatchOutcome::Matched(ChatGlobalAction::PrevUnreadChannel)
    );
    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.global, alt_shift(KeyCode::Char('J'))),
        DispatchOutcome::Matched(ChatGlobalAction::NextUnreadChannel)
    );
    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.global, alt(KeyCode::Char('k'))),
        DispatchOutcome::Matched(ChatGlobalAction::PrevChannel)
    );
    assert_eq!(
        vim.common
            .chord
            .dispatch_key(&vim.global, alt(KeyCode::Char('j'))),
        DispatchOutcome::Matched(ChatGlobalAction::NextChannel)
    );
}

#[test]
fn help_toggle_and_pane_question_mark_open_and_close_without_breaking_composers() {
    let mut state = AppState::new(ThemePreset::default());
    let ch_id = Uuid::from_u128(1);
    state.active_channel_id = Some(ch_id);
    state.open_thread(ch_id, make_post(10, ch_id, "root", 1000));
    state.focus = FocusPane::Composer;

    for toggle_key in [ctrl('/'), key(KeyCode::Function(1))] {
        let _ = reduce(&mut state, Action::Key(toggle_key));
        assert_eq!(state.overlay, Overlay::Help);
        let _ = reduce(&mut state, Action::Key(toggle_key));
        assert_eq!(state.overlay, Overlay::None);
    }

    for pane in [
        FocusPane::Sidebar,
        FocusPane::Messages,
        FocusPane::ThreadMessages,
        FocusPane::ThreadsList,
        FocusPane::DraftsList,
    ] {
        state.focus = pane;
        let _ = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char('?'), Modifiers::SHIFT)),
        );
        assert_eq!(state.overlay, Overlay::Help);
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('?'))));
        assert_eq!(state.overlay, Overlay::None);
    }

    state.focus = FocusPane::Composer;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('?'))));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.composer.lines().join("\n"), "?");

    state.focus = FocusPane::ThreadComposer;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('?'))));
    assert_eq!(state.overlay, Overlay::None);
    let thread_text = state
        .thread
        .as_deref()
        .map(|t| t.composer.lines().join("\n"));
    assert_eq!(thread_text.as_deref(), Some("?"));
}

fn seeded_acme_state() -> AppState {
    let mut state = AppState::new(ThemePreset::default());
    state.servers = vec![
        serde_json::from_value(json!({
            "id": Uuid::from_u128(500),
            "name": "acme",
            "display_name": "Acme",
        }))
        .unwrap_or_else(|err| unreachable!("valid server fixture: {err}")),
    ];
    state
}

#[test]
fn ctrl_shift_k_opens_dm_picker() {
    let mut state = seeded_acme_state();
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(
            KeyCode::Char('K'),
            Modifiers::CONTROL | Modifiers::SHIFT,
        )),
    );
    assert!(matches!(state.overlay, Overlay::DmPicker(_)));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(crate::action::QueryEffect::ListTeamUsers { .. })
    )));
}

fn seed_unread_channels(state: &mut AppState) -> (Uuid, Uuid, Uuid) {
    let make_ch = |id: u128, name: &str, total: u64| {
        let mut ch = make_channel(id, name);
        ch.total_msg_count = total;
        ch.total_msg_count_root = total;
        ch
    };
    let make_member = |cid: Uuid, count: u64, mentions: u64, muted: bool| {
        serde_json::from_value(json!({
            "channel_id": cid, "user_id": Uuid::from_u128(99),
            "msg_count": count, "msg_count_root": count,
            "mention_count": mentions, "mention_count_root": mentions,
            "notify_props": { "mark_unread": if muted { "mention" } else { "all" } }
        }))
        .unwrap_or_else(|err| unreachable!("valid member fixture: {err}"))
    };
    let (a, b, g) = (
        make_ch(1, "alpha", 5),
        make_ch(2, "beta", 10),
        make_ch(3, "gamma", 10),
    );
    state.channels = vec![a.clone(), b.clone(), g.clone()];
    state.members.insert(a.id, make_member(a.id, 5, 0, false));
    state.members.insert(b.id, make_member(b.id, 8, 0, false));
    state.members.insert(g.id, make_member(g.id, 8, 2, true));
    state.active_channel_id = Some(a.id);
    state.muted_visibility = crate::state::MutedVisibility::Collapsed;
    state.rebuild_sidebar();
    (a.id, b.id, g.id)
}

#[test]
fn alt_shift_arrows_jump_unread_channels_and_respect_hidden_muted() {
    let mut state = seeded_acme_state();
    let (_alpha, beta, gamma) = seed_unread_channels(&mut state);
    let down = KeyEvent::new(KeyCode::Down, Modifiers::ALT | Modifiers::SHIFT);
    let up = KeyEvent::new(KeyCode::Up, Modifiers::ALT | Modifiers::SHIFT);

    let _ = reduce(&mut state, Action::Key(down));
    assert_eq!(state.active_channel_id, Some(beta));
    let _ = reduce(&mut state, Action::Key(down));
    assert_eq!(state.active_channel_id, Some(gamma));
    let _ = reduce(&mut state, Action::Key(up));
    assert_eq!(state.active_channel_id, Some(beta));

    state.muted_visibility = crate::state::MutedVisibility::Hidden;
    state.rebuild_sidebar();
    let _ = reduce(&mut state, Action::Key(down));
    assert_eq!(state.active_channel_id, Some(beta));
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(kerm_tui::BannerKind::Info)
    );
    assert_eq!(
        state.banner.as_ref().map(|b| b.text.as_str()),
        Some(rust_i18n::t!("channel.no_unread").as_ref())
    );
}

#[test]
fn help_modal_renders_new_slice1_shortcuts_dynamically_at_80x24()
-> Result<(), std::convert::Infallible> {
    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;

    let mut state = AppState::new(ThemePreset::default());
    state.open_overlay(Overlay::Help);
    let _frame = terminal.draw(|frame| ui::draw(frame, &state))?;
    let default_text = buffer_text(&terminal);
    assert!(
        default_text.contains("Ctrl+Shift+K")
            && default_text.contains("Alt+Shift+↑/↓")
            && default_text.contains("Ctrl+/")
            && default_text.contains('?'),
        "expected default Slice 1 bindings in /help modal:\n{default_text}"
    );

    state.apply_keymap(KeymapPreset::Vim);
    let _frame = terminal.draw(|frame| ui::draw(frame, &state))?;
    let vim_text = buffer_text(&terminal);
    assert!(
        vim_text.contains("Alt+Shift+K/J") && vim_text.contains("Ctrl+Shift+K"),
        "expected vim Alt+Shift+K/J and Ctrl+Shift+K in /help modal:\n{vim_text}"
    );
    Ok(())
}

fn ctrl_shift_u() -> KeyEvent {
    KeyEvent::new(KeyCode::Char('U'), Modifiers::CONTROL | Modifiers::SHIFT)
}

#[test]
fn slice2_presets_bind_toggle_unread_filter_without_vim_collision() {
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.global
                .primary_key(ChatGlobalAction::ToggleUnreadFilter)
                .as_deref(),
            Some("Ctrl+Shift+U")
        );
        assert_eq!(
            km.common.chord.dispatch_key(&km.global, ctrl_shift_u()),
            DispatchOutcome::Matched(ChatGlobalAction::ToggleUnreadFilter)
        );
    }
    let mut vim = ChatKeymap::from_preset(KeymapPreset::Vim);
    assert_eq!(
        vim.common.chord.dispatch_key(&vim.global, ctrl('u')),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        vim.common.chord.dispatch_key(&vim.messages, ctrl('u')),
        DispatchOutcome::Matched(ChatMessagesAction::HalfPageUp)
    );
}

fn seed_filter_channels(state: &mut AppState) -> (Uuid, Uuid, Uuid, Uuid) {
    let make_ch = |id: u128, name: &str, total: u64| {
        let mut ch = make_channel(id, name);
        ch.total_msg_count = total;
        ch.total_msg_count_root = total;
        ch
    };
    let make_member = |cid: Uuid, count: u64, mentions: u64, muted: bool| {
        serde_json::from_value(json!({
            "channel_id": cid, "user_id": Uuid::from_u128(99),
            "msg_count": count, "msg_count_root": count,
            "mention_count": mentions, "mention_count_root": mentions,
            "notify_props": { "mark_unread": if muted { "mention" } else { "all" } }
        }))
        .unwrap_or_else(|err| unreachable!("valid member fixture: {err}"))
    };
    let (alpha, beta, gamma, delta) = (
        make_ch(1, "alpha", 5),
        make_ch(2, "beta", 10),
        make_ch(3, "gamma", 5),
        make_ch(4, "delta", 10),
    );
    state.channels = vec![alpha.clone(), beta.clone(), gamma.clone(), delta.clone()];
    // alpha: read (active), beta: unread, gamma: read (other), delta: muted + mention
    state
        .members
        .insert(alpha.id, make_member(alpha.id, 5, 0, false));
    state
        .members
        .insert(beta.id, make_member(beta.id, 8, 0, false));
    state
        .members
        .insert(gamma.id, make_member(gamma.id, 5, 0, false));
    state
        .members
        .insert(delta.id, make_member(delta.id, 8, 1, true));
    state.active_channel_id = Some(alpha.id);
    state.load_status = crate::state::LoadStatus::Ready;
    state.muted_visibility = crate::state::MutedVisibility::Expanded;
    state.rebuild_sidebar();
    (alpha.id, beta.id, gamma.id, delta.id)
}

fn visible_sidebar_channel_ids(state: &AppState) -> Vec<Uuid> {
    state
        .sidebar_rows
        .iter()
        .filter_map(|row| match row {
            crate::state::SidebarRow::Channel(entry) => Some(entry.channel.id),
            _ => None,
        })
        .collect()
}

fn empty_workspace_snapshot(
    servers: Vec<kerm_chat_api::models::server::Server>,
) -> Result<crate::action::WorkspaceSnapshot, serde_json::Error> {
    Ok(crate::action::WorkspaceSnapshot {
        servers,
        active_server_idx: 0,
        me: serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440010","user_id":10,"username":"me"}"#,
        )?,
        channels: Vec::new(),
        members: Vec::new(),
        categories: Vec::new(),
        category_order: Vec::new(),
        users: Vec::new(),
        statuses: std::collections::HashMap::new(),
        unread_threads_totals: kerm_chat_core::loader::UnreadThreadsTotals::default(),
        drafts: Vec::new(),
        scheduled_posts: Vec::new(),
        flagged_post_ids: std::collections::HashSet::new(),
        custom_emojis: Vec::new(),
        server_commands: Vec::new(),
        reminder_custom_date: true,
        sidebar_categories_limit: None,
        show_unread_section: false,
        hidden_conversations: kerm_chat_core::sidebar::HiddenConversations::default(),
        collapse_previews: false,
        max_post_size: kerm_chat_core::DEFAULT_MAX_POST_SIZE,
        has_image_proxy: false,
        active_conferences: Vec::new(),
    })
}

#[test]
fn ctrl_shift_u_toggles_unread_filter_anchors_active_channel_and_resets_on_workspace_switch()
-> Result<(), serde_json::Error> {
    let mut state = seeded_acme_state();
    let (alpha, beta, gamma, delta) = seed_filter_channels(&mut state);
    assert!(!state.sidebar_unread_only);
    assert_eq!(state.channel_entries.len(), 4);
    assert_eq!(
        visible_sidebar_channel_ids(&state),
        vec![alpha, beta, gamma, delta]
    );

    // Toggle unread-only ON: hides read `gamma`, keeps active `alpha`, unread `beta`, mentioned `delta`.
    let effects = reduce(&mut state, Action::Key(ctrl_shift_u()));
    assert_eq!(effects, Vec::new());
    assert!(state.sidebar_unread_only);
    assert_eq!(state.channel_entries.len(), 4);
    assert_eq!(
        visible_sidebar_channel_ids(&state),
        vec![alpha, beta, delta]
    );

    // Switching to read `gamma` via `/join gamma` anchors `gamma` in the filtered sidebar and drops `alpha`.
    state.focus = FocusPane::Composer;
    state.replace_composer_text("/join gamma");
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.active_channel_id, Some(gamma));
    assert_eq!(state.selected_channel_id(), Some(gamma));
    assert_eq!(
        visible_sidebar_channel_ids(&state),
        vec![beta, gamma, delta]
    );

    // Workspace switch resets `sidebar_unread_only` back to `false`.
    let snapshot = empty_workspace_snapshot(state.servers.clone())?;
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation,
            snapshot: Box::new(snapshot),
        }),
    );
    assert!(!state.sidebar_unread_only);

    // Toggling OFF restores all channels.
    let (alpha, beta, gamma, delta) = seed_filter_channels(&mut state);
    let _ = reduce(&mut state, Action::Key(ctrl_shift_u()));
    assert!(state.sidebar_unread_only);
    let _ = reduce(&mut state, Action::Key(ctrl_shift_u()));
    assert!(!state.sidebar_unread_only);
    assert_eq!(
        visible_sidebar_channel_ids(&state),
        vec![alpha, beta, gamma, delta]
    );
    Ok(())
}

#[test]
fn sidebar_mouse_click_hits_correct_row_with_unread_filter_chip()
-> Result<(), std::convert::Infallible> {
    use kerm_tui::event::{MouseButton, MouseEvent, MouseEventKind};

    let mut state = seeded_acme_state();
    let (_alpha, beta, _gamma, _delta) = seed_filter_channels(&mut state);
    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;

    let _frame = terminal.draw(|frame| ui::draw(frame, &state))?;
    let unfiltered_y = state.layout.get().sidebar_list.y;
    assert_eq!(unfiltered_y, 1);

    let _ = reduce(&mut state, Action::Key(ctrl_shift_u()));
    let _frame = terminal.draw(|frame| ui::draw(frame, &state))?;
    let regions = state.layout.get();
    assert_eq!(regions.sidebar_list.y, 2);

    // Clicking the filter chip row (y = 1) focuses sidebar without opening ThreadsView.
    let click = |column, row| {
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: Modifiers::NONE,
        })
    };
    let _ = reduce(&mut state, click(regions.sidebar.x + 2, 1));
    assert_eq!(state.focus, FocusPane::Sidebar);
    assert_eq!(state.main_view, crate::state::MainView::Channel);

    // Locate `beta` in `sidebar_rows` and click its exact rendered visual row.
    let beta_logical = state
        .sidebar_rows
        .iter()
        .position(|row| matches!(row, crate::state::SidebarRow::Channel(e) if e.channel.id == beta))
        .unwrap_or_else(|| unreachable!("beta must be visible in filtered sidebar"));
    let beta_visual = ui::sidebar_visual_index(&state.sidebar_rows, beta_logical);
    let beta_y = regions.sidebar_list.y + u16::try_from(beta_visual).unwrap_or(0);
    let _ = reduce(&mut state, click(regions.sidebar_list.x + 2, beta_y));
    assert_eq!(state.active_channel_id, Some(beta));
    Ok(())
}

#[test]
fn sidebar_unread_filter_chip_and_help_modal_render_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let mut state = seeded_acme_state();
    let _ = seed_filter_channels(&mut state);
    let _ = reduce(&mut state, Action::Key(ctrl_shift_u()));

    let _guard = crate::i18n::TestLocaleGuard::set("en");
    for (width, height) in [(80, 24), (120, 36)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height))?;
        let _frame = terminal.draw(|frame| ui::draw(frame, &state))?;
        let text = buffer_text(&terminal);
        assert!(
            text.contains("● Unread only"),
            "expected unread chip `● Unread only` at {width}x{height}:\n{text}"
        );
        assert!(
            text.contains("alpha") && text.contains("beta") && !text.contains("gamma"),
            "expected filtered sidebar rows at {width}x{height}:\n{text}"
        );
    }

    // `/help` modal shows `Ctrl+Shift+U` dynamically across all presets at 80x24.
    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
    state.open_overlay(Overlay::Help);
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        state.apply_keymap(preset);
        let _frame = terminal.draw(|frame| ui::draw(frame, &state))?;
        let text = buffer_text(&terminal);
        assert!(
            text.contains("Ctrl+Shift+U"),
            "expected Ctrl+Shift+U in /help for {preset:?}:\n{text}"
        );
    }
    Ok(())
}

#[test]
fn unread_filter_clamps_selection_to_zero_when_all_visible_channels_are_hidden() {
    let mut state = seeded_acme_state();
    let (alpha, beta, _gamma, delta) = seed_filter_channels(&mut state);
    // Mark `beta` read too so no non-muted channel is unread; activate muted `delta` with muted hidden.
    if let Some(member) = state.members.get_mut(&beta) {
        member.msg_count = 10;
        member.msg_count_root = 10;
    }
    state.muted_visibility = crate::state::MutedVisibility::Hidden;
    state.active_channel_id = Some(delta);
    state.rebuild_sidebar();
    state.select_channel_row_if_visible(alpha);
    assert!(state.selected_row >= 2);

    // Toggling unread-only shrinks `sidebar_rows` to `[ThreadsView, DraftsView]`; selection clamps to `0`.
    let _ = reduce(&mut state, Action::Key(ctrl_shift_u()));
    assert_eq!(state.sidebar_rows.len(), 2);
    assert_eq!(state.selected_row, 0);
    assert!(state.is_threads_view_selected());

    // Pressing Enter in the Sidebar activates `ThreadsView` instead of failing out-of-bounds.
    state.focus = FocusPane::Sidebar;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.main_view, crate::state::MainView::Threads);
}

#[test]
fn jumping_to_post_in_read_channel_reanchors_filtered_sidebar() {
    let mut state = seeded_acme_state();
    let (alpha, beta, gamma, delta) = seed_filter_channels(&mut state);
    let _ = reduce(&mut state, Action::Key(ctrl_shift_u()));
    assert!(state.sidebar_unread_only);
    assert_eq!(
        visible_sidebar_channel_ids(&state),
        vec![alpha, beta, delta]
    );

    // Jump to a post in read channel `gamma` via Saved modal confirm (`jump_to_post`).
    let post = make_post(77, gamma, "target in gamma", 2000);
    let mut search = crate::state::SearchModalState::open_saved(&state.theme, &state.keymap.common);
    search.saved_posts = vec![post];
    state.open_overlay(Overlay::Search(Box::new(search)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));

    assert_eq!(state.active_channel_id, Some(gamma));
    assert_eq!(state.selected_channel_id(), Some(gamma));
    assert_eq!(
        visible_sidebar_channel_ids(&state),
        vec![beta, gamma, delta]
    );
}

#[test]
fn mark_all_read_bound_to_alt_esc_without_colliding_with_dismiss() {
    let alt_esc = alt(KeyCode::Escape);
    let plain_esc = key(KeyCode::Escape);
    for &preset in KeymapPreset::ALL {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.common.chord.dispatch_key(&km.common.global, alt_esc),
            DispatchOutcome::Unmatched,
            "Alt+Esc must not collide with CommonGlobalAction::Dismiss in {preset:?}"
        );
        assert_eq!(
            km.common.chord.dispatch_key(&km.global, alt_esc),
            DispatchOutcome::Matched(ChatGlobalAction::MarkAllRead),
            "Alt+Esc must trigger MarkAllRead in {preset:?}"
        );
        assert_eq!(
            km.common.chord.dispatch_key(&km.common.global, plain_esc),
            DispatchOutcome::Matched(CommonGlobalAction::Dismiss),
            "plain Esc must still trigger Dismiss in {preset:?}"
        );
    }
}

#[test]
fn sidebar_category_crud_bindings_match_all_presets() {
    for (preset, rename_keys, delete_keys) in [
        (
            KeymapPreset::Default,
            &[KeyCode::Char('r')][..],
            &[KeyCode::Char('d'), KeyCode::Delete][..],
        ),
        (
            KeymapPreset::Vim,
            &[KeyCode::Char('r')][..],
            &[KeyCode::Char('d'), KeyCode::Delete][..],
        ),
    ] {
        let mut km = ChatKeymap::from_preset(preset);
        let chord = &mut km.common.chord;
        assert_eq!(
            chord.dispatch_key(&km.sidebar, key(KeyCode::Char('c'))),
            DispatchOutcome::Matched(ChatSidebarAction::CreateCategory)
        );
        for &code in rename_keys {
            assert_eq!(
                chord.dispatch_key(&km.sidebar, key(code)),
                DispatchOutcome::Matched(ChatSidebarAction::RenameCategory)
            );
        }
        for &code in delete_keys {
            assert_eq!(
                chord.dispatch_key(&km.sidebar, key(code)),
                DispatchOutcome::Matched(ChatSidebarAction::DeleteCategory)
            );
        }
        assert_eq!(
            chord.dispatch_key(&km.sidebar, key(KeyCode::Char('s'))),
            DispatchOutcome::Matched(ChatSidebarAction::SortCategory)
        );
        let shift_r = KeyEvent::new(KeyCode::Char('R'), Modifiers::SHIFT);
        assert_eq!(
            chord.dispatch_key(&km.sidebar, shift_r),
            DispatchOutcome::Matched(ChatSidebarAction::MarkCategoryRead)
        );
        assert_eq!(
            chord.dispatch_key(&km.sidebar, key(KeyCode::Char('u'))),
            DispatchOutcome::Matched(ChatSidebarAction::ToggleUnreadsSection)
        );
    }
}

#[test]
fn open_mentions_is_bound_to_ctrl_shift_m_across_all_presets() {
    let ctrl_shift_m = KeyEvent::new(KeyCode::Char('M'), Modifiers::CONTROL | Modifiers::SHIFT);
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.common.chord.dispatch_key(&km.global, ctrl_shift_m),
            DispatchOutcome::Matched(ChatGlobalAction::OpenMentions)
        );
        assert_eq!(
            km.global
                .primary_key(ChatGlobalAction::OpenMentions)
                .as_deref(),
            Some("Ctrl+Shift+M")
        );
    }
}

#[test]
fn edit_history_is_bound_to_shift_e_across_all_presets() {
    let shift_e = KeyEvent::new(KeyCode::Char('E'), Modifiers::SHIFT);
    for preset in [KeymapPreset::Default, KeymapPreset::Vim] {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.common.chord.dispatch_key(&km.messages, shift_e),
            DispatchOutcome::Matched(ChatMessagesAction::EditHistory)
        );
        assert_eq!(
            km.messages
                .primary_key(ChatMessagesAction::EditHistory)
                .as_deref(),
            Some("E")
        );
    }
}

#[test]
fn composer_markdown_format_actions_are_bound_across_all_presets() {
    use ChatComposerAction as A;
    use kerm_chat_core::composer_format::MarkdownFormatAction as Fmt;
    let ca = |ch| KeyEvent::new(KeyCode::Char(ch), Modifiers::CONTROL | Modifiers::ALT);
    let cs = |ch| KeyEvent::new(KeyCode::Char(ch), Modifiers::CONTROL | Modifiers::SHIFT);
    let sa = |ch| KeyEvent::new(KeyCode::Char(ch), Modifiers::SHIFT | Modifiers::ALT);

    let cases = [
        (A::FormatBold, "format_bold", ctrl('b'), Fmt::Bold),
        (A::FormatItalic, "format_italic", ctrl('i'), Fmt::Italic),
        (A::FormatLink, "format_link", ca('k'), Fmt::Link),
        (A::FormatCode, "format_code", ca('c'), Fmt::Code),
        (
            A::FormatStrikethrough,
            "format_strikethrough",
            cs('X'),
            Fmt::Strikethrough,
        ),
        (
            A::FormatOrderedList,
            "format_ordered_list",
            sa('7'),
            Fmt::OrderedList,
        ),
        (
            A::FormatUnorderedList,
            "format_unordered_list",
            sa('8'),
            Fmt::UnorderedList,
        ),
        (
            A::FormatBlockquote,
            "format_blockquote",
            sa('9'),
            Fmt::Blockquote,
        ),
    ];

    for (action, name, event, expected_fmt) in cases {
        assert_eq!(action.as_str(), name);
        assert_eq!(A::parse_name(name), Some(action));
        assert_eq!(action.markdown_format_action(), Some(expected_fmt));
        for &preset in KeymapPreset::ALL {
            let mut km = ChatKeymap::from_preset(preset);
            assert_eq!(
                km.common.chord.dispatch_key(&km.composer, event),
                DispatchOutcome::Matched(action)
            );
        }
    }
}

#[test]
fn lossless_alt_shift_formatting_and_focus_bindings_stay_distinct() {
    use ChatComposerAction as C;
    use ChatGlobalAction as G;
    let alt_shift = |ch| KeyEvent::new(KeyCode::Char(ch), Modifiers::ALT | Modifiers::SHIFT);

    let formatting = [
        (C::FormatOrderedList, '7', '7', "Alt+Shift+7"),
        (C::FormatUnorderedList, '8', '8', "Alt+Shift+8"),
        (C::FormatBlockquote, '9', '9', "Alt+Shift+9"),
    ];
    let focus = [
        (G::FocusSidebar, '1'),
        (G::FocusMessages, '2'),
        (G::FocusComposer, '3'),
        (G::FocusThreadMessages, '4'),
        (G::FocusThreadComposer, '5'),
    ];

    for &preset in KeymapPreset::ALL {
        let mut km = ChatKeymap::from_preset(preset);
        for (action, shifted_ch, plain_ch, label) in formatting {
            assert_eq!(
                km.common
                    .chord
                    .dispatch_key(&km.composer, alt_shift(shifted_ch)),
                DispatchOutcome::Matched(action)
            );
            assert_eq!(
                km.common
                    .chord
                    .dispatch_key(&km.composer, alt(KeyCode::Char(plain_ch))),
                DispatchOutcome::Unmatched
            );
            assert_eq!(km.composer.primary_key(action).as_deref(), Some(label));
            assert_eq!(km.composer.toml_keys(action), vec![label.to_owned()]);
        }
        for (action, digit) in focus {
            assert_eq!(
                km.common
                    .chord
                    .dispatch_key(&km.global, alt(KeyCode::Char(digit))),
                DispatchOutcome::Matched(action)
            );
            assert_eq!(
                km.common.chord.dispatch_key(&km.global, alt_shift(digit)),
                DispatchOutcome::Unmatched
            );
        }
    }
}

#[test]
fn custom_ctrl_shift_digit_override_stays_distinct_from_ctrl_digit() {
    let file = KeymapFile::parse_toml(
        "[chat.global]\nquick_switcher = \"Ctrl+Shift+1\"\nsearch = \"Ctrl+1\"\n",
    );
    let mut km = ChatKeymap::load(KeymapPreset::Default, &file);

    let ctrl_shift_1 = KeyEvent::new(KeyCode::Char('1'), Modifiers::CONTROL | Modifiers::SHIFT);
    assert_eq!(
        km.common.chord.dispatch_key(&km.global, ctrl_shift_1),
        DispatchOutcome::Matched(ChatGlobalAction::QuickSwitcher)
    );
    assert_eq!(
        km.common.chord.dispatch_key(&km.global, ctrl('1')),
        DispatchOutcome::Matched(ChatGlobalAction::Search)
    );
    assert_eq!(
        km.global
            .primary_key(ChatGlobalAction::QuickSwitcher)
            .as_deref(),
        Some("Ctrl+Shift+1")
    );
    assert_eq!(
        km.global.toml_keys(ChatGlobalAction::QuickSwitcher),
        vec!["Ctrl+Shift+1".to_owned()]
    );
    assert_eq!(
        km.global.primary_key(ChatGlobalAction::Search).as_deref(),
        Some("Ctrl+1")
    );
}

#[test]
fn kchat_aligned_shortcuts_and_messages_delete_work_across_all_presets() {
    let ctrl_shift_l = KeyEvent::new(KeyCode::Char('L'), Modifiers::CONTROL | Modifiers::SHIFT);
    let ctrl_shift_x = KeyEvent::new(KeyCode::Char('X'), Modifiers::CONTROL | Modifiers::SHIFT);
    let alt_shift_s = KeyEvent::new(KeyCode::Char('S'), Modifiers::ALT | Modifiers::SHIFT);
    let alt_s = alt(KeyCode::Char('s'));

    for &preset in KeymapPreset::ALL {
        let mut km = ChatKeymap::from_preset(preset);
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.global, alt(KeyCode::Char('3'))),
            DispatchOutcome::Matched(ChatGlobalAction::FocusComposer)
        );
        assert_eq!(
            km.common.chord.dispatch_key(&km.global, ctrl_shift_l),
            DispatchOutcome::Matched(ChatGlobalAction::FocusComposer)
        );
        assert_eq!(
            km.common.chord.dispatch_key(&km.composer, ctrl_shift_x),
            DispatchOutcome::Matched(ChatComposerAction::FormatStrikethrough)
        );
        assert_eq!(
            km.composer
                .primary_key(ChatComposerAction::ScheduleMessage)
                .as_deref(),
            Some("Alt+Shift+S")
        );
        assert_eq!(
            km.common.chord.dispatch_key(&km.composer, alt_shift_s),
            DispatchOutcome::Matched(ChatComposerAction::ScheduleMessage)
        );
        assert_eq!(
            km.common.chord.dispatch_key(&km.composer, alt_s),
            DispatchOutcome::Matched(ChatComposerAction::ScheduleMessage)
        );
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.messages, key(KeyCode::Char('d'))),
            DispatchOutcome::Matched(ChatMessagesAction::Delete)
        );
        assert_eq!(
            km.common
                .chord
                .dispatch_key(&km.messages, key(KeyCode::Delete)),
            DispatchOutcome::Matched(ChatMessagesAction::Delete)
        );
    }
}

#[test]
fn threads_and_drafts_keymaps_inherit_common_nav_and_support_overrides() {
    use super::{ChatDraftsAction, ChatThreadsAction};

    let file = KeymapFile::parse_toml(
        "[common.nav]\nmove_down = \"w\"\n\
         [chat.threads]\ntoggle_read = \"x\"\nopen_help = \"F2\"\n\
         [chat.drafts]\nsend_now = \"x\"\nopen_help = \"F3\"\n",
    );
    let mut custom = ChatKeymap::load(KeymapPreset::Default, &file);
    assert_eq!(
        custom
            .common
            .chord
            .dispatch_key(&custom.threads, key(KeyCode::Char('w'))),
        DispatchOutcome::Matched(ChatThreadsAction::MoveDown)
    );
    assert_eq!(
        custom
            .common
            .chord
            .dispatch_key(&custom.drafts, key(KeyCode::Char('w'))),
        DispatchOutcome::Matched(ChatDraftsAction::MoveDown)
    );
    assert_eq!(
        custom
            .common
            .chord
            .dispatch_key(&custom.threads, key(KeyCode::Char('x'))),
        DispatchOutcome::Matched(ChatThreadsAction::ToggleRead)
    );
    assert_eq!(
        custom
            .common
            .chord
            .dispatch_key(&custom.drafts, key(KeyCode::Char('x'))),
        DispatchOutcome::Matched(ChatDraftsAction::SendNow)
    );
    assert_eq!(
        custom.dispatch_help_toggle(key(KeyCode::Function(2))),
        Some(true)
    );
    assert_eq!(
        custom.dispatch_help_toggle(key(KeyCode::Function(3))),
        Some(true)
    );
}

#[test]
fn threads_and_drafts_vim_search_local_opens_search_overlay() {
    use super::{ChatDraftsAction, ChatThreadsAction};

    let mut default_km = ChatKeymap::from_preset(KeymapPreset::Default);
    assert_eq!(
        default_km
            .common
            .chord
            .dispatch_key(&default_km.threads, key(KeyCode::Char('/'))),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        default_km
            .common
            .chord
            .dispatch_key(&default_km.drafts, key(KeyCode::Char('/'))),
        DispatchOutcome::Unmatched
    );
    assert_eq!(
        default_km
            .common
            .chord
            .dispatch_key(&default_km.drafts, key(KeyCode::Delete)),
        DispatchOutcome::Matched(ChatDraftsAction::Delete)
    );

    let mut vim_km = ChatKeymap::from_preset(KeymapPreset::Vim);
    assert_eq!(
        vim_km
            .common
            .chord
            .dispatch_key(&vim_km.threads, key(KeyCode::Char('/'))),
        DispatchOutcome::Matched(ChatThreadsAction::SearchLocal)
    );
    assert_eq!(
        vim_km
            .common
            .chord
            .dispatch_key(&vim_km.drafts, key(KeyCode::Char('/'))),
        DispatchOutcome::Matched(ChatDraftsAction::SearchLocal)
    );

    let mut state = AppState::new(ThemePreset::default());
    state.apply_keymap(KeymapPreset::Vim);
    state.main_view = crate::state::MainView::Threads;
    state.focus = FocusPane::ThreadsList;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('/'))));
    assert!(matches!(state.overlay, Overlay::Search(_)));

    state.dismiss_overlay();
    state.main_view = crate::state::MainView::Drafts;
    state.focus = FocusPane::DraftsList;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('/'))));
    assert!(matches!(state.overlay, Overlay::Search(_)));
}

#[test]
fn threads_and_drafts_help_bars_and_headers_reflect_custom_overrides_and_unbinds()
-> Result<(), std::convert::Infallible> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::default());
    state.reload_keymap(&KeymapFile::parse_toml(
        "[chat.threads]\nmark_all_read = \"M\"\nunfollow = []\n\
         [chat.drafts]\nmove_left = \"[\"\nmove_right = \"]\"\ndelete = []\n",
    ));
    let mut terminal = Terminal::new(TestBackend::new(120, 24))?;

    state.main_view = crate::state::MainView::Threads;
    state.focus = FocusPane::ThreadsList;
    state.threads_view.inbox.unread_threads_count = 2;
    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    let threads_text = buffer_text(&terminal);
    assert!(
        threads_text.contains("M Mark all"),
        "expected rebound mark_all_read in Threads header/help bar:\n{threads_text}"
    );
    assert!(
        !threads_text.contains("Unfollow"),
        "expected unbound unfollow omitted from Threads help bar:\n{threads_text}"
    );

    state.main_view = crate::state::MainView::Drafts;
    state.focus = FocusPane::DraftsList;
    state.drafts_view.tab = crate::state::DraftsTab::Drafts;
    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    let drafts_text = buffer_text(&terminal);
    assert!(
        drafts_text.contains("[/] Tab"),
        "expected rebound tab keys in Drafts header/help bar:\n{drafts_text}"
    );
    assert!(
        !drafts_text.contains("Delete"),
        "expected unbound delete omitted from Drafts help bar:\n{drafts_text}"
    );
    Ok(())
}

#[test]
fn priority_and_channel_notify_respect_common_modal_and_nav_overrides() {
    let mut state = AppState::new(ThemePreset::default());
    state.reload_keymap(&KeymapFile::parse_toml(
        "[common.modal]\ntoggle = \"x\"\n\
         [common.nav]\nmove_down = \"w\"\ncancel = \"z\"\n",
    ));

    state.open_overlay(Overlay::PriorityPicker(
        crate::state::PriorityPickerState::open(
            kerm_chat_core::messages::ComposerPriority::default(),
        ),
    ));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('w'))));
    assert!(matches!(&state.overlay, Overlay::PriorityPicker(m) if m.selected == 1));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(' '))));
    assert!(matches!(
        &state.overlay,
        Overlay::PriorityPicker(m) if m.draft.is_standard()
    ));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('x'))));
    assert!(matches!(
        &state.overlay,
        Overlay::PriorityPicker(m) if !m.draft.is_standard()
    ));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('z'))));
    assert_eq!(state.overlay, Overlay::None);

    state.open_overlay(Overlay::ChannelNotify(Box::new(
        crate::state::ChannelNotifyState {
            channel_id: Uuid::from_u128(1),
            channel_label: "#general".to_owned(),
            props: kerm_chat_api::ChannelNotifyProps::default(),
            selected: 0,
            saving: false,
            error: None,
            muted_by_category: None,
        },
    )));
    let before_props = match &state.overlay {
        Overlay::ChannelNotify(m) => m.props,
        _ => unreachable!(),
    };
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(' '))));
    assert!(matches!(&state.overlay, Overlay::ChannelNotify(m) if m.props == before_props));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('x'))));
    assert!(matches!(&state.overlay, Overlay::ChannelNotify(m) if m.props != before_props));
}

#[test]
fn remind_picker_and_forward_modal_respect_common_nav_and_composer_overrides() {
    let mut state = AppState::new(ThemePreset::default());
    state.reload_keymap(&KeymapFile::parse_toml(
        "[common.nav]\nmove_down = \"w\"\ncancel = \"z\"\n\
         [common.composer]\nsend = \"Ctrl+Enter\"\nnewline = \"Ctrl+O\"\n",
    ));

    let modal = crate::state::RemindPickerState::open(
        Uuid::from_u128(10),
        "alice: hi".to_owned(),
        true,
        &state.theme,
    );
    state.open_overlay(Overlay::RemindPicker(Box::new(modal)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('w'))));
    assert!(matches!(&state.overlay, Overlay::RemindPicker(m) if m.selected_preset == 1));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('z'))));
    assert_eq!(state.overlay, Overlay::None);

    let mut fwd = crate::state::ForwardPostModalState::open(
        (Uuid::from_u128(10), 1),
        (
            kerm_chat_core::forward::ForwardPrivacy::Public,
            "https://acme.kchat.infomaniak.com/acme/pl/10".to_owned(),
        ),
        crate::state::ForwardPostPreview {
            author_name: "alice".to_owned(),
            author_kind: kerm_chat_core::messages::AuthorKind::User,
            timestamp: 1_000,
            source_channel_label: "#general".to_owned(),
            preview_summary: "hi".to_owned(),
        },
        &state.theme,
    );
    fwd.toggle_focus(&state.theme);
    state.open_overlay(Overlay::ForwardPost(Box::new(fwd)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    let _ = reduce(&mut state, Action::Key(ctrl('o')));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('b'))));
    let comment_text = match &state.overlay {
        Overlay::ForwardPost(m) => m.comment_text(),
        other => unreachable!("expected ForwardPost overlay, got {other:?}"),
    };
    assert_eq!(comment_text, "a\nb");
    // Plain Enter must not submit when `[common.composer] send` is overridden to Ctrl+Enter.
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(&state.overlay, Overlay::ForwardPost(m) if !m.submitting));
}

#[test]
fn forward_modal_comment_respects_custom_cancel_without_hardcoded_escape() {
    let mut state = AppState::new(ThemePreset::default());
    state.reload_keymap(&KeymapFile::parse_toml(
        "[common.global]\ndismiss = []\n[common.nav]\ncancel = \"Ctrl+Q\"\n",
    ));
    let mut fwd = crate::state::ForwardPostModalState::open(
        (Uuid::from_u128(10), 1),
        (
            kerm_chat_core::forward::ForwardPrivacy::Public,
            "https://acme.kchat.infomaniak.com/acme/pl/10".to_owned(),
        ),
        crate::state::ForwardPostPreview {
            author_name: "alice".to_owned(),
            author_kind: kerm_chat_core::messages::AuthorKind::User,
            timestamp: 1_000,
            source_channel_label: "#general".to_owned(),
            preview_summary: "hi".to_owned(),
        },
        &state.theme,
    );
    fwd.toggle_focus(&state.theme);
    state.open_overlay(Overlay::ForwardPost(Box::new(fwd)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert!(matches!(state.overlay, Overlay::ForwardPost(_)));
    let _ = reduce(&mut state, Action::Key(ctrl('q')));
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn schedule_modal_respects_custom_nav_and_pending_chords_without_hardcoded_enter() {
    let mut state = AppState::new(ThemePreset::default());
    state.reload_keymap(&KeymapFile::parse_toml(
        "[common.global]\ndismiss = []\n\
         [common.nav]\ncancel = \"Ctrl+Q\"\nconfirm = \"Ctrl+Enter\"\n\
         jump_bottom = \"G\"\njump_top = \"g g\"\n",
    ));
    let presets = vec![
        kerm_chat_core::scheduled::SchedulePreset {
            kind: kerm_chat_core::scheduled::SchedulePresetKind::In30Minutes,
            scheduled_at_ms: 1_800_000_000_000,
        },
        kerm_chat_core::scheduled::SchedulePreset {
            kind: kerm_chat_core::scheduled::SchedulePresetKind::TomorrowMorning,
            scheduled_at_ms: 1_800_010_000_000,
        },
    ];
    state.open_overlay(Overlay::ScheduleModal(Box::new(
        crate::state::ScheduleModalState::with_presets(
            crate::state::ScheduleModalMode::Create {
                channel_id: Uuid::from_u128(1),
                root_id: None,
                message: "Ship v0.2".to_owned(),
                attachments: Vec::new(),
                priority: None,
                source: crate::state::ScheduleSource::ChannelComposer,
            },
            presets,
        ),
    )));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('G'))));
    assert!(matches!(&state.overlay, Overlay::ScheduleModal(m) if m.selected_preset == 1));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert!(matches!(&state.overlay, Overlay::ScheduleModal(m) if m.selected_preset == 0));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(matches!(state.overlay, Overlay::ScheduleModal(_)));
    let _ = reduce(&mut state, Action::Key(ctrl('q')));
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn priority_picker_footer_and_draft_delete_failed_badge_reflect_custom_keymaps()
-> Result<(), std::convert::Infallible> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::default());
    state.reload_keymap(&KeymapFile::parse_toml(
        "[common.modal]\ntoggle = \"x\"\n[chat.drafts]\ndelete = \"X\"\n",
    ));
    let mut terminal = Terminal::new(TestBackend::new(100, 24))?;

    state.open_overlay(Overlay::PriorityPicker(
        crate::state::PriorityPickerState::open(
            kerm_chat_core::messages::ComposerPriority::default(),
        ),
    ));
    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    let picker_text = buffer_text(&terminal);
    assert!(
        picker_text.contains("x Select"),
        "expected rebound toggle key in PriorityPicker footer:\n{picker_text}"
    );
    assert!(
        !picker_text.contains("Space Select"),
        "unexpected hardcoded Space in PriorityPicker footer:\n{picker_text}"
    );

    state.dismiss_overlay();
    let ch_id = Uuid::from_u128(1);
    state.channels = vec![make_channel(1, "general")];
    state
        .drafts
        .restore_failed_delete(crate::state::DraftEntry {
            channel_id: ch_id,
            root_id: None,
            message: "unsent".to_owned(),
            priority: None,
            update_at: 1,
            delete_failed: true,
        });
    state.main_view = crate::state::MainView::Drafts;
    state.focus = FocusPane::DraftsList;
    state.drafts_view.tab = crate::state::DraftsTab::Drafts;
    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    let drafts_text = buffer_text(&terminal);
    assert!(
        drafts_text.contains("press X to retry"),
        "expected rebound delete key in delete_failed_badge:\n{drafts_text}"
    );
    Ok(())
}

#[test]
fn two_pane_modals_reset_pending_chord_on_tab_focus_switch() {
    let mut state = AppState::new(ThemePreset::default());
    state.apply_keymap(KeymapPreset::Vim);

    // RemindPicker: `g` starts pending chord, `Tab` clears it, `Esc` dismisses modal.
    let remind = crate::state::RemindPickerState::open(
        Uuid::from_u128(10),
        "alice: hi".to_owned(),
        true,
        &state.theme,
    );
    state.open_overlay(Overlay::RemindPicker(Box::new(remind)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    assert_eq!(state.keymap.pending_prefix(), None);
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert_eq!(state.overlay, Overlay::None);

    // ScheduleModal: `g` starts pending chord, `Tab` clears it, `Esc` dismisses modal.
    let presets = vec![kerm_chat_core::scheduled::SchedulePreset {
        kind: kerm_chat_core::scheduled::SchedulePresetKind::In30Minutes,
        scheduled_at_ms: 1_800_000_000_000,
    }];
    state.open_overlay(Overlay::ScheduleModal(Box::new(
        crate::state::ScheduleModalState::with_presets(
            crate::state::ScheduleModalMode::Create {
                channel_id: Uuid::from_u128(1),
                root_id: None,
                message: "Ship".to_owned(),
                attachments: Vec::new(),
                priority: None,
                source: crate::state::ScheduleSource::ChannelComposer,
            },
            presets,
        ),
    )));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    assert_eq!(state.keymap.pending_prefix(), None);
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn aborted_vim_g_chord_does_not_leak_in_media_preview_or_status_picker() {
    let mut state = AppState::new(ThemePreset::default());
    state.apply_keymap(KeymapPreset::Vim);

    // MediaPreview: `g` then `v` (PreviewMedia close) or `y` (Copy) aborts cleanly.
    let sub = kerm_chat_api::Subdomain::parse("acme").unwrap_or_else(|_| unreachable!());
    state.open_overlay(Overlay::MediaPreview(Box::new(
        crate::state::MediaPreviewState {
            request_id: 1,
            subdomain: sub,
            gallery: Vec::new(),
            gallery_index: 0,
            title: "notes.txt".to_owned(),
            subtitle: String::new(),
            content: crate::state::MediaPreviewContent::Text {
                raw: "hello".to_owned(),
                scroll: 0,
                scroll_x: 0,
                is_markdown: false,
                truncated: false,
            },
            open_file: None,
            open_url: None,
            text_cache: crate::state::MediaPreviewTextCache::default(),
        },
    )));
    for trailing in ['v', 'y'] {
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
        assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
        assert_eq!(
            reduce(&mut state, Action::Key(key(KeyCode::Char(trailing)))),
            Vec::new()
        );
        assert_eq!(state.keymap.pending_prefix(), None);
        assert!(matches!(state.overlay, Overlay::MediaPreview(_)));
    }

    // StatusPicker: `g` then `c` (ClearCustomStatus) aborts without clearing custom status.
    state.my_custom_status = Some(kerm_chat_api::models::user::CustomStatus {
        emoji: "rocket".to_owned(),
        text: "shipping".to_owned(),
    });
    state.open_overlay(Overlay::StatusPicker(crate::state::StatusPickerState {
        selected: 0,
    }));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Char('c')))),
        Vec::new()
    );
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(state.overlay, Overlay::StatusPicker(_)));
}

#[test]
fn aborted_vim_g_chord_in_schedule_sidebar_move_and_focus_lost() {
    let mut state = AppState::new(ThemePreset::default());
    state.apply_keymap(KeymapPreset::Vim);

    // ScheduleModal: `g` then `2` aborts without switching to CustomInput or inserting '2'.
    let presets = vec![kerm_chat_core::scheduled::SchedulePreset {
        kind: kerm_chat_core::scheduled::SchedulePresetKind::In30Minutes,
        scheduled_at_ms: 1_800_000_000_000,
    }];
    let mode = crate::state::ScheduleModalMode::Create {
        channel_id: Uuid::from_u128(1),
        root_id: None,
        message: "Ship".to_owned(),
        attachments: Vec::new(),
        priority: None,
        source: crate::state::ScheduleSource::ChannelComposer,
    };
    state.open_overlay(Overlay::ScheduleModal(Box::new(
        crate::state::ScheduleModalState::with_presets(mode, presets),
    )));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('2'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(
        &state.overlay,
        Overlay::ScheduleModal(m)
            if m.focus == crate::state::ScheduleModalFocus::Presets && m.custom_input.is_empty()
    ));
    state.dismiss_overlay();

    // SidebarMove: `g` then `q` aborts without cancelling sidebar move mode.
    let mk_cat = |id: &str| kerm_chat_api::models::channel::ChannelCategory {
        id: id.to_owned(),
        user_id: None,
        team_id: None,
        kind: "custom".to_owned(),
        display_name: id.to_owned(),
        channel_ids: Vec::new(),
        muted: false,
        collapsed: false,
        sorting: kerm_chat_api::CategorySorting::Manual,
    };
    let cats = vec![mk_cat("cat-a"), mk_cat("cat-b")];
    let order = vec!["cat-a".to_owned(), "cat-b".to_owned()];
    state.focus = FocusPane::Sidebar;
    state.sidebar_move =
        kerm_chat_core::sidebar::SidebarMoveSession::start_category("cat-a", &cats, &order, None);
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('q'))));
    assert!(state.sidebar_move.is_some() && state.keymap.pending_prefix().is_none());

    // FocusChanged(false) clears pending chord state.
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    let _ = reduce(&mut state, Action::FocusChanged(false));
    assert_eq!(state.keymap.pending_prefix(), None);
}

#[test]
fn search_modal_vim_ctrl_u_clears_entire_input_from_mid_line() {
    let mut state = AppState::new(ThemePreset::default());
    state.apply_keymap(KeymapPreset::Vim);
    let mut modal = crate::state::SearchModalState::open_search(
        "hello world",
        &state.theme,
        &state.keymap.common,
    );
    // Move cursor to mid-line so a line-kill-to-start would leave `"world"` behind,
    // whereas `[chat.composer]` `ClearInput` clears the entire query.
    modal.input.move_cursor(ratatui_textarea::CursorMove::Head);
    for _ in 0..5 {
        modal
            .input
            .move_cursor(ratatui_textarea::CursorMove::Forward);
    }
    state.open_overlay(Overlay::Search(Box::new(modal)));

    let _ = reduce(&mut state, Action::Key(ctrl('u')));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.query().is_empty()
    ));
}

#[test]
fn unrelated_global_chord_prefix_does_not_hijack_help_or_channel_info_nav() {
    let file = KeymapFile::parse_toml(
        "[chat.global]\nquick_switcher = \"j k\"\n\
         toggle_help = \"Ctrl+X h\"\ntoggle_channel_info = \"Ctrl+X i\"\n",
    );
    let mut state = AppState::new(ThemePreset::default());
    state.keymap = ChatKeymap::load(KeymapPreset::Vim, &file);

    // /help: `j` scrolls down immediately (not hijacked by `quick_switcher = "j k"`).
    state.open_overlay(Overlay::Help);
    state.layout.get_mut().overlay_max_scroll = 10;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('j'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert_eq!(state.help_scroll, 1);

    // /help: `toggle_help = "Ctrl+X h"` still toggles closed.
    let _ = reduce(&mut state, Action::Key(ctrl('x')));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("Ctrl+X"));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('h'))));
    assert_eq!(state.overlay, Overlay::None);

    // ChannelInfo: `j` moves selection immediately; `toggle_channel_info = "Ctrl+X i"` closes.
    state.open_overlay(Overlay::ChannelInfo(Box::new(
        crate::state::ChannelInfoModalState::open(
            Uuid::from_u128(1),
            kerm_chat_core::channel_info::ChannelInfoTab::Info,
        ),
    )));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('j'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    let _ = reduce(&mut state, Action::Key(ctrl('x')));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("Ctrl+X"));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('i'))));
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn saved_tab_unrelated_modal_chord_does_not_hijack_clear_input() {
    let file = KeymapFile::parse_toml("[chat.modals]\nclear_custom_status = \"Ctrl+U c\"\n");
    let mut state = AppState::new(ThemePreset::default());
    state.keymap = ChatKeymap::load(KeymapPreset::Vim, &file);

    let mut modal = crate::state::SearchModalState::open_saved(&state.theme, &state.keymap.common);
    modal.input.insert_str("filter");
    state.open_overlay(Overlay::Search(Box::new(modal)));

    let _ = reduce(&mut state, Action::Key(ctrl('u')));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.query().is_empty()
    ));
}

#[test]
fn slice6_modal_tables_have_zero_conflict_evictions_across_presets() {
    use kerm_tui::CommonModalAction;

    use super::{
        ChatChannelInfoAction, ChatEditHistoryAction, ChatModalAction, ChatPinnedAction,
        ChatRemindersAction,
    };

    for &preset in KeymapPreset::ALL {
        let km = ChatKeymap::from_preset(preset);
        for &a in CommonModalAction::ALL {
            assert!(
                !km.common.modal.toml_keys(a).is_empty(),
                "evicted common.modal.{a:?} in {preset:?}"
            );
        }
        for &a in ChatModalAction::ALL {
            assert!(
                !km.modals.toml_keys(a).is_empty(),
                "evicted chat.modals.{a:?} in {preset:?}"
            );
        }
        assert!(
            !km.pinned.toml_keys(ChatPinnedAction::Unpin).is_empty(),
            "evicted chat.pinned.Unpin in {preset:?}"
        );
        assert_eq!(
            km.pinned.toml_keys(ChatPinnedAction::Jump).is_empty(),
            preset == KeymapPreset::Vim
        );
        for &a in ChatRemindersAction::ALL {
            assert!(
                !km.reminders.toml_keys(a).is_empty(),
                "evicted chat.reminders.{a:?} in {preset:?}"
            );
        }
        for &a in ChatChannelInfoAction::ALL {
            assert!(
                !km.channel_info.toml_keys(a).is_empty(),
                "evicted chat.channel_info.{a:?} in {preset:?}"
            );
        }
        for &a in ChatEditHistoryAction::ALL {
            assert!(
                !km.edit_history.toml_keys(a).is_empty(),
                "evicted chat.edit_history.{a:?} in {preset:?}"
            );
        }
    }
}

#[test]
fn slice6_custom_overrides_drive_browse_modal() {
    let mut state = AppState::new(ThemePreset::default());
    state.reload_keymap(&KeymapFile::parse_toml(
        "[common.modal]\nfilter_prev = \"F7\"\nfilter_next = \"F8\"\n\
         [chat.modals]\ntoggle_hide_joined = \"F9\"\n",
    ));
    state.open_overlay(Overlay::BrowseChannels(Box::new(
        crate::state::BrowseChannelsModalState {
            query: String::new(),
            filter: kerm_chat_core::channel_lifecycle::BrowseChannelFilter::All,
            hide_joined: false,
            channels: Vec::new(),
            loading: false,
            error: None,
            selected: 0,
            search_gen: 0,
        },
    )));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Function(8))));
    assert!(matches!(
        &state.overlay,
        Overlay::BrowseChannels(m)
            if m.filter == kerm_chat_core::channel_lifecycle::BrowseChannelFilter::Public
    ));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Function(7))));
    assert!(matches!(
        &state.overlay,
        Overlay::BrowseChannels(m)
            if m.filter == kerm_chat_core::channel_lifecycle::BrowseChannelFilter::All
    ));
    let _ = reduce(&mut state, Action::Key(ctrl('h')));
    assert!(matches!(&state.overlay, Overlay::BrowseChannels(m) if !m.hide_joined));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Function(9))));
    assert!(matches!(&state.overlay, Overlay::BrowseChannels(m) if m.hide_joined));
}

#[test]
fn slice6_custom_overrides_drive_search_modal() {
    let mut state = AppState::new(ThemePreset::default());
    state.reload_keymap(&KeymapFile::parse_toml(
        "[common.modal]\nfilter_next = \"F8\"\ntab_2 = \"F2\"\ntab_4 = \"F4\"\n",
    ));
    let modal = crate::state::SearchModalState::open_search("", &state.theme, &state.keymap.common);
    state.open_overlay(Overlay::Search(Box::new(modal)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Function(2))));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.tab == crate::state::SearchTab::Files
    ));
    let before_filter = match &state.overlay {
        Overlay::Search(m) => m.file_search.filter,
        _ => unreachable!(),
    };
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Function(8))));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.file_search.filter != before_filter
    ));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Function(4))));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.tab == crate::state::SearchTab::Saved
    ));
}

#[test]
fn slice6_custom_overrides_drive_channel_info_modal() {
    let mut state = AppState::new(ThemePreset::default());
    state.reload_keymap(&KeymapFile::parse_toml(
        "[common.modal]\ntab_2 = \"F2\"\n\
         [chat.channel_info]\nmembers_filter = \"f\"\n",
    ));
    state.open_overlay(Overlay::ChannelInfo(Box::new(
        crate::state::ChannelInfoModalState::open(
            Uuid::from_u128(1),
            kerm_chat_core::channel_info::ChannelInfoTab::Info,
        ),
    )));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Function(2))));
    assert!(matches!(
        &state.overlay,
        Overlay::ChannelInfo(m)
            if m.active_tab == kerm_chat_core::channel_info::ChannelInfoTab::Members
    ));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('/'))));
    assert!(matches!(&state.overlay, Overlay::ChannelInfo(m) if !m.filter_focused));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('f'))));
    assert!(matches!(&state.overlay, Overlay::ChannelInfo(m) if m.filter_focused));
}

#[test]
fn slice6_custom_overrides_drive_edit_history_pinned_and_reminders() {
    let mut state = AppState::new(ThemePreset::default());
    let ch_id = Uuid::from_u128(1);
    let post = make_post(10, ch_id, "body", 1_000);
    state.active_channel_id = Some(ch_id);
    state.stream.buffer.posts = vec![post.clone()];
    state.reload_keymap(&KeymapFile::parse_toml(
        "[chat.edit_history]\ntoggle_diff = \"t\"\n\
         [chat.pinned]\njump = \"z\"\n\
         [chat.reminders]\nopen = \"z\"\n",
    ));

    let mut eh = crate::state::EditHistoryModalState::loading(1, post.id, ch_id);
    eh.loading = false;
    let initial_mode = eh.preview_mode;
    state.open_overlay(Overlay::EditHistory(Box::new(eh)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('d'))));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if m.preview_mode == initial_mode));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('t'))));
    assert!(matches!(&state.overlay, Overlay::EditHistory(m) if m.preview_mode != initial_mode));

    let mut pinned = crate::state::PinnedModalState::loading(ch_id, "#general".into(), 1);
    pinned.loading = false;
    pinned.posts = vec![post.clone()];
    state.open_overlay(Overlay::PinnedPosts(Box::new(pinned)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert!(matches!(state.overlay, Overlay::PinnedPosts(_)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('z'))));
    assert_eq!(state.overlay, Overlay::None);

    let mut rem = crate::state::RemindersModalState::loading();
    rem.loading = false;
    rem.entries = vec![kerm_chat_core::reminders::ReminderEntry {
        id: Uuid::from_u128(50),
        post_id: post.id,
        planned_at_ms: Some(9_000),
        planned_at_raw: "2026-01-01T00:00:00Z".to_owned(),
        post: Some(post),
    }];
    state.open_overlay(Overlay::RemindersModal(Box::new(rem)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('o'))));
    assert!(matches!(state.overlay, Overlay::RemindersModal(_)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('z'))));
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn slice6_custom_overrides_drive_ack_and_dm_picker() {
    let mut state = AppState::new(ThemePreset::default());
    let ch_id = Uuid::from_u128(1);
    let post = make_post(10, ch_id, "body", 1_000);
    state.active_channel_id = Some(ch_id);
    state.stream.buffer.posts = vec![post.clone()];
    state.reload_keymap(&KeymapFile::parse_toml(
        "[common.global]\nfocus_next = \"F6\"\n[chat.modals]\nack_toggle = \"z\"\n",
    ));

    state.me = Some(
        serde_json::from_value(json!({ "id": Uuid::from_u128(7), "user_id": 7, "username": "me" }))
            .unwrap_or_else(|e| unreachable!("{e}")),
    );
    state.banner = None;
    state.open_overlay(Overlay::AckDetails(crate::state::AckDetailsModalState {
        post_id: post.id,
        selected: 0,
    }));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('a'))));
    assert!(state.banner.is_none());
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('z'))));
    assert!(state.banner.is_some());

    let peer: kerm_chat_api::models::user::User = serde_json::from_value(
        json!({ "id": Uuid::from_u128(88), "user_id": 88, "username": "alice" }),
    )
    .unwrap_or_else(|e| unreachable!("{e}"));
    state.users.insert(peer.id, peer.clone());
    state.open_overlay(Overlay::DmPicker(Box::new(crate::state::DmPickerState {
        query: String::new(),
        results: vec![peer],
        group_results: Vec::new(),
        selected: 0,
        loading: false,
        group_loading: false,
        request_id: 1,
        pending_message: None,
        selected_peers: Vec::new(),
        limit_notice: None,
    })));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    assert!(matches!(&state.overlay, Overlay::DmPicker(p) if p.selected_peers.is_empty()));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Function(6))));
    assert!(matches!(&state.overlay, Overlay::DmPicker(p) if p.selected_peers.len() == 1));
}

#[test]
fn slice6_vim_gg_chord_works_in_pinned_and_does_not_hijack_channel_info() {
    let mut state = AppState::new(ThemePreset::default());
    state.apply_keymap(KeymapPreset::Vim);
    let ch = make_channel(1, "general");
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);

    // PinnedPosts under Vim: `g` starts `g g` chord without closing modal; second `g` jumps to top.
    let mut pinned = crate::state::PinnedModalState::loading(ch_id, "#general".into(), 1);
    pinned.loading = false;
    pinned.posts = vec![
        make_post(10, ch_id, "first", 1_000),
        make_post(11, ch_id, "second", 2_000),
    ];
    pinned.selected = 1;
    state.open_overlay(Overlay::PinnedPosts(Box::new(pinned)));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.selected == 1));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    assert!(matches!(&state.overlay, Overlay::PinnedPosts(m) if m.selected == 0));

    // ChannelInfo under Vim: `JumpTop` (`g g`) is filtered out, so `g` does not enter pending
    // state and `j` immediately advances selection.
    state.open_overlay(Overlay::ChannelInfo(Box::new(
        crate::state::ChannelInfoModalState::open(
            ch_id,
            kerm_chat_core::channel_info::ChannelInfoTab::Info,
        ),
    )));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('g'))));
    assert_eq!(state.keymap.pending_prefix(), None);
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('j'))));
    assert!(matches!(&state.overlay, Overlay::ChannelInfo(m) if m.info_selected == 1));
}
