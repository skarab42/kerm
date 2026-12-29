//! Pure Markdown formatting transforms for multi-line composer buffers.
//!
//! All coordinates use 0-based `(row, col)` Unicode scalar (`char`) indices matching
//! `ratatui-textarea`'s `cursor()` and `selection_range()`.

mod block;
#[cfg(test)]
mod tests;

use kerm_app::url::is_http_url;

use self::block::{LinePrefixKind, apply_fenced_code, apply_line_prefix, try_unwrap_outer_fence};

/// 0-based `(row, col)` Unicode scalar (`char`) coordinate in a multi-line composer buffer.
pub type TextPos = (usize, usize);

/// Markdown formatting action applied to a composer buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkdownFormatAction {
    /// Toggle bold (`**text**`).
    Bold,
    /// Toggle italic (`*text*`).
    Italic,
    /// Insert or wrap a Markdown link (`[text](url)` or `[](url)`).
    Link,
    /// Toggle inline code (`` `text` ``) or fenced code block (```` ``` ````) for multi-line selections.
    Code,
    /// Toggle strikethrough (`~~text~~`).
    Strikethrough,
    /// Toggle ordered list prefix (`1. `, `2. `, …) on targeted lines.
    OrderedList,
    /// Toggle unordered list prefix (`- `) on targeted lines.
    UnorderedList,
    /// Toggle blockquote prefix (`> `) on targeted lines.
    Blockquote,
}

/// Result of applying a [`MarkdownFormatAction`] to a composer buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatEdit {
    /// Updated full composer text (lines joined with `\n`).
    pub text: String,
    /// Updated cursor `(row, col)` in `char` coordinates.
    pub cursor: TextPos,
    /// Updated selection `(start, end)` in `char` coordinates, if any.
    pub selection: Option<(TextPos, TextPos)>,
}

/// Applies `action` to `lines` at `cursor` / `selection`, returning the updated text, cursor,
/// and selection.
///
/// Out-of-bounds coordinates and empty `lines` slices are clamped safely without panicking.
#[must_use]
pub fn apply_markdown_format(
    lines: &[String],
    cursor: TextPos,
    selection: Option<(TextPos, TextPos)>,
    action: MarkdownFormatAction,
) -> FormatEdit {
    let buf: Vec<String> = if lines.is_empty() {
        vec![String::new()]
    } else {
        lines.to_vec()
    };
    let cursor = clamp_pos(&buf, cursor);
    let selection = normalize_selection(&buf, selection);

    match action {
        MarkdownFormatAction::Bold => apply_inline_wrap(&buf, cursor, selection, "**"),
        MarkdownFormatAction::Italic => apply_inline_wrap(&buf, cursor, selection, "*"),
        MarkdownFormatAction::Strikethrough => apply_inline_wrap(&buf, cursor, selection, "~~"),
        MarkdownFormatAction::Code => apply_code(&buf, cursor, selection),
        MarkdownFormatAction::Link => apply_link(&buf, cursor, selection),
        MarkdownFormatAction::OrderedList => {
            apply_line_prefix(buf, cursor, selection, LinePrefixKind::Ordered)
        }
        MarkdownFormatAction::UnorderedList => {
            apply_line_prefix(buf, cursor, selection, LinePrefixKind::Unordered)
        }
        MarkdownFormatAction::Blockquote => {
            apply_line_prefix(buf, cursor, selection, LinePrefixKind::Blockquote)
        }
    }
}

pub(super) fn clamp_pos(lines: &[String], (row, col): TextPos) -> TextPos {
    let r = row.min(lines.len().saturating_sub(1));
    let c = col.min(lines[r].chars().count());
    (r, c)
}

fn normalize_selection(
    lines: &[String],
    selection: Option<(TextPos, TextPos)>,
) -> Option<(TextPos, TextPos)> {
    let (a, b) = selection?;
    let a = clamp_pos(lines, a);
    let b = clamp_pos(lines, b);
    if a == b {
        return None;
    }
    Some(if a <= b { (a, b) } else { (b, a) })
}

pub(super) fn pos_to_flat_char(lines: &[String], (row, col): TextPos) -> usize {
    let mut offset = 0usize;
    for line in lines.iter().take(row) {
        offset = offset.saturating_add(line.chars().count().saturating_add(1));
    }
    offset.saturating_add(col)
}

pub(super) fn flat_char_to_pos(text: &str, flat: usize) -> TextPos {
    let mut row = 0usize;
    let mut col = 0usize;
    for ch in text.chars().take(flat) {
        if ch == '\n' {
            row = row.saturating_add(1);
            col = 0;
        } else {
            col = col.saturating_add(1);
        }
    }
    (row, col)
}

pub(super) fn build_string_from_slices(slices: &[&[char]]) -> String {
    let cap: usize = slices.iter().map(|s| s.len()).sum();
    let mut out = String::with_capacity(cap);
    for slice in slices {
        for &ch in *slice {
            out.push(ch);
        }
    }
    out
}

fn count_stars_left(chars: &[char], idx: usize) -> usize {
    chars[..idx].iter().rev().take_while(|&&c| c == '*').count()
}

fn count_stars_right(chars: &[char], idx: usize) -> usize {
    chars[idx..].iter().take_while(|&&c| c == '*').count()
}

fn is_wrapped_outside(chars: &[char], start: usize, end: usize, delim: &str) -> bool {
    if delim == "*" {
        return count_stars_left(chars, start) % 2 == 1 && count_stars_right(chars, end) % 2 == 1;
    }
    let d: Vec<char> = delim.chars().collect();
    start >= d.len()
        && end.saturating_add(d.len()) <= chars.len()
        && chars[start - d.len()..start] == d[..]
        && chars[end..end + d.len()] == d[..]
}

fn is_wrapped_inside(chars: &[char], start: usize, end: usize, delim: &str) -> bool {
    let d: Vec<char> = delim.chars().collect();
    if end.saturating_sub(start) < d.len().saturating_mul(2) {
        return false;
    }
    if delim == "*" {
        let slice = &chars[start..end];
        let left = slice.iter().take_while(|&&c| c == '*').count();
        let right = slice.iter().rev().take_while(|&&c| c == '*').count();
        return left % 2 == 1 && right % 2 == 1;
    }
    chars[start..start + d.len()] == d[..] && chars[end - d.len()..end] == d[..]
}

fn apply_inline_wrap(
    lines: &[String],
    cursor: TextPos,
    selection: Option<(TextPos, TextPos)>,
    delim: &str,
) -> FormatEdit {
    let joined = lines.join("\n");
    let chars: Vec<char> = joined.chars().collect();
    let d_chars: Vec<char> = delim.chars().collect();
    let d_len = d_chars.len();

    let Some((sel_start, sel_end)) = selection else {
        let pos = pos_to_flat_char(lines, cursor);
        return toggle_empty_inline(&chars, pos, &d_chars, delim);
    };

    let start = pos_to_flat_char(lines, sel_start);
    let end = pos_to_flat_char(lines, sel_end);

    let (text, new_start, new_end) = if is_wrapped_outside(&chars, start, end, delim) {
        let text = build_string_from_slices(&[
            &chars[..start - d_len],
            &chars[start..end],
            &chars[end + d_len..],
        ]);
        (text, start - d_len, end - d_len)
    } else if is_wrapped_inside(&chars, start, end, delim) {
        let text = build_string_from_slices(&[
            &chars[..start],
            &chars[start + d_len..end - d_len],
            &chars[end..],
        ]);
        (text, start, end - d_len.saturating_mul(2))
    } else {
        let text = build_string_from_slices(&[
            &chars[..start],
            &d_chars,
            &chars[start..end],
            &d_chars,
            &chars[end..],
        ]);
        (text, start + d_len, end + d_len)
    };

    let start_pos = flat_char_to_pos(&text, new_start);
    let end_pos = flat_char_to_pos(&text, new_end);
    FormatEdit {
        text,
        cursor: end_pos,
        selection: (start_pos != end_pos).then_some((start_pos, end_pos)),
    }
}

fn toggle_empty_inline(chars: &[char], pos: usize, d_chars: &[char], delim: &str) -> FormatEdit {
    let d_len = d_chars.len();
    if is_wrapped_outside(chars, pos, pos, delim) {
        let text = build_string_from_slices(&[&chars[..pos - d_len], &chars[pos + d_len..]]);
        let cursor = flat_char_to_pos(&text, pos - d_len);
        return FormatEdit {
            text,
            cursor,
            selection: None,
        };
    }
    let text = build_string_from_slices(&[&chars[..pos], d_chars, d_chars, &chars[pos..]]);
    let cursor = flat_char_to_pos(&text, pos + d_len);
    FormatEdit {
        text,
        cursor,
        selection: None,
    }
}

fn apply_code(
    lines: &[String],
    cursor: TextPos,
    selection: Option<(TextPos, TextPos)>,
) -> FormatEdit {
    if let Some((start, end)) = selection {
        if start.0 < end.0 {
            return apply_fenced_code(lines, start, end);
        }
        if start.1 == 0
            && end.1 == lines[end.0].chars().count()
            && let Some(edit) = try_unwrap_outer_fence(lines, start, end, end.0)
        {
            return edit;
        }
    }
    apply_inline_wrap(lines, cursor, selection, "`")
}

fn apply_link(
    lines: &[String],
    cursor: TextPos,
    selection: Option<(TextPos, TextPos)>,
) -> FormatEdit {
    let joined = lines.join("\n");
    let chars: Vec<char> = joined.chars().collect();

    let Some((sel_start, sel_end)) = selection else {
        let pos = pos_to_flat_char(lines, cursor);
        let template: Vec<char> = "[](url)".chars().collect();
        let text = build_string_from_slices(&[&chars[..pos], &template, &chars[pos..]]);
        let new_cursor = flat_char_to_pos(&text, pos + 1);
        return FormatEdit {
            text,
            cursor: new_cursor,
            selection: None,
        };
    };

    let f_start = pos_to_flat_char(lines, sel_start);
    let f_end = pos_to_flat_char(lines, sel_end);
    let selected: String = chars[f_start..f_end].iter().collect();
    let trimmed = selected.trim();

    if is_http_url(trimmed) {
        let replacement: Vec<char> = format!("[]({trimmed})").chars().collect();
        let text = build_string_from_slices(&[&chars[..f_start], &replacement, &chars[f_end..]]);
        let new_cursor = flat_char_to_pos(&text, f_start + 1);
        return FormatEdit {
            text,
            cursor: new_cursor,
            selection: None,
        };
    }

    let replacement: Vec<char> = format!("[{selected}](url)").chars().collect();
    let url_start = f_start + 1 + (f_end - f_start) + 2;
    let url_end = url_start + 3;
    let text = build_string_from_slices(&[&chars[..f_start], &replacement, &chars[f_end..]]);
    let url_start_pos = flat_char_to_pos(&text, url_start);
    let url_end_pos = flat_char_to_pos(&text, url_end);
    FormatEdit {
        text,
        cursor: url_end_pos,
        selection: Some((url_start_pos, url_end_pos)),
    }
}
