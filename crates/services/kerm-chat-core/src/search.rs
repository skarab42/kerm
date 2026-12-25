//! UI-agnostic and locale-agnostic workspace search helpers (highlighting, mentions, filters,
//! and operator autocomplete).

mod completion;
mod file_filter;
mod pagination;
#[cfg(test)]
mod tests;

use std::collections::HashSet;

use kerm_chat_api::models::user::CurrentUser;
use serde_json::Value;

pub use self::{
    completion::{SearchOperatorCompletion, complete_search_operator},
    file_filter::FileTypeFilter,
    pagination::{
        FileSearchPageOutcome, PostSearchPageOutcome, merge_file_search_page,
        merge_post_search_page,
    },
};

/// Known kChat search operator prefixes (lowercase, including trailing colon).
pub(crate) const SEARCH_OPERATORS: &[&str] = &[
    "from:", "in:", "channel:", "on:", "before:", "after:", "ext:",
];

/// Extracts case-insensitively deduplicated highlight terms for a search result.
///
/// Prefers non-empty `server_matches` when provided by kChat; otherwise parses positive terms
/// and `"quoted phrases"` from `query`, stripping `*` wildcards and skipping negated terms
/// (`-term`, `-"phrase"`) and search operators (`from:`, `in:`, `channel:`, `on:`, `before:`,
/// `after:`, `ext:`).
#[must_use]
pub fn extract_highlight_terms(query: &str, server_matches: Option<&[String]>) -> Vec<String> {
    if let Some(matches) = server_matches {
        let mut from_server = Vec::new();
        let mut seen = HashSet::new();
        for term in matches {
            push_unique_term(&mut from_server, &mut seen, term);
        }
        if !from_server.is_empty() {
            return from_server;
        }
    }

    let mut terms = Vec::new();
    let mut seen = HashSet::new();
    for raw in tokenize_search_query(query) {
        if let Some(term) = parse_positive_term(&raw) {
            push_unique_term(&mut terms, &mut seen, &term);
        }
    }
    terms
}

/// Builds the kChat search query string used to fetch recent mentions for `user`.
///
/// Combines comma-separated `notify_props["mention_keys"]`, always ensures `@<username>` and
/// `<username>` are present, and appends `user.first_name` when `notify_props["first_name"]` is
/// truthy. Terms containing whitespace are wrapped in double quotes and deduplicated
/// case-insensitively.
#[must_use]
pub fn build_recent_mentions_query(user: &CurrentUser) -> String {
    let mut terms = Vec::new();
    let mut seen = HashSet::new();

    if let Some(raw_keys) = user
        .notify_props
        .get("mention_keys")
        .and_then(Value::as_str)
    {
        for key in raw_keys.split(',') {
            push_unique_term(&mut terms, &mut seen, key);
        }
    }

    let username = user.username.trim();
    if !username.is_empty() {
        push_unique_term(&mut terms, &mut seen, &format!("@{username}"));
        push_unique_term(&mut terms, &mut seen, username);
    }

    if notify_prop_is_true(user.notify_props.get("first_name"))
        && let Some(first_name) = user.first_name.as_deref()
    {
        push_unique_term(&mut terms, &mut seen, first_name);
    }

    terms
        .into_iter()
        .map(|term| format_search_term(&term))
        .collect::<Vec<_>>()
        .join(" ")
}

fn push_unique_term(out: &mut Vec<String>, seen: &mut HashSet<String>, raw: &str) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    if seen.insert(trimmed.to_lowercase()) {
        out.push(trimmed.to_owned());
    }
}

fn notify_prop_is_true(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Bool(true)))
        || value
            .and_then(Value::as_str)
            .is_some_and(|text| text.trim().eq_ignore_ascii_case("true"))
}

fn format_search_term(term: &str) -> String {
    if term.chars().any(char::is_whitespace) {
        let escaped = term.replace('"', "");
        format!("\"{escaped}\"")
    } else {
        term.to_owned()
    }
}

fn tokenize_search_query(query: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;

    for ch in query.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
            current.push(ch);
        } else if ch.is_whitespace() && !in_quotes {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn parse_positive_term(token: &str) -> Option<String> {
    if token.starts_with('-') || is_search_operator_token(token) {
        return None;
    }
    let unquoted = token
        .strip_prefix('"')
        .map_or(token, |rest| rest.strip_suffix('"').unwrap_or(rest));
    let cleaned = unquoted.replace('*', "");
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn is_search_operator_token(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    SEARCH_OPERATORS.iter().any(|op| lower.starts_with(op))
}
