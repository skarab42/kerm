//! Search-bar operator autocomplete (`from:`, `in:`, `channel:`, `on:`, `before:`, `after:`,
//! `ext:`).

use jiff::{ToSpan, civil::Date};
use kerm_app::{SlashCompletion, char_col_to_byte};
use kerm_chat_api::models::{channel::Channel, user::User};

use super::SEARCH_OPERATORS;
use crate::command::inline::{complete_channels_from_slice, complete_user_mentions_from_slice};

/// Minimum number of characters before bare operator names (`fr` -> `from:`) autocomplete.
const MIN_OPERATOR_PREFIX_LEN: usize = 2;

/// Common file extensions suggested by `ext:<prefix>` autocomplete.
const COMMON_EXTENSIONS: &[&str] = &[
    "pdf", "png", "jpg", "md", "txt", "csv", "xlsx", "docx", "pptx", "zip", "mp4", "mp3", "rs",
    "ts", "json",
];

/// Relative date offsets (in days before `today`) offered by `on:`, `before:`, and `after:`.
const DATE_PRESETS: &[(i64, &str)] = &[(0, "0d"), (1, "-1d"), (7, "-7d"), (30, "-30d")];

/// Autocomplete result for the active search-input token ending at `token_end`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchOperatorCompletion {
    /// Zero-based character index where the active whitespace-delimited token starts.
    pub token_start: usize,
    /// Zero-based character index where the active token ends (clamped cursor column).
    pub token_end: usize,
    /// Ranked completion candidates for the active token.
    pub candidates: Vec<SlashCompletion>,
}

/// Computes search-operator autocomplete candidates for the active whitespace-delimited token
/// ending at `cursor_col` (zero-based character index).
///
/// Supports:
/// - Bare operator name prefixes (`from:`, `in:`, `channel:`, `on:`, `before:`, `after:`, `ext:`)
///   once at least 2 characters are typed.
/// - `from:<prefix>` (workspace users, delegating to [`crate::command::inline`] ranking).
/// - `in:<prefix>` and `channel:<prefix>` (public/private channels).
/// - `on:<prefix>`, `before:<prefix>`, and `after:<prefix>` (ISO date presets relative to `today`).
/// - `ext:<prefix>` (common file extensions).
#[must_use]
pub fn complete_search_operator(
    input: &str,
    cursor_col: usize,
    users: &[&User],
    channels: &[&Channel],
    today: Date,
) -> Option<SearchOperatorCompletion> {
    if cursor_col == 0 {
        return None;
    }
    let (end_char, end_byte) = char_col_to_byte(input, cursor_col);
    let prefix = &input[..end_byte];
    let token_start_byte = prefix
        .char_indices()
        .rev()
        .find(|&(_, ch)| ch.is_whitespace())
        .map_or(0, |(idx, ch)| idx + ch.len_utf8());
    if token_start_byte >= end_byte {
        return None;
    }

    let token = &prefix[token_start_byte..end_byte];
    let token_start = end_char.saturating_sub(token.chars().count());
    let (neg_prefix, body) = token
        .strip_prefix('-')
        .map_or(("", token), |rest| ("-", rest));

    let candidates = match body.split_once(':') {
        Some((op, value_prefix)) => {
            complete_operator_value((neg_prefix, op, value_prefix), users, channels, today)
        }
        None => complete_operator_name(neg_prefix, body),
    };

    (!candidates.is_empty()).then_some(SearchOperatorCompletion {
        token_start,
        token_end: end_char,
        candidates,
    })
}

fn complete_operator_name(neg_prefix: &str, prefix: &str) -> Vec<SlashCompletion> {
    if prefix.len() < MIN_OPERATOR_PREFIX_LEN {
        return Vec::new();
    }
    let lower = prefix.to_ascii_lowercase();
    SEARCH_OPERATORS
        .iter()
        .filter(|op| op.starts_with(&lower))
        .map(|op| {
            let full = format!("{neg_prefix}{op}");
            SlashCompletion::new(full.clone(), full)
        })
        .collect()
}

fn complete_operator_value(
    (neg_prefix, raw_op, value_prefix): (&str, &str, &str),
    users: &[&User],
    channels: &[&Channel],
    today: Date,
) -> Vec<SlashCompletion> {
    let op = raw_op.to_ascii_lowercase();
    match op.as_str() {
        "from" => complete_from_operator(neg_prefix, value_prefix, users),
        "in" | "channel" => complete_channel_operator(neg_prefix, &op, value_prefix, channels),
        "on" | "before" | "after" => complete_date_operator(neg_prefix, &op, value_prefix, today),
        "ext" => complete_ext_operator(neg_prefix, value_prefix),
        _ => Vec::new(),
    }
}

fn complete_from_operator(
    neg_prefix: &str,
    value_prefix: &str,
    users: &[&User],
) -> Vec<SlashCompletion> {
    let query = value_prefix.strip_prefix('@').unwrap_or(value_prefix);
    complete_user_mentions_from_slice(query, users)
        .into_iter()
        .map(|item| {
            let username = item.label.trim_start_matches('@');
            SlashCompletion::new(item.label.clone(), format!("{neg_prefix}from:{username} "))
                .with_meta(item.hint, item.description)
        })
        .collect()
}

fn complete_channel_operator(
    neg_prefix: &str,
    op: &str,
    value_prefix: &str,
    channels: &[&Channel],
) -> Vec<SlashCompletion> {
    let query = value_prefix.strip_prefix('~').unwrap_or(value_prefix);
    complete_channels_from_slice(query, channels)
        .into_iter()
        .map(|item| {
            let slug = item.insert.trim().trim_start_matches('~');
            SlashCompletion::new(item.label, format!("{neg_prefix}{op}:{slug} "))
                .with_meta(item.hint, item.description)
        })
        .collect()
}

fn complete_date_operator(
    neg_prefix: &str,
    op: &str,
    value_prefix: &str,
    today: Date,
) -> Vec<SlashCompletion> {
    let needle = value_prefix.trim();
    DATE_PRESETS
        .iter()
        .filter_map(|&(days_ago, offset_label)| {
            let date = match today.checked_sub(days_ago.days()) {
                Ok(d) => d,
                Err(err) => {
                    tracing::debug!(
                        %today,
                        days_ago,
                        error = %err,
                        "skipping out-of-range search date preset"
                    );
                    return None;
                }
            };
            let formatted = date.to_string();
            formatted.starts_with(needle).then(|| {
                SlashCompletion::new(formatted.clone(), format!("{neg_prefix}{op}:{formatted} "))
                    .with_meta(None, Some(offset_label.to_owned()))
            })
        })
        .collect()
}

fn complete_ext_operator(neg_prefix: &str, value_prefix: &str) -> Vec<SlashCompletion> {
    let needle = value_prefix
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    COMMON_EXTENSIONS
        .iter()
        .filter(|ext| ext.starts_with(&needle))
        .map(|ext| SlashCompletion::new(format!("ext:{ext}"), format!("{neg_prefix}ext:{ext} ")))
        .collect()
}
