use super::{FormatEdit, MarkdownFormatAction, TextPos, apply_markdown_format};

fn lines(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn split_lines(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_owned).collect()
}

fn apply_again(edit: &FormatEdit, action: MarkdownFormatAction) -> FormatEdit {
    apply_markdown_format(
        &split_lines(&edit.text),
        edit.cursor,
        edit.selection,
        action,
    )
}

#[test]
fn bold_italic_strikethrough_and_inline_code_toggle_without_selection() {
    for (action, wrapped, mid_col) in [
        (MarkdownFormatAction::Bold, "****", 2),
        (MarkdownFormatAction::Italic, "**", 1),
        (MarkdownFormatAction::Strikethrough, "~~~~", 2),
        (MarkdownFormatAction::Code, "``", 1),
    ] {
        let inserted = apply_markdown_format(&lines(&[""]), (0, 0), None, action);
        assert_eq!(inserted.text, wrapped, "{action:?}");
        assert_eq!(inserted.cursor, (0, mid_col), "{action:?}");
        assert_eq!(inserted.selection, None, "{action:?}");

        let toggled_off = apply_again(&inserted, action);
        assert_eq!(toggled_off.text, "", "{action:?}");
        assert_eq!(toggled_off.cursor, (0, 0), "{action:?}");
        assert_eq!(toggled_off.selection, None, "{action:?}");
    }
}

#[test]
fn inline_wrap_and_unwrap_with_selection_outside_and_inside() {
    for (action, expected) in [
        (MarkdownFormatAction::Bold, "say **hello**!"),
        (MarkdownFormatAction::Italic, "say *hello*!"),
        (MarkdownFormatAction::Strikethrough, "say ~~hello~~!"),
        (MarkdownFormatAction::Code, "say `hello`!"),
    ] {
        let wrapped = apply_markdown_format(
            &lines(&["say hello!"]),
            (0, 9),
            Some(((0, 4), (0, 9))),
            action,
        );
        assert_eq!(wrapped.text, expected, "{action:?}");
        let d_len = (expected.len() - "say hello!".len()) / 2;
        assert_eq!(
            wrapped.selection,
            Some(((0, 4 + d_len), (0, 9 + d_len))),
            "{action:?}"
        );
        assert_eq!(wrapped.cursor, (0, 9 + d_len), "{action:?}");

        // Toggle off with delimiters surrounding the selection.
        let unwrapped_outer = apply_again(&wrapped, action);
        assert_eq!(unwrapped_outer.text, "say hello!", "{action:?}");
        assert_eq!(unwrapped_outer.selection, Some(((0, 4), (0, 9))));
        assert_eq!(unwrapped_outer.cursor, (0, 9));

        // Toggle off with delimiters inside the selection.
        let inner_end = 9 + d_len * 2;
        let unwrapped_inner = apply_markdown_format(
            &split_lines(&wrapped.text),
            (0, inner_end),
            Some(((0, 4), (0, inner_end))),
            action,
        );
        assert_eq!(unwrapped_inner.text, "say hello!", "{action:?}");
        assert_eq!(unwrapped_inner.selection, Some(((0, 4), (0, 9))));
        assert_eq!(unwrapped_inner.cursor, (0, 9));
    }
}

#[test]
fn chaining_bold_and_italic_yields_triple_stars_and_unwraps_independently() {
    let bold = apply_markdown_format(
        &lines(&["hello"]),
        (0, 5),
        Some(((0, 0), (0, 5))),
        MarkdownFormatAction::Bold,
    );
    assert_eq!(bold.text, "**hello**");
    assert_eq!(bold.selection, Some(((0, 2), (0, 7))));

    // Italic on bold-wrapped text must NOT unwrap Bold; it must produce ***hello***.
    let bold_italic = apply_again(&bold, MarkdownFormatAction::Italic);
    assert_eq!(bold_italic.text, "***hello***");
    assert_eq!(bold_italic.selection, Some(((0, 3), (0, 8))));

    // Unwrapping Italic from ***hello*** leaves **hello**.
    let back_to_bold = apply_again(&bold_italic, MarkdownFormatAction::Italic);
    assert_eq!(back_to_bold.text, "**hello**");
    assert_eq!(back_to_bold.selection, Some(((0, 2), (0, 7))));

    // Unwrapping Bold from ***hello*** leaves *hello*.
    let back_to_italic = apply_again(&bold_italic, MarkdownFormatAction::Bold);
    assert_eq!(back_to_italic.text, "*hello*");
    assert_eq!(back_to_italic.selection, Some(((0, 1), (0, 6))));

    // Selecting **hello** (including delimiters) and applying Italic wraps to ***hello***, not *hello*.
    let italic_on_bold_sel = apply_markdown_format(
        &lines(&["**hello**"]),
        (0, 9),
        Some(((0, 0), (0, 9))),
        MarkdownFormatAction::Italic,
    );
    assert_eq!(italic_on_bold_sel.text, "***hello***");

    // Empty cursor between **|** + Italic wraps to ***|***, then Italic again unwraps to **|**.
    let empty_bold = apply_markdown_format(&lines(&[""]), (0, 0), None, MarkdownFormatAction::Bold);
    let empty_bi = apply_again(&empty_bold, MarkdownFormatAction::Italic);
    assert_eq!(empty_bi.text, "******");
    assert_eq!(empty_bi.cursor, (0, 3));
    let empty_back = apply_again(&empty_bi, MarkdownFormatAction::Italic);
    assert_eq!(empty_back.text, "****");
    assert_eq!(empty_back.cursor, (0, 2));
}

#[test]
fn multiline_code_selection_toggles_fenced_code_block() {
    let src = lines(&["let a = 1;", "let b = 2;"]);
    let wrapped = apply_markdown_format(
        &src,
        (1, 10),
        Some(((0, 0), (1, 10))),
        MarkdownFormatAction::Code,
    );
    assert_eq!(wrapped.text, "```\nlet a = 1;\nlet b = 2;\n```");
    assert_eq!(wrapped.selection, Some(((1, 0), (2, 10))));
    assert_eq!(wrapped.cursor, (2, 10));

    // Toggle off when inner lines are selected (surrounding fences).
    let unwrapped = apply_again(&wrapped, MarkdownFormatAction::Code);
    assert_eq!(unwrapped.text, "let a = 1;\nlet b = 2;");
    assert_eq!(unwrapped.selection, Some(((0, 0), (1, 10))));
    assert_eq!(unwrapped.cursor, (1, 10));

    // Toggle off when fence lines themselves are included in the selection.
    let unwrapped_inner = apply_markdown_format(
        &split_lines(&wrapped.text),
        (3, 3),
        Some(((0, 0), (3, 3))),
        MarkdownFormatAction::Code,
    );
    assert_eq!(unwrapped_inner.text, "let a = 1;\nlet b = 2;");
    assert_eq!(unwrapped_inner.selection, Some(((0, 0), (1, 10))));

    // Trailing col-0 selection excludes the next line from the code fence.
    let trailing = apply_markdown_format(
        &lines(&["a", "b", "c"]),
        (2, 0),
        Some(((0, 0), (2, 0))),
        MarkdownFormatAction::Code,
    );
    assert_eq!(trailing.text, "```\na\nb\n```\nc");
    assert_eq!(trailing.selection, Some(((1, 0), (2, 1))));
}

#[test]
fn link_handles_no_selection_text_selection_and_http_url_selection() {
    let empty = apply_markdown_format(&lines(&["hi "]), (0, 3), None, MarkdownFormatAction::Link);
    assert_eq!(empty.text, "hi [](url)");
    assert_eq!(empty.cursor, (0, 4));
    assert_eq!(empty.selection, None);

    let text_sel = apply_markdown_format(
        &lines(&["read docs now"]),
        (0, 9),
        Some(((0, 5), (0, 9))),
        MarkdownFormatAction::Link,
    );
    assert_eq!(text_sel.text, "read [docs](url) now");
    assert_eq!(text_sel.selection, Some(((0, 12), (0, 15))));
    assert_eq!(text_sel.cursor, (0, 15));

    let url_sel = apply_markdown_format(
        &lines(&["see https://infomaniak.com here"]),
        (0, 26),
        Some(((0, 4), (0, 26))),
        MarkdownFormatAction::Link,
    );
    assert_eq!(url_sel.text, "see [](https://infomaniak.com) here");
    assert_eq!(url_sel.cursor, (0, 5));
    assert_eq!(url_sel.selection, None);

    // Trimmed HTTP URL with surrounding spaces still wraps as a URL link.
    let spaced_url = apply_markdown_format(
        &lines(&[" http://example.org/a "]),
        (0, 22),
        Some(((0, 0), (0, 22))),
        MarkdownFormatAction::Link,
    );
    assert_eq!(spaced_url.text, "[](http://example.org/a)");
    assert_eq!(spaced_url.cursor, (0, 1));
    assert_eq!(spaced_url.selection, None);
}

#[test]
fn ordered_list_numbers_multiline_continues_single_line_and_toggles_off() {
    // Multi-line auto-increment 1., 2., 3.
    let multi = apply_markdown_format(
        &lines(&["alpha", "beta", "gamma"]),
        (2, 5),
        Some(((0, 0), (2, 5))),
        MarkdownFormatAction::OrderedList,
    );
    assert_eq!(multi.text, "1. alpha\n2. beta\n3. gamma");
    assert_eq!(multi.selection, Some(((0, 3), (2, 8))));
    assert_eq!(multi.cursor, (2, 8));

    // Toggle off when every targeted line matches `^\d+\. `.
    let off = apply_again(&multi, MarkdownFormatAction::OrderedList);
    assert_eq!(off.text, "alpha\nbeta\ngamma");
    assert_eq!(off.selection, Some(((0, 0), (2, 5))));
    assert_eq!(off.cursor, (2, 5));

    // Single-line continuation after `9. prev` yields `10. next`.
    let cont = apply_markdown_format(
        &lines(&["9. prev", "next"]),
        (1, 2),
        None,
        MarkdownFormatAction::OrderedList,
    );
    assert_eq!(cont.text, "9. prev\n10. next");
    assert_eq!(cont.cursor, (1, 6));
    assert_eq!(cont.selection, None);

    // Toggle off multi-digit `10. ` clamps cursor column safely at 0.
    let clamped = apply_markdown_format(
        &lines(&["10. next"]),
        (0, 1),
        None,
        MarkdownFormatAction::OrderedList,
    );
    assert_eq!(clamped.text, "next");
    assert_eq!(clamped.cursor, (0, 0));
}

#[test]
fn unordered_list_and_blockquote_toggle_and_exclude_trailing_col_zero() {
    for (action, prefix) in [
        (MarkdownFormatAction::UnorderedList, "- "),
        (MarkdownFormatAction::Blockquote, "> "),
    ] {
        // Selection ending at (2, 0) targets rows 0..=1 only.
        let on = apply_markdown_format(
            &lines(&["first", "second", "third"]),
            (2, 0),
            Some(((0, 0), (2, 0))),
            action,
        );
        assert_eq!(
            on.text,
            format!("{prefix}first\n{prefix}second\nthird"),
            "{action:?}"
        );
        assert_eq!(on.selection, Some(((0, 2), (2, 0))), "{action:?}");
        assert_eq!(on.cursor, (2, 0), "{action:?}");

        let off = apply_again(&on, action);
        assert_eq!(off.text, "first\nsecond\nthird", "{action:?}");
        assert_eq!(off.selection, Some(((0, 0), (2, 0))), "{action:?}");
        assert_eq!(off.cursor, (2, 0), "{action:?}");
    }
}

#[test]
fn unicode_emoji_and_cjk_use_char_coordinates() {
    // "🚀 café 日本語":
    // 0:'🚀' 1:' ' 2:'c' 3:'a' 4:'f' 5:'é' 6:' ' 7:'日' 8:'本' 9:'語'
    let src = lines(&["🚀 café 日本語"]);
    let bold = apply_markdown_format(
        &src,
        (0, 6),
        Some(((0, 2), (0, 6))),
        MarkdownFormatAction::Bold,
    );
    assert_eq!(bold.text, "🚀 **café** 日本語");
    assert_eq!(bold.selection, Some(((0, 4), (0, 8))));
    assert_eq!(bold.cursor, (0, 8));

    let link = apply_markdown_format(
        &src,
        (0, 10),
        Some(((0, 7), (0, 10))),
        MarkdownFormatAction::Link,
    );
    assert_eq!(link.text, "🚀 café [日本語](url)");
    assert_eq!(link.selection, Some(((0, 13), (0, 16))));
    assert_eq!(link.cursor, (0, 16));
}

#[test]
fn empty_lines_out_of_bounds_and_reversed_selection_do_not_panic() {
    let empty: Vec<String> = Vec::new();
    let edit = apply_markdown_format(
        &empty,
        (99, 99),
        Some(((50, 50), (10, 10))),
        MarkdownFormatAction::Bold,
    );
    assert_eq!(edit.text, "****");
    assert_eq!(edit.cursor, (0, 2));
    assert_eq!(edit.selection, None);

    // Reversed selection ((0, 5), (0, 0)) normalizes cleanly.
    let rev = apply_markdown_format(
        &lines(&["hello"]),
        (0, 0),
        Some(((0, 5), (0, 0))),
        MarkdownFormatAction::Italic,
    );
    assert_eq!(rev.text, "*hello*");
    assert_eq!(rev.selection, Some(((0, 1), (0, 6))));
    assert_eq!(rev.cursor, (0, 6));

    // Empty selection (pos == pos) behaves as no selection.
    let same: TextPos = (0, 2);
    let collapsed = apply_markdown_format(
        &lines(&["abcd"]),
        same,
        Some((same, same)),
        MarkdownFormatAction::Strikethrough,
    );
    assert_eq!(collapsed.text, "ab~~~~cd");
    assert_eq!(collapsed.cursor, (0, 4));
    assert_eq!(collapsed.selection, None);
}

#[test]
fn unwrap_fenced_code_at_eof_with_trailing_col_zero_stays_in_bounds_and_rewraps() {
    let fenced = lines(&["```", "a", "b", "```"]);
    let unwrapped = apply_markdown_format(
        &fenced,
        (3, 0),
        Some(((1, 0), (3, 0))),
        MarkdownFormatAction::Code,
    );
    assert_eq!(unwrapped.text, "a\nb");
    assert_eq!(unwrapped.cursor, (1, 1));
    assert_eq!(unwrapped.selection, Some(((0, 0), (1, 1))));

    let rewrapped = apply_again(&unwrapped, MarkdownFormatAction::Code);
    assert_eq!(rewrapped.text, "```\na\nb\n```");
    assert_eq!(rewrapped.cursor, (2, 1));
    assert_eq!(rewrapped.selection, Some(((1, 0), (2, 1))));
}

#[test]
fn single_line_shift_down_code_toggle_roundtrips_without_nested_backticks() {
    let wrapped = apply_markdown_format(
        &lines(&["hello", "world"]),
        (1, 0),
        Some(((0, 0), (1, 0))),
        MarkdownFormatAction::Code,
    );
    assert_eq!(wrapped.text, "```\nhello\n```\nworld");
    assert_eq!(wrapped.cursor, (1, 5));
    assert_eq!(wrapped.selection, Some(((1, 0), (1, 5))));

    let restored = apply_again(&wrapped, MarkdownFormatAction::Code);
    assert_eq!(restored.text, "hello\nworld");
    assert_eq!(restored.cursor, (0, 5));
    assert_eq!(restored.selection, Some(((0, 0), (0, 5))));
}

#[test]
fn unwrap_empty_line_fenced_block_returns_none_selection() {
    let fenced = lines(&["```", "", "```"]);

    let outer = apply_markdown_format(
        &fenced,
        (2, 0),
        Some(((1, 0), (2, 0))),
        MarkdownFormatAction::Code,
    );
    assert_eq!(outer.text, "");
    assert_eq!(outer.cursor, (0, 0));
    assert_eq!(outer.selection, None);

    let inner = apply_markdown_format(
        &fenced,
        (2, 3),
        Some(((0, 0), (2, 3))),
        MarkdownFormatAction::Code,
    );
    assert_eq!(inner.text, "");
    assert_eq!(inner.cursor, (0, 0));
    assert_eq!(inner.selection, None);
}
