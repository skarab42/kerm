use termina::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, Modifiers};

const fn key_release(code: KeyCode, modifiers: Modifiers) -> KeyEvent {
    KeyEvent {
        code,
        modifiers,
        kind: KeyEventKind::Release,
        state: KeyEventState::NONE,
    }
}
use ratatui::style::Style;
use ratatui_textarea::{CursorMove, TextArea};

use super::{
    ComposerContext, ComposerStyle, apply_composer_fallback_key, apply_composer_key,
    apply_composer_paste, apply_line_key, apply_line_paste, composer_height,
    configure_composer_textarea, handle_composer_tab_key, line_edit::delete_prev_word,
    new_composer_textarea, render_open_composer, replace_composer_text,
    replace_composer_text_with_cursor_and_selection, set_composer_cursor, step_composer_history,
    try_accept_ghost_completion, try_autocomplete_slash,
};
use crate::{CompletionVisibility, InputHistory, SlashCompletion, Theme, ThemePreset};

#[test]
fn configure_composer_textarea_sets_text_and_focus_cursor_styles() {
    let theme = Theme::from_preset(ThemePreset::Kerm);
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
fn step_composer_history_recalls_multiline_entries_and_restores_draft() {
    let theme = Theme::monochrome();
    let style = ComposerStyle::new(&theme, "msg", true);
    let mut ta = new_composer_textarea(style);
    ta.insert_str("line1\nline2");
    let mut history = InputHistory::default();
    history.push("first".to_owned());
    history.push("a\nb".to_owned());
    let mut visibility = CompletionVisibility::Visible;
    let mut ctx = ComposerContext {
        textarea: &mut ta,
        history: &mut history,
        visibility: &mut visibility,
        style,
    };

    // Cursor on row 1 of multi-line draft does not trigger older history recall
    assert_eq!(ctx.textarea.cursor().0, 1);
    assert!(!step_composer_history(&mut ctx, true));
    assert_eq!(ctx.textarea.lines(), &["line1", "line2"]);

    // Older from empty buffer recalls multi-line entry with cursor on row 0
    *ctx.textarea = new_composer_textarea(style);
    assert!(step_composer_history(&mut ctx, true));
    assert_eq!(ctx.textarea.lines(), &["a", "b"]);
    assert_eq!(ctx.textarea.cursor().0, 0);

    // Consecutive older keeps navigating because cursor is on row 0
    assert!(step_composer_history(&mut ctx, true));
    assert_eq!(ctx.textarea.lines(), &["first"]);

    // Newer steps forward and eventually restores the empty draft
    assert!(step_composer_history(&mut ctx, false));
    assert_eq!(ctx.textarea.lines(), &["a", "b"]);
    assert_eq!(ctx.textarea.cursor().0, 1);

    assert!(step_composer_history(&mut ctx, false));
    assert_eq!(ctx.textarea.lines(), &[""]);
    assert!(!ctx.history.is_browsing());
}

#[test]
fn try_accept_ghost_completion_respects_visibility_and_resets_history() {
    let theme = Theme::monochrome();
    let style = ComposerStyle::new(&theme, "msg", true);
    let completions = vec![SlashCompletion::new("/theme", "/theme ")];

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
        SlashCompletion::new("/theme", "/theme "),
        SlashCompletion::new("/help", "/help"),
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

#[test]
fn apply_composer_fallback_key_handles_edit_and_ghost_acceptance() {
    let theme = Theme::monochrome();
    let completions = vec![SlashCompletion::new("/theme", "/theme ")];
    let style = ComposerStyle::new(&theme, "msg", true);
    let mut ta = new_composer_textarea(style);
    let mut history = InputHistory::from_entries(vec!["older".to_owned()]);
    let _ = history.older("");
    let mut visibility = CompletionVisibility::Dismissed;
    let mut ctx = ComposerContext {
        textarea: &mut ta,
        history: &mut history,
        visibility: &mut visibility,
        style,
    };

    assert!(apply_composer_fallback_key(
        &mut ctx,
        &completions,
        KeyEvent::new(KeyCode::Char('/'), Modifiers::NONE),
    ));
    assert_eq!(ctx.textarea.lines(), &["/"]);
    assert_eq!(*ctx.visibility, CompletionVisibility::Visible);
    assert!(!ctx.history.is_browsing());

    ctx.textarea.insert_str("th");
    assert!(!apply_composer_fallback_key(
        &mut ctx,
        &completions,
        KeyEvent::new(KeyCode::Right, Modifiers::NONE),
    ));
    assert_eq!(ctx.textarea.lines(), &["/theme "]);
}

#[test]
fn alt_and_ctrl_backspace_delete_previous_word() {
    let mut ta = TextArea::default();
    ta.insert_str("alpha beta gamma");

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Backspace, Modifiers::ALT)
    ));
    assert_eq!(ta.lines(), &["alpha beta "]);

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Backspace, Modifiers::CONTROL)
    ));
    assert_eq!(ta.lines(), &["alpha "]);

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Char('\x7f'), Modifiers::ALT)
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
        KeyEvent::new(KeyCode::Delete, Modifiers::ALT)
    ));
    assert_eq!(ta.lines(), &[" two three"]);

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Delete, Modifiers::CONTROL)
    ));
    assert_eq!(ta.lines(), &[" three"]);
}

#[test]
fn plain_backspace_and_ctrl_h_delete_single_char_and_release_is_ignored() {
    let mut ta = TextArea::default();
    ta.insert_str("hello");

    assert!(!apply_composer_key(
        &mut ta,
        key_release(KeyCode::Backspace, Modifiers::ALT)
    ));
    assert_eq!(ta.lines(), &["hello"]);

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Backspace, Modifiers::NONE)
    ));
    assert_eq!(ta.lines(), &["hell"]);

    assert!(apply_composer_key(
        &mut ta,
        KeyEvent::new(KeyCode::Char('h'), Modifiers::CONTROL)
    ));
    assert_eq!(ta.lines(), &["hel"]);
}

#[test]
fn line_key_edits_chars_backspace_word_delete_and_ctrl_u() {
    let mut buf = "hello world  ".to_owned();
    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Backspace, Modifiers::ALT)
    ));
    assert_eq!(buf, "hello ");

    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Backspace, Modifiers::NONE)
    ));
    assert_eq!(buf, "hello");

    buf.push_str("-test");
    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Backspace, Modifiers::CONTROL)
    ));
    assert_eq!(buf, "hello-");

    delete_prev_word(&mut buf);
    assert_eq!(buf, "hello");

    buf.push_str(" again");
    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Char('\x7f'), Modifiers::ALT)
    ));
    assert_eq!(buf, "hello ");

    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Char('a'), Modifiers::NONE)
    ));
    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Char('B'), Modifiers::SHIFT)
    ));
    assert_eq!(buf, "hello aB");

    assert!(apply_line_key(
        &mut buf,
        KeyEvent::new(KeyCode::Char('u'), Modifiers::CONTROL)
    ));
    assert_eq!(buf, "");
}

#[test]
fn line_key_rejects_modified_control_and_release_events() {
    let mut buf = "keep".to_owned();

    for key in [
        KeyEvent::new(KeyCode::Char('a'), Modifiers::ALT),
        KeyEvent::new(KeyCode::Char('a'), Modifiers::CONTROL),
        KeyEvent::new(KeyCode::Char('\n'), Modifiers::NONE),
        KeyEvent::new(KeyCode::Char('\x07'), Modifiers::NONE),
        key_release(KeyCode::Backspace, Modifiers::ALT),
        key_release(KeyCode::Char('x'), Modifiers::NONE),
        key_release(KeyCode::Char('u'), Modifiers::CONTROL),
        KeyEvent::new(KeyCode::Enter, Modifiers::NONE),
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
        SlashCompletion::new("/theme", "/theme "),
        SlashCompletion::new("/help", "/help"),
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

#[test]
fn replace_composer_text_sanitizes_terminal_escapes_and_preserves_newlines()
-> Result<(), std::convert::Infallible> {
    use ratatui::{Terminal, backend::TestBackend};

    let theme = Theme::monochrome();
    let style = ComposerStyle::new(&theme, "msg", true);
    let mut ta = new_composer_textarea(style);

    replace_composer_text(
        &mut ta,
        style,
        "\x1b]52;c;ZGF0YQ==\x07\x1b[31mred\x1b[0m\n@al\x1b]0;evil\x07ice \u{009b}32mok",
        false,
    );
    assert_eq!(ta.lines(), &["red", "@alice ok"]);
    for line in ta.lines() {
        assert!(!line.contains('\x1b'));
        assert!(!line.contains('\x07'));
        assert!(!line.chars().any(char::is_control));
    }

    let mut terminal = Terminal::new(TestBackend::new(40, 4))?;
    terminal.draw(|frame| {
        frame.render_widget(&ta, frame.area());
    })?;
    let rendered: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect();
    assert!(rendered.contains("red"));
    assert!(rendered.contains("@alice ok"));
    assert!(!rendered.contains('\x1b'));
    assert!(!rendered.contains('\x07'));
    assert!(!rendered.chars().any(char::is_control));
    Ok(())
}

#[test]
fn render_open_composer_paints_surface_input_and_focus_bar() -> Result<(), std::convert::Infallible>
{
    use ratatui::{Terminal, backend::TestBackend, layout::Rect, style::Modifier};

    let theme = Theme::from_preset(ThemePreset::Kerm);
    let expected_bg = theme
        .surface_input
        .unwrap_or_else(|| unreachable!("Kerm has surface_input"));
    let mut ta = new_composer_textarea(ComposerStyle::new(&theme, "Write", true));
    ta.insert_str("hello\nworld");

    let mut term = Terminal::new(TestBackend::new(30, 4))?;
    let mut textarea_rect = Rect::default();
    term.draw(|f| {
        textarea_rect = render_open_composer(f, Rect::new(0, 0, 30, 4), true, &ta, &theme);
    })?;
    assert_eq!(textarea_rect, Rect::new(4, 1, 26, 2));
    let buf = term.backend().buffer();
    for y in 0..4 {
        assert_eq!(buf[(0, y)].symbol(), "┃");
        assert_eq!(buf[(0, y)].fg, theme.accent);
        assert!(buf[(0, y)].modifier.contains(Modifier::BOLD));
        assert_eq!(buf[(0, y)].bg, expected_bg);
        assert_eq!(buf[(29, y)].bg, expected_bg);
    }
    assert_eq!(buf[(2, 1)].symbol(), "❯");
    assert_eq!(buf[(4, 1)].symbol(), "h");
    assert_eq!(buf[(4, 1)].bg, expected_bg);

    // Unfocused uses ▎ bar
    let mut unfocused_term = Terminal::new(TestBackend::new(30, 3))?;
    unfocused_term.draw(|f| {
        let _ = render_open_composer(f, Rect::new(0, 0, 30, 3), false, &ta, &theme);
    })?;
    let ubuf = unfocused_term.backend().buffer();
    for y in 0..3 {
        assert_eq!(ubuf[(0, y)].symbol(), "▎");
        assert_eq!(ubuf[(0, y)].fg, theme.border_inactive);
        assert_eq!(ubuf[(0, y)].bg, expected_bg);
    }
    Ok(())
}

#[test]
fn render_open_composer_supports_transparent_and_no_color() -> Result<(), std::convert::Infallible>
{
    use ratatui::{
        Terminal,
        backend::TestBackend,
        layout::Rect,
        style::{Color, Modifier},
    };

    let mut transparent = Theme::from_preset(ThemePreset::Kerm);
    transparent.surface_input = None;
    let ta = new_composer_textarea(ComposerStyle::new(&transparent, "Write", true));
    let mut trans_term = Terminal::new(TestBackend::new(30, 3))?;
    trans_term.draw(|f| {
        let _ = render_open_composer(f, Rect::new(0, 0, 30, 3), true, &ta, &transparent);
    })?;
    assert_eq!(trans_term.backend().buffer()[(0, 0)].symbol(), "┃");
    assert_eq!(trans_term.backend().buffer()[(0, 0)].bg, Color::Reset);

    let mono = Theme::monochrome();
    let mono_ta = new_composer_textarea(ComposerStyle::new(&mono, "Write", false));
    let mut mono_term = Terminal::new(TestBackend::new(30, 3))?;
    mono_term.draw(|f| {
        let _ = render_open_composer(f, Rect::new(0, 0, 30, 3), false, &mono_ta, &mono);
    })?;
    let mbuf = mono_term.backend().buffer();
    assert_eq!(mbuf[(0, 0)].symbol(), "▎");
    assert!(mbuf[(0, 0)].modifier.contains(Modifier::DIM));
    for cell in mbuf.content() {
        assert_eq!(cell.fg, Color::Reset);
        assert_eq!(cell.bg, Color::Reset);
    }
    Ok(())
}

#[test]
fn replace_composer_text_with_cursor_and_selection_restores_single_multiline_and_unicode() {
    let theme = Theme::monochrome();
    let style = ComposerStyle::new(&theme, "msg", true);
    let mut ta = new_composer_textarea(style);

    // 1. Single-line cursor without selection.
    replace_composer_text_with_cursor_and_selection(&mut ta, style, "**hello**", (0, 2), None);
    assert_eq!(ta.lines(), &["**hello**"]);
    assert_eq!(ta.cursor(), (0, 2));
    assert_eq!(ta.selection_range(), None);

    // 2. Single-line selection with cursor at end.
    replace_composer_text_with_cursor_and_selection(
        &mut ta,
        style,
        "**hello**",
        (0, 7),
        Some(((0, 2), (0, 7))),
    );
    assert_eq!(ta.cursor(), (0, 7));
    assert_eq!(ta.selection_range(), Some(((0, 2), (0, 7))));

    // 3. Multi-line selection with cursor at start (reversed anchor/head).
    replace_composer_text_with_cursor_and_selection(
        &mut ta,
        style,
        "```\nline one\nline two\n```",
        (1, 0),
        Some(((1, 0), (2, 8))),
    );
    assert_eq!(ta.lines(), &["```", "line one", "line two", "```"]);
    assert_eq!(ta.cursor(), (1, 0));
    assert_eq!(ta.selection_range(), Some(((1, 0), (2, 8))));

    // 4. Unicode / emoji / CJK char coordinates.
    replace_composer_text_with_cursor_and_selection(
        &mut ta,
        style,
        "🚀 **café** 日本語",
        (0, 8),
        Some(((0, 4), (0, 8))),
    );
    assert_eq!(ta.cursor(), (0, 8));
    assert_eq!(ta.selection_range(), Some(((0, 4), (0, 8))));

    // 5. Collapsed selection (start == end) does not activate selection.
    replace_composer_text_with_cursor_and_selection(
        &mut ta,
        style,
        "abc",
        (0, 1),
        Some(((0, 1), (0, 1))),
    );
    assert_eq!(ta.cursor(), (0, 1));
    assert_eq!(ta.selection_range(), None);
}
