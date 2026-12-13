//! Inline `@mention` and `:emoji:` token detection, replacement, and `Tab` cycling primitives.

use ratatui_textarea::{CursorMove, TextArea};

use super::{SlashCompletion, next_completion, prev_completion};
use crate::components::composer::{ComposerStyle, configure_composer_textarea};

/// Minimum number of query characters after `:` before `:emoji:` autocomplete triggers.
pub const MIN_EMOJI_QUERY_LEN: usize = 2;

/// Trigger kind for an inline composer autocomplete token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineTriggerKind {
    /// `@mention` trigger (activates at 0+ query characters).
    Mention,
    /// `:emoji:` trigger (activates at 2+ query characters).
    Emoji,
}

/// Active inline token under the composer cursor on a single line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineToken<'a> {
    /// Whether the token was triggered by `@` or `:`.
    pub kind: InlineTriggerKind,
    /// Zero-based character index of `@` or `:` on the cursor's line.
    pub start_char: usize,
    /// Zero-based character index of the cursor on the line.
    pub end_char: usize,
    /// Substring immediately after `@` or `:` up to the cursor.
    pub query: &'a str,
}

/// Tracks an active `Tab` / `Shift+Tab` inline completion cycle so repeated `Tab` presses
/// cycle through candidates for the original query even after inserting a trailing space.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InlineCycleState {
    active: Option<ActiveInlineCycle>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ActiveInlineCycle {
    row: usize,
    start_char: usize,
    end_char: usize,
    kind: InlineTriggerKind,
    query: String,
    inserted: String,
}

impl InlineCycleState {
    /// Clears any active inline `Tab` cycling session.
    pub fn clear(&mut self) {
        self.active = None;
    }

    /// Returns the active cycled token when `textarea` still matches the last cycled insertion.
    #[must_use]
    pub fn active_token(&self, textarea: &TextArea<'_>) -> Option<InlineToken<'_>> {
        let active = self.matching_cycle(textarea)?;
        Some(InlineToken {
            kind: active.kind,
            start_char: active.start_char,
            end_char: active.end_char,
            query: &active.query,
        })
    }

    /// Returns the last inserted completion string when the cycle session still matches `textarea`.
    #[must_use]
    pub fn current_inserted(&self, textarea: &TextArea<'_>) -> Option<&str> {
        self.matching_cycle(textarea)
            .map(|active| active.inserted.as_str())
    }

    /// Records a newly inserted inline completion so subsequent `Tab` presses can keep cycling.
    pub fn record(&mut self, row: usize, token: InlineToken<'_>, inserted: String) {
        let end_char = token.start_char.saturating_add(inserted.chars().count());
        self.active = Some(ActiveInlineCycle {
            row,
            start_char: token.start_char,
            end_char,
            kind: token.kind,
            query: token.query.to_owned(),
            inserted,
        });
    }

    fn matching_cycle(&self, textarea: &TextArea<'_>) -> Option<&ActiveInlineCycle> {
        let active = self.active.as_ref()?;
        let cursor = textarea.cursor();
        let (row, col) = (cursor.0, cursor.1);
        if active.row != row || active.end_char != col {
            return None;
        }
        let line = textarea.lines().get(row)?;
        let slice = char_range_slice(line, active.start_char, active.end_char)?;
        (slice == active.inserted).then_some(active)
    }
}

/// Resolves the active inline token for `textarea`, preferring an active `Tab` cycle session
/// before scanning the text immediately before the cursor.
#[must_use]
pub fn active_inline_token<'a>(
    textarea: &'a TextArea<'_>,
    cycle: &'a InlineCycleState,
) -> Option<InlineToken<'a>> {
    if let Some(token) = cycle.active_token(textarea) {
        return Some(token);
    }
    let cursor = textarea.cursor();
    let (row, col) = (cursor.0, cursor.1);
    let line = textarea.lines().get(row)?;
    detect_inline_token(line, col)
}

/// Detects an inline `@mention` or `:emoji:` token ending at `cursor_col` (zero-based char index).
///
/// Scans backward from `cursor_col` until whitespace or start-of-line:
/// - `@mention`: starts with `@` preceded by whitespace or start-of-line; query characters must
///   satisfy ASCII alphanumeric or `.` / `_` / `-` (so emails like `alice@example.com` do not
///   trigger). Triggers at 0+ query characters.
/// - `:emoji:`: starts with `:` preceded by whitespace or start-of-line; query characters must
///   satisfy ASCII alphanumeric or `_` / `+` / `-` (so URLs, timestamps, emoticons, and closed
///   `:rocket:` tokens do not trigger). Triggers at 2+ query characters.
#[must_use]
pub fn detect_inline_token(line: &str, cursor_col: usize) -> Option<InlineToken<'_>> {
    if cursor_col == 0 {
        return None;
    }
    let (end_char, end_byte) = char_col_to_byte(line, cursor_col);
    let prefix = &line[..end_byte];
    let token_start_byte = prefix
        .char_indices()
        .rev()
        .find(|&(_, ch)| ch.is_whitespace())
        .map_or(0, |(idx, ch)| idx + ch.len_utf8());
    if token_start_byte >= end_byte {
        return None;
    }

    let token = &prefix[token_start_byte..end_byte];
    let start_char = end_char.saturating_sub(token.chars().count());
    let mut chars = token.chars();
    match chars.next()? {
        '@' => {
            let query = &token[1..];
            is_valid_mention_query(query).then_some(InlineToken {
                kind: InlineTriggerKind::Mention,
                start_char,
                end_char,
                query,
            })
        }
        ':' => {
            let query = &token[1..];
            (query.len() >= MIN_EMOJI_QUERY_LEN && is_valid_emoji_query(query)).then_some(
                InlineToken {
                    kind: InlineTriggerKind::Emoji,
                    start_char,
                    end_char,
                    query,
                },
            )
        }
        _ => None,
    }
}

/// Replaces characters `[start_char..end_char]` on the cursor's current row with `replacement`,
/// preserving all other lines and surrounding text, and positions the cursor right after
/// `replacement`.
pub fn replace_inline_token(
    textarea: &mut TextArea<'static>,
    style: ComposerStyle<'_>,
    start_char: usize,
    end_char: usize,
    replacement: &str,
) {
    let row = textarea.cursor().0;
    let mut lines = textarea.lines().to_vec();
    if let Some(line) = lines.get_mut(row) {
        let (clamped_start, start_byte) = char_col_to_byte(line, start_char);
        let (_, end_byte) = char_col_to_byte(line, end_char.max(clamped_start));
        line.replace_range(start_byte..end_byte, replacement);
    }

    let mut fresh = TextArea::new(lines);
    configure_composer_textarea(&mut fresh, style);
    let target_col = start_char.saturating_add(replacement.chars().count());
    let jump_row = u16::try_from(row).unwrap_or(u16::MAX);
    let jump_col = u16::try_from(target_col).unwrap_or(u16::MAX);
    fresh.move_cursor(CursorMove::Jump(jump_row, jump_col));
    *textarea = fresh;
}

/// Applies `Tab` (`reverse = false`) or `Shift+Tab` (`reverse = true`) inline completion on the
/// cursor's current row, updating `cycle` so repeated `Tab` presses cycle through `completions`.
pub fn apply_inline_tab_completion(
    textarea: &mut TextArea<'static>,
    style: ComposerStyle<'_>,
    cycle: &mut InlineCycleState,
    completions: &[SlashCompletion],
    reverse: bool,
) -> bool {
    let Some(token) = active_inline_token(textarea, cycle) else {
        return false;
    };
    let current = cycle.current_inserted(textarea).unwrap_or("");
    let replacement = if reverse {
        prev_completion(current, completions)
    } else {
        next_completion(current, completions)
    };
    let Some(replacement) = replacement else {
        return false;
    };

    let row = textarea.cursor().0;
    let start_char = token.start_char;
    let end_char = token.end_char;
    let kind = token.kind;
    let query = token.query.to_owned();
    let inserted = replacement.to_owned();

    replace_inline_token(textarea, style, start_char, end_char, &inserted);
    cycle.record(
        row,
        InlineToken {
            kind,
            start_char,
            end_char,
            query: &query,
        },
        inserted,
    );
    true
}

pub(crate) fn char_col_to_byte(line: &str, char_col: usize) -> (usize, usize) {
    for (idx, (byte_idx, _)) in line.char_indices().enumerate() {
        if idx == char_col {
            return (idx, byte_idx);
        }
    }
    (line.chars().count(), line.len())
}

fn char_range_slice(line: &str, start_char: usize, end_char: usize) -> Option<&str> {
    if start_char > end_char {
        return None;
    }
    let (actual_start, start_byte) = char_col_to_byte(line, start_char);
    let (actual_end, end_byte) = char_col_to_byte(line, end_char);
    if actual_start != start_char || actual_end != end_char {
        return None;
    }
    line.get(start_byte..end_byte)
}

fn is_valid_mention_query(query: &str) -> bool {
    query
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

fn is_valid_emoji_query(query: &str) -> bool {
    query
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '+' | '-'))
}

#[cfg(test)]
mod tests;
