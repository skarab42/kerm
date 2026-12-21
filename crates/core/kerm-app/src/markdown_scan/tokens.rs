//! Inline chat token scanner for `@mention`, `#hashtag`, and `~channel` highlighting.

use std::ops::Range;

/// Kind of inline chat token matched by [`find_chat_tokens`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatTokenKind {
    /// User or broadcast mention (`@alice`, `@all`, `@channel`, `@here`).
    Mention {
        /// `true` when the handle is a broadcast mention (`all`, `channel`, or `here`).
        is_broadcast: bool,
    },
    /// Topic hashtag (`#rust`, `#release-2026`, `#v1.0`).
    Hashtag,
    /// Channel reference (`~general`, `~dev-ops`, `~town_square`).
    Channel,
}

/// Byte range and [`ChatTokenKind`] for a single inline chat token match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatTokenMatch {
    /// Byte range within the input `&str` (including the leading sigil).
    pub range: Range<usize>,
    /// Matched token classification.
    pub kind: ChatTokenKind,
}

/// Scans `text` for non-overlapping `@mention`, `#hashtag`, and `~channel` tokens, returning
/// matches in ascending byte-offset order.
#[must_use]
pub fn find_chat_tokens(text: &str) -> Vec<ChatTokenMatch> {
    let mut out = Vec::new();
    let mut idx = 0_usize;

    while idx < text.len() {
        let Some(ch) = text[idx..].chars().next() else {
            break;
        };
        if matches!(ch, '@' | '#' | '~')
            && has_valid_preceding_boundary(text, idx, ch)
            && let Some((end, kind)) = scan_token_at(text, idx, ch)
        {
            out.push(ChatTokenMatch {
                range: idx..end,
                kind,
            });
            idx = end;
            continue;
        }
        idx += ch.len_utf8();
    }

    out
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn has_valid_preceding_boundary(text: &str, idx: usize, sigil: char) -> bool {
    let mut prev_chars = text[..idx].chars().rev();
    let Some(prev) = prev_chars.next() else {
        return true;
    };
    if is_word_char(prev) || prev == sigil {
        return false;
    }
    if sigil == '@' && matches!(prev, '.' | '-') {
        return !prev_chars.next().is_some_and(is_word_char);
    }
    true
}

fn scan_token_at(text: &str, start: usize, sigil: char) -> Option<(usize, ChatTokenKind)> {
    let body_start = start + sigil.len_utf8();
    let rest = &text[body_start..];
    match sigil {
        '@' => {
            let body = scan_trimmed_body(
                rest,
                char::is_alphanumeric,
                |ch| ch.is_alphanumeric() || matches!(ch, '.' | '_' | '-'),
                &['.', '-'],
                1,
            )?;
            let is_broadcast = body.eq_ignore_ascii_case("all")
                || body.eq_ignore_ascii_case("channel")
                || body.eq_ignore_ascii_case("here");
            Some((
                body_start + body.len(),
                ChatTokenKind::Mention { is_broadcast },
            ))
        }
        '#' => {
            let body = scan_trimmed_body(
                rest,
                char::is_alphabetic,
                |ch| ch.is_alphanumeric() || matches!(ch, '_' | '-' | '.'),
                &['.', '-'],
                2,
            )?;
            Some((body_start + body.len(), ChatTokenKind::Hashtag))
        }
        '~' => {
            let body = scan_trimmed_body(
                rest,
                |ch| ch.is_ascii_alphanumeric(),
                |ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'),
                &['-'],
                1,
            )?;
            Some((body_start + body.len(), ChatTokenKind::Channel))
        }
        _ => None,
    }
}

fn scan_trimmed_body<'a>(
    rest: &'a str,
    first_pred: impl Fn(char) -> bool,
    body_pred: impl Fn(char) -> bool,
    trim_chars: &[char],
    min_chars: usize,
) -> Option<&'a str> {
    let first = rest.chars().next()?;
    if !first_pred(first) {
        return None;
    }
    let mut len = 0_usize;
    for ch in rest.chars() {
        if body_pred(ch) {
            len += ch.len_utf8();
        } else {
            break;
        }
    }
    if rest[len..].chars().next().is_some_and(is_word_char) {
        return None;
    }
    let body = rest[..len].trim_end_matches(trim_chars);
    (body.chars().count() >= min_chars).then_some(body)
}

#[cfg(test)]
mod tests {
    use super::{ChatTokenKind, find_chat_tokens};

    fn matched_slices(text: &str) -> Vec<(&str, ChatTokenKind)> {
        find_chat_tokens(text)
            .into_iter()
            .map(|m| (&text[m.range], m.kind))
            .collect()
    }

    #[test]
    fn matches_user_mentions_and_broadcast_mentions_case_insensitively() {
        assert_eq!(
            matched_slices("Hi @alice, @ALL, @Channel, @HeRe, and @bob.smith_2!"),
            vec![
                (
                    "@alice",
                    ChatTokenKind::Mention {
                        is_broadcast: false
                    }
                ),
                ("@ALL", ChatTokenKind::Mention { is_broadcast: true }),
                ("@Channel", ChatTokenKind::Mention { is_broadcast: true }),
                ("@HeRe", ChatTokenKind::Mention { is_broadcast: true }),
                (
                    "@bob.smith_2",
                    ChatTokenKind::Mention {
                        is_broadcast: false
                    }
                ),
            ]
        );
    }

    #[test]
    fn trims_trailing_periods_and_hyphens_without_dropping_underscores() {
        assert_eq!(
            matched_slices(
                "hi @alice. ping @bob- and @carol_! see #rust. #v1.0- ~general- ~dev_ops"
            ),
            vec![
                (
                    "@alice",
                    ChatTokenKind::Mention {
                        is_broadcast: false
                    }
                ),
                (
                    "@bob",
                    ChatTokenKind::Mention {
                        is_broadcast: false
                    }
                ),
                (
                    "@carol_",
                    ChatTokenKind::Mention {
                        is_broadcast: false
                    }
                ),
                ("#rust", ChatTokenKind::Hashtag),
                ("#v1.0", ChatTokenKind::Hashtag),
                ("~general", ChatTokenKind::Channel),
                ("~dev_ops", ChatTokenKind::Channel),
            ]
        );
    }

    #[test]
    fn matches_hashtags_and_channels_with_valid_punctuation_boundaries() {
        assert_eq!(
            matched_slices("(#rust) [#ops] #release-2026 #v1.0 (~general) ~dev-ops ~town_square"),
            vec![
                ("#rust", ChatTokenKind::Hashtag),
                ("#ops", ChatTokenKind::Hashtag),
                ("#release-2026", ChatTokenKind::Hashtag),
                ("#v1.0", ChatTokenKind::Hashtag),
                ("~general", ChatTokenKind::Channel),
                ("~dev-ops", ChatTokenKind::Channel),
                ("~town_square", ChatTokenKind::Channel),
            ]
        );
    }

    #[test]
    fn rejects_emails_double_sigils_strikethrough_short_or_numeric_hashtags_and_midword_tokens() {
        let cases = [
            "alice@example.com",
            "a.b@example.com",
            "foo.@example.com",
            "foo-@example.com",
            "@@alice",
            "##heading",
            "~~strike~~",
            "~~not-a-channel",
            "#123 #1 #a #a. #a-",
            "foo#bar foo_#bar foo~bar foo_~bar",
            "@ # ~ @. #. ~-",
        ];
        for input in cases {
            assert_eq!(
                matched_slices(input),
                Vec::new(),
                "expected no matches for {input:?}"
            );
        }
    }

    #[test]
    fn handles_multibyte_utf8_and_unicode_identifiers() {
        let text = "Café 🚀 @élodie et #été-2026 dans ~général? non ~general 🎉";
        assert_eq!(
            matched_slices(text),
            vec![
                (
                    "@élodie",
                    ChatTokenKind::Mention {
                        is_broadcast: false
                    }
                ),
                ("#été-2026", ChatTokenKind::Hashtag),
                ("~general", ChatTokenKind::Channel),
            ]
        );
    }
}
