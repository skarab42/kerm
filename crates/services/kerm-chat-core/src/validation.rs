//! Pure, UI-agnostic post length validation and broadcast mention detection helpers.

use kerm_chat_api::models::channel::ChannelType;

/// Default Mattermost / Infomaniak kChat maximum post length in Unicode characters (`MaxPostSize`).
pub const DEFAULT_MAX_POST_SIZE: usize = 16_383;

/// Remaining-character threshold (inclusive) at which the composer displays a live length warning.
pub const POST_LENGTH_WARNING_REMAINING: usize = 500;

/// Minimum channel member count (inclusive) requiring confirmation before sending a broadcast
/// mention (`@all`, `@channel`, `@here`) in a public or private channel.
pub const NOTIFY_ALL_MEMBERS_THRESHOLD: u64 = 5;

/// Channel-wide broadcast mention handle recognized by Mattermost / Infomaniak kChat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BroadcastMention {
    /// `@all`
    All,
    /// `@channel`
    Channel,
    /// `@here`
    Here,
}

impl BroadcastMention {
    /// Returns the canonical lowercase handle string (`"@all"`, `"@channel"`, or `"@here"`).
    #[must_use]
    pub const fn as_handle(self) -> &'static str {
        const HANDLES: [&str; 3] = ["@all", "@channel", "@here"];
        HANDLES[self as usize]
    }
}

/// Formats detected broadcast mentions as a comma-separated handle string (e.g. `"@channel, @here"`).
#[must_use]
pub fn format_broadcast_mentions(mentions: &[BroadcastMention]) -> String {
    mentions
        .iter()
        .map(|m| m.as_handle())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Returns `true` when sending a broadcast mention in a channel of `channel_type` with
/// `member_count` members requires user confirmation.
#[must_use]
pub const fn channel_requires_broadcast_confirm(
    channel_type: ChannelType,
    member_count: u64,
) -> bool {
    matches!(channel_type, ChannelType::Public | ChannelType::Private)
        && member_count >= NOTIFY_ALL_MEMBERS_THRESHOLD
}

/// Detects `@all`, `@channel`, and `@here` broadcast mentions in `text`.
///
/// Matches case-insensitively and deduplicates in order of first appearance while ignoring fenced
/// code blocks, inline code spans, email addresses, and partial identifier prefixes.
#[must_use]
pub fn detect_broadcast_mentions(text: &str) -> Vec<BroadcastMention> {
    let prose = strip_fenced_code_blocks(text);
    let mut found = Vec::new();
    scan_prose_for_broadcast_mentions(&prose, &mut found);
    found
}

fn strip_fenced_code_blocks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut open_fence: Option<(u8, usize)> = None;

    for line in text.split_inclusive('\n') {
        let stripped = line.trim_end_matches(['\r', '\n']);
        if let Some((fence_byte, fence_len)) = open_fence {
            if is_closing_fence(stripped, fence_byte, fence_len) {
                open_fence = None;
            }
            out.push('\n');
            continue;
        }
        if let Some(fence) = parse_opening_fence(stripped) {
            open_fence = Some(fence);
            out.push('\n');
            continue;
        }
        out.push_str(line);
    }
    out
}

fn parse_opening_fence(line: &str) -> Option<(u8, usize)> {
    let bytes = line.as_bytes();
    let indent = bytes.iter().take_while(|&&b| b == b' ').count();
    if indent > 3 {
        return None;
    }
    let rest = &bytes[indent..];
    let fence_byte = *rest.first()?;
    if fence_byte != b'`' && fence_byte != b'~' {
        return None;
    }
    let fence_len = rest.iter().take_while(|&&b| b == fence_byte).count();
    if fence_len < 3 {
        return None;
    }
    if fence_byte == b'`' && rest[fence_len..].contains(&b'`') {
        return None;
    }
    Some((fence_byte, fence_len))
}

fn is_closing_fence(line: &str, fence_byte: u8, min_len: usize) -> bool {
    let bytes = line.as_bytes();
    let indent = bytes.iter().take_while(|&&b| b == b' ').count();
    if indent > 3 {
        return false;
    }
    let rest = &bytes[indent..];
    let run = rest.iter().take_while(|&&b| b == fence_byte).count();
    run >= min_len && rest[run..].iter().all(|&b| b == b' ' || b == b'\t')
}

fn scan_prose_for_broadcast_mentions(text: &str, found: &mut Vec<BroadcastMention>) {
    let bytes = text.as_bytes();
    let mut idx = 0;

    while idx < bytes.len() {
        match bytes[idx] {
            b'\\' if bytes.get(idx + 1) == Some(&b'`') => {
                idx += 2;
            }
            b'`' => {
                idx = skip_inline_code_span(bytes, idx);
            }
            b'@' => {
                if let Some((mention, kw_len)) = match_broadcast_mention_at(text, idx) {
                    if !found.contains(&mention) {
                        found.push(mention);
                        if found.len() == 3 {
                            return;
                        }
                    }
                    idx += 1 + kw_len;
                } else {
                    idx += 1;
                }
            }
            _ => {
                idx += 1;
            }
        }
    }
}

fn skip_inline_code_span(bytes: &[u8], start: usize) -> usize {
    let tick_len = bytes[start..].iter().take_while(|&&b| b == b'`').count();
    let mut pos = start + tick_len;

    while pos < bytes.len() {
        if bytes[pos] == b'`' {
            let run = bytes[pos..].iter().take_while(|&&b| b == b'`').count();
            if run == tick_len {
                return pos + run;
            }
            pos += run;
        } else {
            pos += 1;
        }
    }
    // Unclosed backtick run is literal text, not a code span.
    start + tick_len
}

fn match_broadcast_mention_at(text: &str, at_idx: usize) -> Option<(BroadcastMention, usize)> {
    let prev_ok = text[..at_idx]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_alphanumeric() && c != '@');
    if !prev_ok {
        return None;
    }
    let after_at = &text[at_idx + 1..];
    let (mention, kw_len) = [
        ("channel", BroadcastMention::Channel),
        ("here", BroadcastMention::Here),
        ("all", BroadcastMention::All),
    ]
    .into_iter()
    .find_map(|(kw, variant)| {
        let prefix = after_at.get(..kw.len())?;
        prefix
            .eq_ignore_ascii_case(kw)
            .then_some((variant, kw.len()))
    })?;

    let next_ok = after_at[kw_len..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != '-');
    next_ok.then_some((mention, kw_len))
}

/// Validation status for a post body against the active workspace's `MaxPostSize` limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostLengthStatus {
    /// Post length is well within the maximum limit.
    Ok,
    /// Post length is within [`POST_LENGTH_WARNING_REMAINING`] characters of `max` (inclusive).
    Warning {
        /// Current character count (Unicode scalar values).
        current: usize,
        /// Workspace maximum allowed character count.
        max: usize,
        /// Remaining characters before exceeding `max`.
        remaining: usize,
    },
    /// Post length strictly exceeds `max`.
    Exceeded {
        /// Current character count (Unicode scalar values).
        current: usize,
        /// Workspace maximum allowed character count.
        max: usize,
        /// Number of characters over `max`.
        over_by: usize,
    },
}

/// Checks `text`'s Unicode scalar value count (`text.chars().count()`) against `max_post_size`.
#[must_use]
pub fn check_post_length(text: &str, max_post_size: usize) -> PostLengthStatus {
    let current = text.chars().count();
    if current > max_post_size {
        return PostLengthStatus::Exceeded {
            current,
            max: max_post_size,
            over_by: current.saturating_sub(max_post_size),
        };
    }
    let remaining = max_post_size.saturating_sub(current);
    if current > 0 && remaining <= POST_LENGTH_WARNING_REMAINING {
        return PostLengthStatus::Warning {
            current,
            max: max_post_size,
            remaining,
        };
    }
    PostLengthStatus::Ok
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::channel::ChannelType;

    use super::{
        BroadcastMention, DEFAULT_MAX_POST_SIZE, NOTIFY_ALL_MEMBERS_THRESHOLD,
        POST_LENGTH_WARNING_REMAINING, PostLengthStatus, channel_requires_broadcast_confirm,
        check_post_length, detect_broadcast_mentions, format_broadcast_mentions,
    };

    #[test]
    fn empty_and_well_below_limit_are_ok() {
        assert_eq!(
            check_post_length("", DEFAULT_MAX_POST_SIZE),
            PostLengthStatus::Ok
        );
        assert_eq!(check_post_length("", 100), PostLengthStatus::Ok);
        assert_eq!(
            check_post_length("hello world", DEFAULT_MAX_POST_SIZE),
            PostLengthStatus::Ok
        );
        let just_before_warning =
            "a".repeat(DEFAULT_MAX_POST_SIZE - POST_LENGTH_WARNING_REMAINING - 1);
        assert_eq!(
            check_post_length(&just_before_warning, DEFAULT_MAX_POST_SIZE),
            PostLengthStatus::Ok
        );
    }

    #[test]
    fn warning_boundary_and_exact_max() {
        let at_warning = "a".repeat(DEFAULT_MAX_POST_SIZE - POST_LENGTH_WARNING_REMAINING);
        assert_eq!(
            check_post_length(&at_warning, DEFAULT_MAX_POST_SIZE),
            PostLengthStatus::Warning {
                current: DEFAULT_MAX_POST_SIZE - POST_LENGTH_WARNING_REMAINING,
                max: DEFAULT_MAX_POST_SIZE,
                remaining: POST_LENGTH_WARNING_REMAINING,
            }
        );

        let at_max = "a".repeat(DEFAULT_MAX_POST_SIZE);
        assert_eq!(
            check_post_length(&at_max, DEFAULT_MAX_POST_SIZE),
            PostLengthStatus::Warning {
                current: DEFAULT_MAX_POST_SIZE,
                max: DEFAULT_MAX_POST_SIZE,
                remaining: 0,
            }
        );
    }

    #[test]
    fn exceeded_by_one_and_more() {
        let over_one = "a".repeat(DEFAULT_MAX_POST_SIZE + 1);
        assert_eq!(
            check_post_length(&over_one, DEFAULT_MAX_POST_SIZE),
            PostLengthStatus::Exceeded {
                current: DEFAULT_MAX_POST_SIZE + 1,
                max: DEFAULT_MAX_POST_SIZE,
                over_by: 1,
            }
        );
    }

    #[test]
    fn counts_unicode_scalar_values_not_utf8_bytes() {
        // 3 multi-byte chars: 'é' (2 bytes), '€' (3 bytes), '😀' (4 bytes) = 9 bytes, 3 chars.
        let text = "é€😀";
        assert_eq!(text.len(), 9);
        assert_eq!(
            check_post_length(text, 3),
            PostLengthStatus::Warning {
                current: 3,
                max: 3,
                remaining: 0,
            }
        );
        assert_eq!(
            check_post_length(text, 2),
            PostLengthStatus::Exceeded {
                current: 3,
                max: 2,
                over_by: 1,
            }
        );
    }

    #[test]
    fn broadcast_mention_handles_and_threshold_rules() {
        assert_eq!(BroadcastMention::All.as_handle(), "@all");
        assert_eq!(BroadcastMention::Channel.as_handle(), "@channel");
        assert_eq!(BroadcastMention::Here.as_handle(), "@here");
        assert_eq!(NOTIFY_ALL_MEMBERS_THRESHOLD, 5);

        assert!(!channel_requires_broadcast_confirm(ChannelType::Public, 0));
        assert!(!channel_requires_broadcast_confirm(ChannelType::Public, 4));
        assert!(channel_requires_broadcast_confirm(ChannelType::Public, 5));
        assert!(channel_requires_broadcast_confirm(ChannelType::Public, 42));

        assert!(!channel_requires_broadcast_confirm(ChannelType::Private, 4));
        assert!(channel_requires_broadcast_confirm(ChannelType::Private, 5));

        assert!(!channel_requires_broadcast_confirm(ChannelType::Direct, 10));
        assert!(!channel_requires_broadcast_confirm(ChannelType::Group, 10));
    }

    #[test]
    fn detects_all_three_handles_case_insensitively_with_punctuation_and_dedup() {
        assert_eq!(
            detect_broadcast_mentions("Heads up @all."),
            vec![BroadcastMention::All]
        );
        assert_eq!(
            detect_broadcast_mentions("Ping @CHANNEL, please check!"),
            vec![BroadcastMention::Channel]
        );
        assert_eq!(
            detect_broadcast_mentions("(@HeRe!) deploy starting"),
            vec![BroadcastMention::Here]
        );
        assert_eq!(
            detect_broadcast_mentions("@here and @ALL and @here again and @Channel:"),
            vec![
                BroadcastMention::Here,
                BroadcastMention::All,
                BroadcastMention::Channel,
            ]
        );
    }

    #[test]
    fn ignores_emails_double_at_and_partial_identifier_prefixes() {
        assert_eq!(
            detect_broadcast_mentions("email foo@all.com or bar@here.org"),
            Vec::new()
        );
        assert_eq!(
            detect_broadcast_mentions("@@all @@channel @@here"),
            Vec::new()
        );
        assert_eq!(
            detect_broadcast_mentions("@all_users @here-now @channel1 @alligator"),
            Vec::new()
        );
        assert_eq!(detect_broadcast_mentions("hello world"), Vec::new());
    }

    #[test]
    fn ignores_fenced_code_blocks_and_inline_code_spans() {
        assert_eq!(
            detect_broadcast_mentions("Use `@all` or ``@channel`` in docs"),
            Vec::new()
        );
        assert_eq!(detect_broadcast_mentions("```@here```"), Vec::new());
        assert_eq!(
            detect_broadcast_mentions("```\n@all\n@channel\n@here\n```"),
            Vec::new()
        );
        assert_eq!(
            detect_broadcast_mentions("  ~~~markdown\n@all please ignore\n  ~~~"),
            Vec::new()
        );
        // Unclosed fenced block ignores until EOF.
        assert_eq!(detect_broadcast_mentions("```\n@all"), Vec::new());
        // Prose after code block / span still matches.
        assert_eq!(
            detect_broadcast_mentions("`@all` in code, then @here outside"),
            vec![BroadcastMention::Here]
        );
        assert_eq!(
            detect_broadcast_mentions("```\n@all\n```\nNow @channel!"),
            vec![BroadcastMention::Channel]
        );
        // Unclosed single backtick is literal, so mention after it still matches.
        assert_eq!(
            detect_broadcast_mentions("unclosed ` tick @all"),
            vec![BroadcastMention::All]
        );
        // Escaped backtick does not open a code span.
        assert_eq!(
            detect_broadcast_mentions(r"\` @here \`"),
            vec![BroadcastMention::Here]
        );
    }

    #[test]
    fn format_broadcast_mentions_joins_handles() {
        assert_eq!(format_broadcast_mentions(&[]), "");
        assert_eq!(
            format_broadcast_mentions(&[BroadcastMention::Here]),
            "@here"
        );
        assert_eq!(
            format_broadcast_mentions(&[
                BroadcastMention::Channel,
                BroadcastMention::Here,
                BroadcastMention::All,
            ]),
            "@channel, @here, @all"
        );
    }
}
