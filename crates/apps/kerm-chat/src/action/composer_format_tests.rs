//! Reducer tests for Markdown formatting shortcuts in main and thread composers.

use kerm_chat_api::models::{
    channel::Channel,
    post::Post,
    user::{CurrentUser, User},
};
use kerm_tui::{
    ComposerStyle, KeymapFile, KeymapPreset, ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers},
};
use serde_json::json;
use uuid::Uuid;

use super::{Action, reduce};
use crate::state::{AppState, FocusPane};

type TestResult = Result<(), Box<dyn std::error::Error>>;
type Pos = (usize, usize);
type SelRange = Option<(Pos, Pos)>;
type ShortcutCase = ((KeyCode, Modifiers), &'static str, Pos);

fn press(state: &mut AppState, code: KeyCode, modifiers: Modifiers) {
    let _ = reduce(state, Action::Key(KeyEvent::new(code, modifiers)));
}

fn ctrl(ch: char) -> (KeyCode, Modifiers) {
    (KeyCode::Char(ch), Modifiers::CONTROL)
}

fn ctrl_alt(ch: char) -> (KeyCode, Modifiers) {
    (KeyCode::Char(ch), Modifiers::CONTROL | Modifiers::ALT)
}

fn shift_alt(ch: char) -> (KeyCode, Modifiers) {
    (KeyCode::Char(ch), Modifiers::SHIFT | Modifiers::ALT)
}

fn make_state_with_channel() -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::default());
    let me_id = Uuid::from_u128(10);
    let ch_id = Uuid::from_u128(100);
    state.me = Some(serde_json::from_value::<CurrentUser>(json!({
        "id": me_id,
        "user_id": 1,
        "username": "me",
        "email": "me@example.com",
    }))?);
    let channel: Channel = serde_json::from_value(json!({
        "id": ch_id,
        "name": "general",
        "display_name": "General",
        "type": "O",
    }))?;
    state.channels = vec![channel];
    state.active_channel_id = Some(ch_id);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    Ok((state, me_id, ch_id))
}

fn open_test_thread(
    state: &mut AppState,
    ch_id: Uuid,
    me_id: Uuid,
) -> Result<(), serde_json::Error> {
    let root: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(200),
        "channel_id": ch_id,
        "user_id": me_id,
        "message": "root post",
        "create_at": 1_000_u64,
    }))?;
    let _ = state.open_thread(ch_id, root);
    state.focus = FocusPane::ThreadComposer;
    state.sync_composer_focus();
    Ok(())
}

fn set_main_buffer(state: &mut AppState, text: &str, cursor: Pos, selection: SelRange) {
    let placeholder = state.composer_placeholder();
    let style = ComposerStyle::new(&state.theme, &placeholder, state.is_composer_focused());
    kerm_tui::replace_composer_text_with_cursor_and_selection(
        &mut state.composer,
        style,
        text,
        cursor,
        selection,
    );
}

fn set_thread_buffer(state: &mut AppState, text: &str, cursor: Pos, selection: SelRange) {
    let placeholder = state.thread_composer_placeholder();
    let focused = state.is_thread_composer_focused();
    let theme = &state.theme;
    if let Some(thread) = state.thread.as_deref_mut() {
        let style = ComposerStyle::new(theme, &placeholder, focused);
        kerm_tui::replace_composer_text_with_cursor_and_selection(
            &mut thread.composer,
            style,
            text,
            cursor,
            selection,
        );
    }
}

#[test]
fn main_composer_dispatches_all_formatting_shortcuts_without_selection() -> TestResult {
    let (mut state, _, _) = make_state_with_channel()?;

    let cases: &[ShortcutCase] = &[
        (ctrl('b'), "****", (0, 2)),
        (ctrl('i'), "**", (0, 1)),
        (ctrl_alt('k'), "[](url)", (0, 1)),
        (ctrl_alt('c'), "``", (0, 1)),
        (
            (KeyCode::Char('X'), Modifiers::CONTROL | Modifiers::SHIFT),
            "~~~~",
            (0, 2),
        ),
        (shift_alt('7'), "1. ", (0, 3)),
        (shift_alt('8'), "- ", (0, 2)),
        (shift_alt('9'), "> ", (0, 2)),
    ];

    for &((code, mods), expected_text, expected_cursor) in cases {
        set_main_buffer(&mut state, "", (0, 0), None);
        press(&mut state, code, mods);
        assert_eq!(state.composer.lines().join("\n"), expected_text);
        assert_eq!(state.composer.cursor(), expected_cursor);
        assert_eq!(state.composer.selection_range(), None);
    }
    Ok(())
}

#[test]
fn main_composer_dispatches_inline_formatting_with_selection() -> TestResult {
    let (mut state, _, _) = make_state_with_channel()?;

    // Bold wraps selection and keeps inner text selected.
    set_main_buffer(&mut state, "hello world", (0, 11), Some(((0, 6), (0, 11))));
    press(&mut state, KeyCode::Char('b'), Modifiers::CONTROL);
    assert_eq!(state.composer.lines().join("\n"), "hello **world**");
    assert_eq!(state.composer.cursor(), (0, 13));
    assert_eq!(state.composer.selection_range(), Some(((0, 8), (0, 13))));

    // Pressing Ctrl+B again toggles bold back off.
    press(&mut state, KeyCode::Char('b'), Modifiers::CONTROL);
    assert_eq!(state.composer.lines().join("\n"), "hello world");
    assert_eq!(state.composer.cursor(), (0, 11));
    assert_eq!(state.composer.selection_range(), Some(((0, 6), (0, 11))));

    // Link wraps non-URL selection and selects "url".
    set_main_buffer(&mut state, "docs", (0, 4), Some(((0, 0), (0, 4))));
    press(
        &mut state,
        KeyCode::Char('k'),
        Modifiers::CONTROL | Modifiers::ALT,
    );
    assert_eq!(state.composer.lines().join("\n"), "[docs](url)");
    assert_eq!(state.composer.cursor(), (0, 10));
    assert_eq!(state.composer.selection_range(), Some(((0, 7), (0, 10))));

    // Strikethrough wraps selected word.
    set_main_buffer(&mut state, "old", (0, 3), Some(((0, 0), (0, 3))));
    press(
        &mut state,
        KeyCode::Char('X'),
        Modifiers::CONTROL | Modifiers::SHIFT,
    );
    assert_eq!(state.composer.lines().join("\n"), "~~old~~");
    assert_eq!(state.composer.selection_range(), Some(((0, 2), (0, 5))));
    Ok(())
}

#[test]
fn main_composer_dispatches_block_and_list_formatting_with_selection() -> TestResult {
    let (mut state, _, _) = make_state_with_channel()?;

    // Multi-line code selection wraps in a fenced block.
    set_main_buffer(
        &mut state,
        "let a = 1;\nlet b = 2;",
        (1, 10),
        Some(((0, 0), (1, 10))),
    );
    press(
        &mut state,
        KeyCode::Char('c'),
        Modifiers::CONTROL | Modifiers::ALT,
    );
    assert_eq!(
        state.composer.lines().join("\n"),
        "```\nlet a = 1;\nlet b = 2;\n```"
    );

    // Ordered list across 2 selected lines.
    set_main_buffer(&mut state, "one\ntwo", (1, 3), Some(((0, 0), (1, 3))));
    press(
        &mut state,
        KeyCode::Char('7'),
        Modifiers::SHIFT | Modifiers::ALT,
    );
    assert_eq!(state.composer.lines().join("\n"), "1. one\n2. two");

    // Unordered list replaces single line prefix.
    set_main_buffer(&mut state, "item", (0, 4), Some(((0, 0), (0, 4))));
    press(
        &mut state,
        KeyCode::Char('8'),
        Modifiers::SHIFT | Modifiers::ALT,
    );
    assert_eq!(state.composer.lines().join("\n"), "- item");

    // Blockquote prefixes selected line.
    set_main_buffer(&mut state, "quote", (0, 5), Some(((0, 0), (0, 5))));
    press(
        &mut state,
        KeyCode::Char('9'),
        Modifiers::SHIFT | Modifiers::ALT,
    );
    assert_eq!(state.composer.lines().join("\n"), "> quote");
    Ok(())
}

#[test]
fn thread_composer_formats_and_ctrl_b_in_vim_preset_formats_instead_of_paging() -> TestResult {
    let (mut state, me_id, ch_id) = make_state_with_channel()?;
    state.apply_keymap(KeymapPreset::Vim);
    open_test_thread(&mut state, ch_id, me_id)?;

    set_thread_buffer(&mut state, "reply", (0, 5), Some(((0, 0), (0, 5))));
    press(&mut state, KeyCode::Char('b'), Modifiers::CONTROL);
    let thread = state.thread.as_deref().ok_or("thread should be open")?;
    assert_eq!(thread.composer.lines().join("\n"), "**reply**");
    assert_eq!(thread.composer.cursor(), (0, 7));
    assert_eq!(thread.composer.selection_range(), Some(((0, 2), (0, 7))));
    assert_eq!(thread.stream.scroll_from_bottom.get(), 0);

    // Also verify another shortcut (italic) in thread composer.
    set_thread_buffer(&mut state, "note", (0, 4), Some(((0, 0), (0, 4))));
    press(&mut state, KeyCode::Char('i'), Modifiers::CONTROL);
    let thread = state.thread.as_deref().ok_or("thread should be open")?;
    assert_eq!(thread.composer.lines().join("\n"), "*note*");
    Ok(())
}

#[test]
fn channel_preview_and_deactivated_dm_do_not_mutate_composer_on_format() -> TestResult {
    let (mut state, me_id, ch_id) = make_state_with_channel()?;

    // Channel preview mode guards main composer.
    state.preview_channel = Some(serde_json::from_value(json!({
        "id": Uuid::from_u128(300),
        "name": "preview",
        "display_name": "Preview",
        "type": "O",
    }))?);
    set_main_buffer(&mut state, "untouched", (0, 9), Some(((0, 0), (0, 9))));
    press(&mut state, KeyCode::Char('b'), Modifiers::CONTROL);
    assert_eq!(state.composer.lines().join("\n"), "untouched");
    state.preview_channel = None;

    // Deactivated DM guards both main and thread composers.
    let peer_id = Uuid::from_u128(20);
    let dm_id = Uuid::from_u128(400);
    state.channels.push(serde_json::from_value(json!({
        "id": dm_id,
        "name": format!("{me_id}__{peer_id}"),
        "display_name": "",
        "type": "D",
    }))?);
    state.insert_users([User {
        id: peer_id,
        user_id: Some(2),
        username: "departed".to_owned(),
        first_name: None,
        last_name: None,
        nickname: None,
        is_bot: false,
        delete_at: 1_700_000_000_000,
        public_picture_url: None,
    }]);
    state.active_channel_id = Some(dm_id);
    set_main_buffer(&mut state, "readonly", (0, 8), Some(((0, 0), (0, 8))));
    press(&mut state, KeyCode::Char('b'), Modifiers::CONTROL);
    assert_eq!(state.composer.lines().join("\n"), "readonly");

    open_test_thread(&mut state, dm_id, me_id)?;
    set_thread_buffer(
        &mut state,
        "readonly thread",
        (0, 8),
        Some(((0, 0), (0, 8))),
    );
    press(&mut state, KeyCode::Char('b'), Modifiers::CONTROL);
    let thread = state.thread.as_deref().ok_or("thread should be open")?;
    assert_eq!(thread.composer.lines().join("\n"), "readonly thread");

    // Suppress unused variable warning for ch_id.
    assert_ne!(ch_id, dm_id);
    Ok(())
}

#[test]
fn custom_keymap_override_rebinds_format_bold_cleanly() -> TestResult {
    let (mut state, _, _) = make_state_with_channel()?;
    state.reload_keymap(&KeymapFile::parse_toml(
        "[chat.composer]\nformat_bold = \"Alt+b\"\n",
    ));

    set_main_buffer(&mut state, "word", (0, 4), Some(((0, 0), (0, 4))));
    // Old default Ctrl+B no longer formats.
    press(&mut state, KeyCode::Char('b'), Modifiers::CONTROL);
    assert_eq!(state.composer.lines().join("\n"), "word");

    // Rebound Alt+b formats as bold.
    set_main_buffer(&mut state, "word", (0, 4), Some(((0, 0), (0, 4))));
    press(&mut state, KeyCode::Char('b'), Modifiers::ALT);
    assert_eq!(state.composer.lines().join("\n"), "**word**");
    assert_eq!(state.composer.selection_range(), Some(((0, 2), (0, 6))));
    Ok(())
}

#[test]
fn toggle_markdown_preview_works_in_main_and_thread_and_esc_closes_without_clearing_text()
-> TestResult {
    let (mut state, me_id, ch_id) = make_state_with_channel()?;
    set_main_buffer(&mut state, "**draft**", (0, 9), None);

    // Ctrl+Alt+P opens and closes main composer preview.
    assert!(!state.composer_preview);
    press(
        &mut state,
        KeyCode::Char('p'),
        Modifiers::CONTROL | Modifiers::ALT,
    );
    assert!(state.composer_preview);
    press(
        &mut state,
        KeyCode::Char('p'),
        Modifiers::CONTROL | Modifiers::ALT,
    );
    assert!(!state.composer_preview);

    // Re-open preview, then Esc closes preview while preserving draft text.
    press(
        &mut state,
        KeyCode::Char('p'),
        Modifiers::CONTROL | Modifiers::ALT,
    );
    assert!(state.composer_preview);
    press(&mut state, KeyCode::Escape, Modifiers::NONE);
    assert!(!state.composer_preview);
    assert_eq!(state.composer.lines().join("\n"), "**draft**");

    // Second Esc clears the draft text as before.
    press(&mut state, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(state.composer.lines().join("\n"), "");

    // Thread composer preview toggles independently and Esc preserves thread draft text.
    open_test_thread(&mut state, ch_id, me_id)?;
    set_thread_buffer(&mut state, "*reply*", (0, 7), None);
    press(
        &mut state,
        KeyCode::Char('p'),
        Modifiers::CONTROL | Modifiers::ALT,
    );
    assert!(state.thread.as_deref().is_some_and(|t| t.composer_preview));
    assert!(!state.composer_preview);

    press(&mut state, KeyCode::Escape, Modifiers::NONE);
    let thread = state.thread.as_deref().ok_or("thread should stay open")?;
    assert!(!thread.composer_preview);
    assert_eq!(thread.composer.lines().join("\n"), "*reply*");
    Ok(())
}

#[test]
fn channel_switch_resets_preview_and_readonly_guards_block_toggling() -> TestResult {
    let (mut state, me_id, _ch_id) = make_state_with_channel()?;
    let (p_code, p_mods) = ctrl_alt('p');

    state.composer_preview = true;
    state.reset_active_channel_state();
    assert!(!state.composer_preview);

    state.preview_channel = Some(serde_json::from_value(json!({
        "id": Uuid::from_u128(301),
        "name": "preview",
        "display_name": "Preview",
        "type": "O",
    }))?);
    press(&mut state, p_code, p_mods);
    assert!(!state.composer_preview);
    state.preview_channel = None;

    let (peer_id, dm_id) = (Uuid::from_u128(21), Uuid::from_u128(401));
    state.channels.push(serde_json::from_value(json!({
        "id": dm_id,
        "name": format!("{me_id}__{peer_id}"),
        "display_name": "",
        "type": "D",
    }))?);
    state.insert_users([User {
        id: peer_id,
        user_id: Some(3),
        username: "departed2".to_owned(),
        first_name: None,
        last_name: None,
        nickname: None,
        is_bot: false,
        delete_at: 1_700_000_000_000,
        public_picture_url: None,
    }]);
    state.active_channel_id = Some(dm_id);
    press(&mut state, p_code, p_mods);
    assert!(!state.composer_preview);

    open_test_thread(&mut state, dm_id, me_id)?;
    press(&mut state, p_code, p_mods);
    assert!(state.thread.as_deref().is_some_and(|t| !t.composer_preview));
    Ok(())
}

fn dummy_attachment() -> kerm_chat_core::attachments::PendingAttachment {
    kerm_chat_core::attachments::PendingAttachment {
        filename: "note.txt".to_owned(),
        source: kerm_chat_core::attachments::AttachmentSource::Bytes(vec![1, 2, 3]),
        size: 3,
    }
}

#[test]
fn esc_closes_preview_before_aborting_edit_or_clearing_attachments() -> TestResult {
    let (mut state, me_id, ch_id) = make_state_with_channel()?;
    let edit_post_id = Uuid::from_u128(501);

    // Main composer: preview + active edit + pending attachment -> first Esc closes preview only.
    state.editing_post = Some(crate::state::EditingPost {
        post_id: edit_post_id,
        channel_id: ch_id,
        in_thread: false,
    });
    state.pending_attachments.push(dummy_attachment());
    state.composer_preview = true;
    press(&mut state, KeyCode::Escape, Modifiers::NONE);
    assert!(!state.composer_preview);
    assert!(state.is_editing_in(false));
    assert_eq!(state.pending_attachments.len(), 1);

    // Main composer: second Esc exits edit mode while keeping attachment.
    press(&mut state, KeyCode::Escape, Modifiers::NONE);
    assert!(!state.is_editing_in(false));
    assert_eq!(state.pending_attachments.len(), 1);

    // Thread composer: preview + active edit + pending attachment -> first Esc closes preview only.
    open_test_thread(&mut state, ch_id, me_id)?;
    state.editing_post = Some(crate::state::EditingPost {
        post_id: Uuid::from_u128(502),
        channel_id: ch_id,
        in_thread: true,
    });
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.session.pending_attachments.push(dummy_attachment());
        thread.composer_preview = true;
    }
    press(&mut state, KeyCode::Escape, Modifiers::NONE);
    let thread = state.thread.as_deref().ok_or("thread should stay open")?;
    assert!(!thread.composer_preview);
    assert!(state.is_editing_in(true));
    assert_eq!(thread.session.pending_attachments.len(), 1);
    Ok(())
}
