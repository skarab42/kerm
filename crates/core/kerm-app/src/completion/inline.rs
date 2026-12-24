//! UI-agnostic inline `@mention`, `:emoji:`, and `~channel` token detection and cycle state primitives.

/// Minimum number of query characters after `:` before `:emoji:` autocomplete triggers.
pub const MIN_EMOJI_QUERY_LEN: usize = 2;

/// Trigger kind for an inline composer autocomplete token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineTriggerKind {
    /// `@mention` trigger (activates at 0+ query characters).
    Mention,
    /// `:emoji:` trigger (activates at 2+ query characters).
    Emoji,
    /// `~channel` trigger (activates at 0+ query characters; ignores `~~` strikethrough).
    Channel,
    /// Search-bar operator completion (`from:`, `in:`, `on:`, `ext:`, etc.).
    SearchOperator,
}

/// Active inline token under the composer cursor on a single line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineToken<'a> {
    /// Whether the token was triggered by `@`, `:`, or `~`.
    pub kind: InlineTriggerKind,
    /// Zero-based character index of `@`, `:`, or `~` on the cursor's line.
    pub start_char: usize,
    /// Zero-based character index of the cursor on the line.
    pub end_char: usize,
    /// Substring immediately after `@`, `:`, or `~` up to the cursor.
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

    /// Returns the active cycled token when `(row, col, line)` still matches the last cycled
    /// insertion.
    #[must_use]
    pub fn active_token_for(&self, row: usize, col: usize, line: &str) -> Option<InlineToken<'_>> {
        let active = self.matching_cycle(row, col, line)?;
        Some(InlineToken {
            kind: active.kind,
            start_char: active.start_char,
            end_char: active.end_char,
            query: &active.query,
        })
    }

    /// Returns the last inserted completion string when `(row, col, line)` still matches the cycle
    /// session.
    #[must_use]
    pub fn current_inserted_for(&self, row: usize, col: usize, line: &str) -> Option<&str> {
        self.matching_cycle(row, col, line)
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

    fn matching_cycle(&self, row: usize, col: usize, line: &str) -> Option<&ActiveInlineCycle> {
        let active = self.active.as_ref()?;
        if active.row != row || active.end_char != col {
            return None;
        }
        let slice = char_range_slice(line, active.start_char, active.end_char)?;
        (slice == active.inserted).then_some(active)
    }
}

/// Detects an inline `@mention`, `:emoji:`, or `~channel` token ending at `cursor_col`
/// (zero-based char index).
///
/// Scans backward from `cursor_col` until whitespace or start-of-line:
/// - `@mention`: starts with `@` preceded by whitespace or start-of-line; query characters must
///   satisfy Unicode alphanumeric or `.` / `_` / `-` (so emails like `alice@example.com` do not
///   trigger). Triggers at 0+ query characters.
/// - `:emoji:`: starts with `:` preceded by whitespace or start-of-line; query characters must
///   satisfy ASCII alphanumeric or `_` / `+` / `-` (so URLs, timestamps, emoticons, and closed
///   `:rocket:` tokens do not trigger). Triggers at 2+ query characters.
/// - `~channel`: starts with `~` preceded by whitespace or start-of-line; ignores `~~` (GFM
///   strikethrough) and allows alphanumeric or `-` / `_` / `.`. Triggers at 0+ query characters.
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
        '~' => {
            let query = &token[1..];
            (!query.starts_with('~') && is_valid_channel_query(query)).then_some(InlineToken {
                kind: InlineTriggerKind::Channel,
                start_char,
                end_char,
                query,
            })
        }
        _ => None,
    }
}

/// Maps a zero-based character column `char_col` in `line` to `(clamped_char_col, byte_offset)`.
#[must_use]
pub fn char_col_to_byte(line: &str, char_col: usize) -> (usize, usize) {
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
        .all(|ch| ch.is_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

fn is_valid_emoji_query(query: &str) -> bool {
    query
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
}

fn is_valid_channel_query(query: &str) -> bool {
    query
        .chars()
        .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

#[cfg(test)]
mod tests {
    use super::{
        InlineCycleState, InlineToken, InlineTriggerKind, char_col_to_byte, detect_inline_token,
    };

    #[test]
    fn char_col_to_byte_handles_ascii_multibyte_and_clamping() {
        let line = "hé🚀 ok";
        assert_eq!(char_col_to_byte(line, 0), (0, 0));
        assert_eq!(char_col_to_byte(line, 1), (1, 1));
        assert_eq!(char_col_to_byte(line, 2), (2, 3));
        assert_eq!(char_col_to_byte(line, 3), (3, 7));
        assert_eq!(char_col_to_byte(line, 99), (6, line.len()));
    }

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

    fn channel(start_char: usize, end_char: usize, query: &str) -> InlineToken<'_> {
        InlineToken {
            kind: InlineTriggerKind::Channel,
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
    fn detect_mention_allows_unicode_accented_queries_and_still_rejects_emails() {
        assert_eq!(detect_inline_token("@rené", 5), Some(mention(0, 5, "rené")));
        assert_eq!(
            detect_inline_token("hi @héloïse", 11),
            Some(mention(3, 11, "héloïse"))
        );
        assert_eq!(
            detect_inline_token("bonjour @françois!", 17),
            Some(mention(8, 17, "françois"))
        );
        assert_eq!(
            detect_inline_token("Café 🚀 @rené", 12),
            Some(mention(7, 12, "rené"))
        );

        // Non-triggers with Unicode
        assert_eq!(detect_inline_token("rené@example.com", 16), None);
        assert_eq!(detect_inline_token("@rené@bar", 9), None);
        assert_eq!(detect_inline_token("@rené!", 6), None);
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
        assert_eq!(detect_inline_token("https://example", 15), None);
        assert_eq!(detect_inline_token("12:30", 5), None);
        assert_eq!(detect_inline_token("12:30:45", 8), None);
        assert_eq!(detect_inline_token("::foo", 5), None);
    }

    #[test]
    fn detect_channel_triggers_at_zero_plus_chars_and_ignores_strikethrough() {
        assert_eq!(detect_inline_token("~", 1), Some(channel(0, 1, "")));
        assert_eq!(detect_inline_token("~gen", 4), Some(channel(0, 4, "gen")));
        assert_eq!(
            detect_inline_token("see ~dev-ops_1.alpha", 20),
            Some(channel(4, 20, "dev-ops_1.alpha"))
        );
        assert_eq!(
            detect_inline_token("see ~dev-ops later", 12),
            Some(channel(4, 12, "dev-ops"))
        );
        assert_eq!(
            detect_inline_token("voir ~gén", 9),
            Some(channel(5, 9, "gén"))
        );

        // Non-triggers: GFM strikethrough, embedded tilde, cursor at 0, trailing space
        assert_eq!(detect_inline_token("~~", 2), None);
        assert_eq!(detect_inline_token("~~strike", 8), None);
        assert_eq!(detect_inline_token("~~strike~~", 10), None);
        assert_eq!(detect_inline_token("see ~~strike", 12), None);
        assert_eq!(detect_inline_token("~foo~bar", 8), None);
        assert_eq!(detect_inline_token("foo~bar", 7), None);
        assert_eq!(detect_inline_token("~gen", 0), None);
        assert_eq!(detect_inline_token("~gen ", 5), None);
    }

    #[test]
    fn detect_handles_multibyte_unicode_before_trigger() {
        let line = "Héllo 🚀 @al";
        // H(0) é(1) l(2) l(3) o(4) ' '(5) 🚀(6) ' '(7) @(8) a(9) l(10) -> cursor at 11
        assert_eq!(detect_inline_token(line, 11), Some(mention(8, 11, "al")));

        let emoji_line = "Café :roc";
        // C(0) a(1) f(2) é(3) ' '(4) :(5) r(6) o(7) c(8) -> cursor at 9
        assert_eq!(detect_inline_token(emoji_line, 9), Some(emoji(5, 9, "roc")));

        let channel_line = "Café 🚀 ~gen";
        // C(0) a(1) f(2) é(3) ' '(4) 🚀(5) ' '(6) ~(7) g(8) e(9) n(10) -> cursor at 11
        assert_eq!(
            detect_inline_token(channel_line, 11),
            Some(channel(7, 11, "gen"))
        );
    }

    #[test]
    fn inline_cycle_state_tracks_and_invalidates_active_cycle() {
        let mut cycle = InlineCycleState::default();
        let token = InlineToken {
            kind: InlineTriggerKind::Mention,
            start_char: 3,
            end_char: 6,
            query: "al",
        };

        cycle.record(1, token, "@alice ".to_owned());
        let line = "hi @alice ";
        assert_eq!(cycle.current_inserted_for(1, 10, line), Some("@alice "));
        assert_eq!(
            cycle.active_token_for(1, 10, line),
            Some(InlineToken {
                kind: InlineTriggerKind::Mention,
                start_char: 3,
                end_char: 10,
                query: "al",
            })
        );

        // Wrong row, cursor col, or edited line invalidates the match.
        assert_eq!(cycle.active_token_for(0, 10, line), None);
        assert_eq!(cycle.active_token_for(1, 9, line), None);
        assert_eq!(cycle.active_token_for(1, 10, "hi @other "), None);

        // Recording next candidate preserves original query.
        if let Some(active) = cycle.active_token_for(1, 10, line) {
            let next_token = InlineToken {
                kind: active.kind,
                start_char: active.start_char,
                end_char: active.end_char,
                query: "al",
            };
            cycle.record(1, next_token, "@alex ".to_owned());
        }
        assert_eq!(
            cycle.current_inserted_for(1, 9, "hi @alex "),
            Some("@alex ")
        );

        cycle.clear();
        assert_eq!(cycle.active_token_for(1, 9, "hi @alex "), None);
    }
}
