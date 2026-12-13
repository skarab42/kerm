use ratatui_textarea::{CursorMove, TextArea};

use super::{
    InlineCycleState, InlineToken, InlineTriggerKind, active_inline_token,
    apply_inline_tab_completion, detect_inline_token, replace_inline_token,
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

fn emoji(start_char: usize, end_char: usize, query: &str) -> InlineToken<'_> {
    InlineToken {
        kind: InlineTriggerKind::Emoji,
        start_char,
        end_char,
        query,
    }
}

#[test]
fn detect_mention_triggers_at_zero_plus_chars_and_rejects_emails() {
    assert_eq!(detect_inline_token("@", 1), Some(mention(0, 1, "")));
    assert_eq!(detect_inline_token("@al", 3), Some(mention(0, 3, "al")));
    assert_eq!(
        detect_inline_token("hi @alice.smith_2-dev", 21),
        Some(mention(3, 21, "alice.smith_2-dev"))
    );
    assert_eq!(
        detect_inline_token("hi @al world", 6),
        Some(mention(3, 6, "al"))
    );

    // Non-triggers: emails, cursor at 0, trailing whitespace, double '@'
    assert_eq!(detect_inline_token("alice@example.com", 17), None);
    assert_eq!(detect_inline_token("alice@example", 13), None);
    assert_eq!(detect_inline_token("@al", 0), None);
    assert_eq!(detect_inline_token("@al ", 4), None);
    assert_eq!(detect_inline_token("@foo@bar", 8), None);
}

#[test]
fn detect_emoji_requires_two_chars_and_rejects_urls_times_emoticons_and_closed() {
    assert_eq!(detect_inline_token(":ro", 3), Some(emoji(0, 3, "ro")));
    assert_eq!(detect_inline_token("done :+1", 8), Some(emoji(5, 8, "+1")));
    assert_eq!(
        detect_inline_token("ship :white_check_mark", 22),
        Some(emoji(5, 22, "white_check_mark"))
    );
    assert_eq!(
        detect_inline_token("hey :roc next", 8),
        Some(emoji(4, 8, "roc"))
    );

    // Non-triggers
    assert_eq!(detect_inline_token(":", 1), None);
    assert_eq!(detect_inline_token(":r", 2), None);
    assert_eq!(detect_inline_token(":)", 2), None);
    assert_eq!(detect_inline_token(":D", 2), None);
    assert_eq!(detect_inline_token(":-)", 3), None);
    assert_eq!(detect_inline_token(":rocket:", 8), None);
    assert_eq!(detect_inline_token("https://example.com", 8), None);
    assert_eq!(detect_inline_token("12:30", 5), None);
    assert_eq!(detect_inline_token("12:30:45", 8), None);
    assert_eq!(detect_inline_token("::foo", 5), None);
}

#[test]
fn detect_handles_multibyte_unicode_before_trigger() {
    let line = "Héllo 🚀 @al";
    // H(0) é(1) l(2) l(3) o(4) ' '(5) 🚀(6) ' '(7) @(8) a(9) l(10) -> cursor at 11
    assert_eq!(detect_inline_token(line, 11), Some(mention(8, 11, "al")));

    let emoji_line = "Café :roc";
    // C(0) a(1) f(2) é(3) ' '(4) :(5) r(6) o(7) c(8) -> cursor at 9
    assert_eq!(detect_inline_token(emoji_line, 9), Some(emoji(5, 9, "roc")));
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
