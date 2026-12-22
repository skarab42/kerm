//! Lightweight `CommonMark` block/inline code and URL range scanner shared across text formatters.

mod tokens;

use std::ops::Range;

pub use self::tokens::{ChatTokenKind, ChatTokenMatch, find_chat_tokens};
use crate::url::find_any_url_ranges;

/// Classification of a single line within a multiline Markdown document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineCodeKind {
    /// Opening fence, closing fence, or body line of a fenced code block.
    FencedCode,
    /// Line belonging to an indented code block (4+ spaces or leading tab after a blank line).
    IndentedCode,
    /// Whitespace-only blank line.
    Blank,
    /// Regular non-code-block content line.
    Normal,
}

/// Stateful line-by-line tracker for fenced and indented `CommonMark` code blocks.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CodeBlockTracker {
    active_fence: Option<(char, usize)>,
    after_non_blank: bool,
    in_indented_code: bool,
}

impl CodeBlockTracker {
    /// Returns `true` when the tracker is currently inside a fenced code block.
    #[must_use]
    pub const fn is_in_fenced_code(&self) -> bool {
        self.active_fence.is_some()
    }

    /// Advances the tracker by one line and returns its [`LineCodeKind`].
    pub fn step_line(&mut self, line: &str) -> LineCodeKind {
        if let Some((fence_char, fence_len)) = self.active_fence {
            if is_closing_fence(line, fence_char, fence_len) {
                self.active_fence = None;
                self.after_non_blank = true;
            }
            return LineCodeKind::FencedCode;
        }
        if let Some(fence) = parse_opening_fence(line) {
            self.active_fence = Some(fence);
            self.after_non_blank = true;
            self.in_indented_code = false;
            return LineCodeKind::FencedCode;
        }
        if line.trim().is_empty() {
            self.after_non_blank = false;
            self.in_indented_code = false;
            return LineCodeKind::Blank;
        }
        if (!self.after_non_blank || self.in_indented_code) && is_indented_code_line(line) {
            self.in_indented_code = true;
            self.after_non_blank = true;
            return LineCodeKind::IndentedCode;
        }
        self.after_non_blank = true;
        self.in_indented_code = false;
        LineCodeKind::Normal
    }
}

/// Strips up to 3 leading ASCII spaces from `line`, returning `None` if 4+ spaces lead.
#[must_use]
pub fn strip_up_to_three_spaces(line: &str) -> Option<&str> {
    let spaces = line.bytes().take_while(|&b| b == b' ').count();
    (spaces <= 3).then(|| &line[spaces..])
}

/// Parses a `CommonMark` opening code fence (` ``` ` or `~~~`), returning `(fence_char, len)`.
#[must_use]
pub fn parse_opening_fence(line: &str) -> Option<(char, usize)> {
    let rest = strip_up_to_three_spaces(line)?;
    let fence_char = rest.chars().next()?;
    if !matches!(fence_char, '`' | '~') {
        return None;
    }
    let fence_len = rest.bytes().take_while(|&b| b == fence_char as u8).count();
    if fence_len < 3 {
        return None;
    }
    if fence_char == '`' && rest[fence_len..].contains('`') {
        return None;
    }
    Some((fence_char, fence_len))
}

/// Returns `true` if `line` is a valid closing fence matching `(fence_char, min_len)`.
#[must_use]
pub fn is_closing_fence(line: &str, fence_char: char, min_len: usize) -> bool {
    let Some(rest) = strip_up_to_three_spaces(line) else {
        return false;
    };
    let fence_len = rest.bytes().take_while(|&b| b == fence_char as u8).count();
    fence_len >= min_len && rest[fence_len..].trim().is_empty()
}

/// Returns `true` if `line` starts with 4 spaces or a tab (indented code block).
#[must_use]
pub fn is_indented_code_line(line: &str) -> bool {
    line.starts_with("    ") || line.starts_with('\t')
}

/// Returns sorted, non-overlapping byte ranges of inline code spans (`` `...` ``) and URLs in
/// `text` that must be skipped by inline text transformations.
#[must_use]
pub fn excluded_inline_ranges(text: &str) -> Vec<Range<usize>> {
    let code_ranges = find_inline_code_ranges(text);
    let url_ranges = find_any_url_ranges(text);
    merge_ranges(code_ranges, url_ranges)
}

/// Returns `true` when `bytes[idx]` is preceded by an odd number of ASCII backslashes (`\`).
#[must_use]
pub fn is_escaped_at(bytes: &[u8], idx: usize) -> bool {
    bytes[..idx]
        .iter()
        .rev()
        .take_while(|&&b| b == b'\\')
        .count()
        % 2
        == 1
}

/// Returns sorted, non-overlapping byte ranges of inline code spans (`` `...` ``) in `text`.
#[must_use]
pub fn find_inline_code_ranges(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    let mut idx = 0;

    while idx < bytes.len() {
        if bytes[idx] != b'`' || is_escaped_at(bytes, idx) {
            idx += 1;
            continue;
        }
        let open_len = count_backticks(bytes, idx);
        if let Some(close_end) = find_matching_backtick_run(bytes, idx + open_len, open_len) {
            ranges.push(idx..close_end);
            idx = close_end;
        } else {
            idx += open_len;
        }
    }
    ranges
}

fn count_backticks(bytes: &[u8], start: usize) -> usize {
    bytes[start..].iter().take_while(|&&b| b == b'`').count()
}

fn find_matching_backtick_run(bytes: &[u8], mut idx: usize, target_len: usize) -> Option<usize> {
    while idx < bytes.len() {
        if bytes[idx] != b'`' {
            idx += 1;
            continue;
        }
        let run = count_backticks(bytes, idx);
        if run == target_len {
            return Some(idx + run);
        }
        idx += run;
    }
    None
}

fn merge_ranges(mut primary: Vec<Range<usize>>, secondary: Vec<Range<usize>>) -> Vec<Range<usize>> {
    for range in secondary {
        if !primary
            .iter()
            .any(|existing| existing.contains(&range.start))
        {
            primary.push(range);
        }
    }
    primary.sort_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(primary.len());
    for range in primary {
        if let Some(last) = merged.last_mut()
            && range.start <= last.end
        {
            last.end = last.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    merged
}
