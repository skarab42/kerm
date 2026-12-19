use ratatui_textarea::{CursorMove, TextArea};

use super::{
    InlineCycleState, InlineToken, InlineTriggerKind, active_inline_token,
    apply_inline_tab_completion, replace_inline_token,
};
use crate::{ComposerStyle, SlashCompletion, Theme};

fn mention(start_char: usize, end_char: usize, query: &str) -> InlineToken<'_> {
    InlineToken {
        kind: InlineTriggerKind::Mention,
        start_char,
        end_char,
        query,
    }
}

#[test]
fn replace_inline_token_preserves_multiline_and_midline_text_and_positions_cursor() {
    let theme = Theme::monochrome();
    let style = ComposerStyle::new(&theme, "msg", true);
    let mut ta = TextArea::new(vec![
        "first line".to_owned(),
        "Héllo @al check this".to_owned(),
        "third line".to_owned(),
    ]);
    ta.move_cursor(CursorMove::Jump(1, 9));

    replace_inline_token(&mut ta, style, 6, 9, "@alice ");
    assert_eq!(
        ta.lines(),
        &[
            "first line".to_owned(),
            "Héllo @alice  check this".to_owned(),
            "third line".to_owned(),
        ]
    );
    assert_eq!((ta.cursor().0, ta.cursor().1), (1, 13));
}

#[test]
fn apply_inline_tab_completion_cycles_forward_and_backward_and_clears_on_edit() {
    let theme = Theme::monochrome();
    let style = ComposerStyle::new(&theme, "msg", true);
    let mut ta = TextArea::new(vec!["line1".to_owned(), "ping @al".to_owned()]);
    ta.move_cursor(CursorMove::Jump(1, 8));
    let mut cycle = InlineCycleState::default();
    let candidates = vec![
        SlashCompletion {
            label: "@alice".to_owned(),
            insert: "@alice ".to_owned(),
        },
        SlashCompletion {
            label: "@alex".to_owned(),
            insert: "@alex ".to_owned(),
        },
    ];

    // First Tab inserts @alice
    assert!(apply_inline_tab_completion(
        &mut ta,
        style,
        &mut cycle,
        &candidates,
        false
    ));
    assert_eq!(ta.lines()[1], "ping @alice ");
    assert_eq!((ta.cursor().0, ta.cursor().1), (1, 12));
    assert_eq!(active_inline_token(&ta, &cycle), Some(mention(5, 12, "al")));

    // Second Tab cycles to @alex
    assert!(apply_inline_tab_completion(
        &mut ta,
        style,
        &mut cycle,
        &candidates,
        false
    ));
    assert_eq!(ta.lines()[1], "ping @alex ");
    assert_eq!((ta.cursor().0, ta.cursor().1), (1, 11));

    // Shift+Tab cycles back to @alice
    assert!(apply_inline_tab_completion(
        &mut ta,
        style,
        &mut cycle,
        &candidates,
        true
    ));
    assert_eq!(ta.lines()[1], "ping @alice ");
    assert_eq!((ta.cursor().0, ta.cursor().1), (1, 12));

    // Editing invalidates the cycle automatically
    ta.insert_char('!');
    assert_eq!(active_inline_token(&ta, &cycle), None);
}

#[test]
fn replace_inline_token_sanitizes_terminal_escapes_before_rendering()
-> Result<(), std::convert::Infallible> {
    use ratatui::{Terminal, backend::TestBackend};

    let theme = Theme::monochrome();
    let style = ComposerStyle::new(&theme, "msg", true);
    let mut ta = TextArea::new(vec!["ping @al".to_owned(), "next".to_owned()]);
    ta.move_cursor(CursorMove::Jump(0, 8));

    replace_inline_token(&mut ta, style, 5, 8, "@al\x1b]0;evil\x07ice ");
    assert_eq!(ta.lines(), &["ping @alice ", "next"]);
    assert_eq!((ta.cursor().0, ta.cursor().1), (0, 12));

    replace_inline_token(
        &mut ta,
        style,
        5,
        12,
        "\x1b]52;c;ZGF0YQ==\x07\x1b[31mred\x1b[0m",
    );
    assert_eq!(ta.lines(), &["ping red", "next"]);
    assert_eq!((ta.cursor().0, ta.cursor().1), (0, 8));

    for line in ta.lines() {
        assert!(!line.contains('\x1b'));
        assert!(!line.contains('\x07'));
        assert!(!line.chars().any(char::is_control));
    }

    let mut terminal = Terminal::new(TestBackend::new(40, 3))?;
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
    assert!(rendered.contains("ping red"));
    assert!(!rendered.contains('\x1b'));
    assert!(!rendered.contains('\x07'));
    assert!(!rendered.chars().any(char::is_control));
    Ok(())
}
