use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::style::Style;
use ratatui_textarea::{CursorMove, TextArea};

use super::{
    ComposerContext, ComposerKeyOutcome, ComposerStyle, apply_composer_key, apply_composer_paste,
    apply_line_key, apply_line_paste, composer_height, configure_composer_textarea,
    handle_composer_edit_key, handle_composer_tab_key, is_composer_newline_key,
    line_edit::delete_prev_word, new_composer_textarea, set_composer_cursor,
    try_accept_ghost_completion, try_autocomplete_slash, try_navigate_history,
};
use crate::{CompletionVisibility, InputHistory, SlashCompletion, Theme, ThemePreset};

#[test]
fn configure_composer_textarea_sets_text_and_focus_cursor_styles() {
    let theme = Theme::from_preset(ThemePreset::Charm);
    let mut ta = TextArea::default();
    configure_composer_textarea(&mut ta, ComposerStyle::new(&theme, "Write a message", true));
    assert_eq!(ta.style(), Style::default().fg(theme.text));
    assert_eq!(ta.placeholder_text(), "Write a message");
    assert_eq!(
        ta.placeholder_style(),
        Some(Style::default().fg(theme.text_muted))
    );
    assert_eq!(ta.cursor_style(), theme.pill_style());

    set_composer_cursor(&mut ta, &theme, false);
    assert_eq!(ta.cursor_style(), Style::default());
}

#[test]
fn is_composer_newline_key_matches_shift_alt_enter_and_ctrl_j() {
    assert!(is_composer_newline_key(KeyEvent::new(
        KeyCode::Enter,
        KeyModifiers::SHIFT,
    )));
    assert!(is_composer_newline_key(KeyEvent::new(
        KeyCode::Enter,
        KeyModifiers::ALT,
    )));
    assert!(is_composer_newline_key(KeyEvent::new(
        KeyCode::Char('j'),
        KeyModifiers::CONTROL,
    )));
    assert!(is_composer_newline_key(KeyEvent::new(
        KeyCode::Char('j'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    )));
    assert!(!is_composer_newline_key(KeyEvent::new(
        KeyCode::Enter,
        KeyModifiers::NONE,
    )));
    assert!(!is_composer_newline_key(KeyEvent::new(
        KeyCode::Char('j'),
        KeyModifiers::NONE,
    )));
}

#[test]
fn try_navigate_history_recalls_multiline_entries_and_restores_draft() {
    let theme = Theme::monochrome();
    let style = ComposerStyle::new(&theme, "msg", true);
    let mut ta = new_composer_textarea(style);
    ta.insert_str("wip");
    let mut history = InputHistory::default();
    history.push("first".to_owned());
    history.push("line1\nline2".to_owned());

    // Modified Up is ignored
    assert!(!try_navigate_history(
        &mut ta,
        &mut history,
        style,
        KeyEvent::new(KeyCode::Up, KeyModifiers::ALT),
    ));
    assert_eq!(ta.lines(), &["wip"]);

    // Up from empty buffer recalls multi-line entry with cursor on row 0
    ta = new_composer_textarea(style);
    assert!(try_navigate_history(
        &mut ta,
        &mut history,
        style,
        KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
    ));
    assert_eq!(ta.lines(), &["line1", "line2"]);
    assert_eq!(ta.cursor().0, 0);

    // Consecutive Up keeps navigating older because cursor is on row 0
    assert!(try_navigate_history(
        &mut ta,
        &mut history,
        style,
        KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
    ));
    assert_eq!(ta.lines(), &["first"]);

    // Down steps forward and eventually restores the empty draft
    assert!(try_navigate_history(
        &mut ta,
        &mut history,
        style,
        KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
    ));
    assert_eq!(ta.lines(), &["line1", "line2"]);
    assert_eq!(ta.cursor().0, 1);

    assert!(try_navigate_history(
        &mut ta,
        &mut history,
        style,
        KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
    ));
    assert_eq!(ta.lines(), &[""]);
    assert!(!history.is_browsing());
}

#[test]
fn try_accept_ghost_completion_respects_visibility_and_resets_history() {
    let theme = Theme::monochrome();
    let style = ComposerStyle::new(&theme, "msg", true);
    let completions = vec![SlashCompletion {
        label: "/theme".to_owned(),
        insert: "/theme ".to_owned(),
    }];

    let mut ta = new_composer_textarea(style);
    ta.insert_str("/th");
    let mut history = InputHistory::from_entries(vec!["prev".to_owned()]);
    let _ = history.older("");
    assert!(history.is_browsing());

    assert!(!try_accept_ghost_completion(
        &mut ta,
        &mut history,
        style,
        &completions,
        CompletionVisibility::Dismissed,
    ));
    assert_eq!(ta.lines(), &["/th"]);

    assert!(try_accept_ghost_completion(
        &mut ta,
        &mut history,
        style,
        &completions,
        CompletionVisibility::Visible,
    ));
    assert_eq!(ta.lines(), &["/theme "]);
    assert!(!history.is_browsing());
}

#[test]
fn try_autocomplete_slash_cycles_forward_and_backward() {
    let theme = Theme::monochrome();
    let style = ComposerStyle::new(&theme, "msg", true);
    let completions = vec![
        SlashCompletion {
            label: "/theme".to_owned(),
            insert: "/theme ".to_owned(),
        },
        SlashCompletion {
            label: "/help".to_owned(),
            insert: "/help".to_owned(),
        },
    ];

    let mut ta = new_composer_textarea(style);
    ta.insert_str("/theme ");
    let mut history = InputHistory::default();

    assert!(try_autocomplete_slash(
        &mut ta,
        &mut history,
        style,
        &completions,
        1,
    ));
    assert_eq!(ta.lines(), &["/help"]);

    assert!(try_autocomplete_slash(
        &mut ta,
        &mut history,
        style,
        &completions,
        -1,
    ));
    assert_eq!(ta.lines(), &["/theme "]);
}

fn dispatch_key(
    ctx: &mut ComposerContext<'_, '_>,
    completions: &[SlashCompletion],
    code: KeyCode,
    mods: KeyModifiers,
) -> ComposerKeyOutcome {
    handle_composer_edit_key(ctx, completions, KeyEvent::new(code, mods))
}

#[test]
fn handle_composer_edit_key_handles_edit_ghost_newline_and_submit() {
    let theme = Theme::monochrome();
    let completions = vec![SlashCompletion {
        label: "/theme".to_owned(),
        insert: "/theme ".to_owned(),
    }];
    let style = ComposerStyle::new(&theme, "msg", true);
    let mut ta = new_composer_textarea(style);
    let mut history = InputHistory::default();
    let mut visibility = CompletionVisibility::Dismissed;
    let mut ctx = ComposerContext {
        textarea: &mut ta,
        history: &mut history,
        visibility: &mut visibility,
        style,
    };

    assert_eq!(
        dispatch_key(
            &mut ctx,
            &completions,
            KeyCode::Char('/'),
            KeyModifiers::NONE
        ),
        ComposerKeyOutcome::Edited,
    );
    assert_eq!(ctx.textarea.lines(), &["/"]);
    assert_eq!(*ctx.visibility, CompletionVisibility::Visible);

    ctx.textarea.insert_str("th");
    assert_eq!(
        dispatch_key(&mut ctx, &completions, KeyCode::Right, KeyModifiers::NONE),
        ComposerKeyOutcome::Handled,
    );
    assert_eq!(ctx.textarea.lines(), &["/theme "]);

    assert_eq!(
        dispatch_key(&mut ctx, &completions, KeyCode::Enter, KeyModifiers::SHIFT),
        ComposerKeyOutcome::Handled,
    );
    assert_eq!(ctx.textarea.lines(), &["/theme ", ""]);

    assert_eq!(
        dispatch_key(&mut ctx, &completions, KeyCode::Enter, KeyModifiers::NONE),
        ComposerKeyOutcome::Submit,
    );
}

#[test]
fn handle_composer_edit_key_handles_ctrl_u_clear_and_history_recall() {
    let theme = Theme::monochrome();
    let style = ComposerStyle::new(&theme, "msg", true);
    let mut ta = new_composer_textarea(style);
    ta.insert_str("draft");
    let mut history = InputHistory::from_entries(vec!["older".to_owned()]);
    let _ = history.older("");
    assert!(history.is_browsing());
    let mut visibility = CompletionVisibility::Dismissed;
    let mut ctx = ComposerContext {
        textarea: &mut ta,
        history: &mut history,
        visibility: &mut visibility,
        style,
    };

    assert_eq!(
        handle_composer_edit_key(
            &mut ctx,
            &[],
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        ),
        ComposerKeyOutcome::Handled,
    );
    assert_eq!(ctx.textarea.lines(), &[""]);
    assert!(!ctx.history.is_browsing());
    assert_eq!(*ctx.visibility, CompletionVisibility::Visible);

    assert_eq!(
        handle_composer_edit_key(
            &mut ctx,
            &[],
            KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)
        ),
        ComposerKeyOutcome::Handled,
    );
    assert_eq!(ctx.textarea.lines(), &["older"]);
    assert!(ctx.history.is_browsing());
}

#[test]
fn alt_and_ctrl_backspace_delete_previous_word() {
    let mut ta = TextArea::default();
    ta.insert_str("alpha beta gamma");

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT)
    ));
    assert_eq!(ta.lines(), &["alpha beta "]);

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Backspace, KeyModifiers::CONTROL)
    ));
    assert_eq!(ta.lines(), &["alpha "]);

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Char('\x7f'), KeyModifiers::ALT)
    ));
    assert_eq!(ta.lines(), &[""]);
}

#[test]
fn alt_and_ctrl_delete_remove_next_word() {
    let mut ta = TextArea::default();
    ta.insert_str("one two three");
    ta.move_cursor(CursorMove::Head);

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Delete, KeyModifiers::ALT)
    ));
    assert_eq!(ta.lines(), &[" two three"]);

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Delete, KeyModifiers::CONTROL)
    ));
    assert_eq!(ta.lines(), &[" three"]);
}

#[test]
fn plain_backspace_and_ctrl_h_delete_single_char_and_release_is_ignored() {
    let mut ta = TextArea::default();
    ta.insert_str("hello");

    assert!(!apply_composer_key(
        &mut ta,
        KeyEvent::new_with_kind(KeyCode::Backspace, KeyModifiers::ALT, KeyEventKind::Release)
    ));
    assert_eq!(ta.lines(), &["hello"]);

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)
    ));
    assert_eq!(ta.lines(), &["hell"]);

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Char('h'), KeyModifiers::CONTROL)
    ));
    assert_eq!(ta.lines(), &["hel"]);
}

#[test]
fn line_key_edits_chars_backspace_word_delete_and_ctrl_u() {
    let mut buf = "hello world  ".to_owned();
    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT)
    ));
    assert_eq!(buf, "hello ");

    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)
    ));
    assert_eq!(buf, "hello");

    buf.push_str("-test");
    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Backspace, KeyModifiers::CONTROL)
    ));
    assert_eq!(buf, "hello-");

    delete_prev_word(&mut buf);
    assert_eq!(buf, "hello");

    buf.push_str(" again");
    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Char('\x7f'), KeyModifiers::ALT)
    ));
    assert_eq!(buf, "hello ");

    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)
    ));
    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Char('B'), KeyModifiers::SHIFT)
    ));
    assert_eq!(buf, "hello aB");

    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL)
    ));
    assert_eq!(buf, "");
}

#[test]
fn line_key_rejects_modified_control_and_release_events() {
    let mut buf = "keep".to_owned();

    for key in [
        KeyEvent::new(KeyCode::Char('a'), KeyModifiers::ALT),
        KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL),
        KeyEvent::new(KeyCode::Char('\n'), KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Char('\x07'), KeyModifiers::NONE),
        KeyEvent::new_with_kind(KeyCode::Backspace, KeyModifiers::ALT, KeyEventKind::Release),
        KeyEvent::new_with_kind(
            KeyCode::Char('x'),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        ),
        KeyEvent::new_with_kind(
            KeyCode::Char('u'),
            KeyModifiers::CONTROL,
            KeyEventKind::Release,
        ),
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
    ] {
        assert!(!apply_line_key(&mut buf, key), "expected rejected: {key:?}");
    }
    assert_eq!(buf, "keep");
}

#[test]
fn delete_prev_word_handles_punctuation_runs_and_utf8() {
    for (input, expected) in [
        ("https://", "https"),
        ("hello---", "hello"),
        ("foo :: ", "foo "),
        ("---", ""),
        ("   ", ""),
        ("", ""),
    ] {
        let mut buf = input.to_owned();
        delete_prev_word(&mut buf);
        assert_eq!(buf, expected, "input={input:?}");
    }

    let mut utf8 = "café—".to_owned();
    delete_prev_word(&mut utf8);
    assert_eq!(utf8, "café");
    delete_prev_word(&mut utf8);
    assert_eq!(utf8, "");
}

#[test]
fn apply_line_paste_strips_ansi_csi_osc_and_optionally_trims() {
    let mut trimmed = String::new();
    apply_line_paste(
        &mut trimmed,
        "  \x1b[31msecret\x1b[0m\x1b]0;title\x07-tok\r\n  ",
        true,
    );
    assert_eq!(trimmed, "secret-tok");

    let mut untrimmed = "prefix:".to_owned();
    apply_line_paste(
        &mut untrimmed,
        " \x1b[1;32mroom\x1b[0m\x1b]8;;https://ex.test\x1b\\link\x1b]8;;\x1b\\ ",
        false,
    );
    assert_eq!(untrimmed, "prefix: roomlink ");
}

#[test]
fn apply_composer_paste_strips_ansi_osc_and_normalizes_line_endings() {
    let mut ta = TextArea::default();
    apply_composer_paste(
        &mut ta,
        "\x1b[31mline1\x1b[0m\r\n\x1b]0;evil\x07line2\rline3\n\u{009b}32mline4",
    );
    assert_eq!(ta.lines(), &["line1", "line2", "line3", "line4"]);
}

#[test]
fn paste_preserves_legitimate_unicode_while_stripping_escapes_and_controls() {
    let nfd = "espana: n\u{0303}, o\u{0301}, a\u{030a}";
    let persian_zwnj = "می\u{200c}خواهم";
    let emoji_zwj = "👨‍👩‍👧‍👦 ❤️\u{00a0}ok";
    let payload = format!(
        "\x1b[31m{nfd}\x1b[0m\r\n\x1b]0;title\x07{persian_zwnj}\x00\x07\x7f\n\u{009b}32m{emoji_zwj}"
    );

    let mut ta = TextArea::default();
    apply_composer_paste(&mut ta, &payload);
    assert_eq!(ta.lines(), &[nfd, persian_zwnj, emoji_zwj]);

    let mut line = String::new();
    apply_line_paste(
        &mut line,
        &format!("\x1b[31m{nfd}\x1b[0m {persian_zwnj}\x00\x07\x7f {emoji_zwj}"),
        false,
    );
    assert_eq!(line, format!("{nfd} {persian_zwnj} {emoji_zwj}"));
}

#[test]
fn composer_height_clamps_to_one_through_four_plus_padding() {
    let mut ta = TextArea::default();
    assert_eq!(composer_height(&ta), 3);

    ta.insert_newline();
    assert_eq!(composer_height(&ta), 4);

    for _ in 0..5 {
        ta.insert_newline();
    }
    assert_eq!(composer_height(&ta), 6);
}

#[test]
fn handle_composer_tab_key_guards_dismissed_backtab_and_restores_visibility() {
    let theme = Theme::monochrome();
    let completions = vec![
        SlashCompletion {
            label: "/theme".to_owned(),
            insert: "/theme ".to_owned(),
        },
        SlashCompletion {
            label: "/help".to_owned(),
            insert: "/help".to_owned(),
        },
    ];
    let style = ComposerStyle::new(&theme, "msg", true);
    let mut ta = new_composer_textarea(style);
    ta.insert_str("/t");
    let mut history = InputHistory::default();
    let mut visibility = CompletionVisibility::Dismissed;
    let mut ctx = ComposerContext {
        textarea: &mut ta,
        history: &mut history,
        visibility: &mut visibility,
        style,
    };

    // BackTab ignored while dismissed
    assert!(!handle_composer_tab_key(&mut ctx, &completions, true));
    assert_eq!(ctx.textarea.lines(), &["/t"]);
    assert_eq!(*ctx.visibility, CompletionVisibility::Dismissed);

    // Forward Tab applies and restores visibility
    assert!(handle_composer_tab_key(&mut ctx, &completions, false));
    assert_eq!(ctx.textarea.lines(), &["/theme "]);
    assert_eq!(*ctx.visibility, CompletionVisibility::Visible);

    // BackTab now cycles backward while visible
    assert!(handle_composer_tab_key(&mut ctx, &completions, true));
    assert_eq!(ctx.textarea.lines(), &["/help"]);
}
