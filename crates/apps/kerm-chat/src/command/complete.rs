//! Inline fuzzy autocomplete engine and ghost-text helpers for composer slash commands.

use kerm_chat_api::models::user::PresenceState;
use kerm_tui::ThemePreset;

use super::{COMMAND_SPECS, CommandSpec};

/// A single autocomplete suggestion for the composer slash-command strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SlashCompletion {
    /// Short display label rendered in the suggestion bar.
    pub(crate) label: String,
    /// Full composer line inserted when accepted with `Tab` or `→`.
    pub(crate) insert: String,
}

/// Dynamic workspace candidates supplied by `AppState` for argument completion.
pub(crate) struct CompletionContext<'a> {
    pub(crate) channels: &'a [String],
    pub(crate) dm_users: &'a [String],
    pub(crate) workspaces: &'a [String],
}

/// Computes inline fuzzy autocomplete candidates for a single-line `/...` composer buffer.
#[must_use]
pub(crate) fn complete_slash(input: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    if !input.starts_with('/') || input.starts_with("//") || input.contains('\n') {
        return Vec::new();
    }

    match input.find(char::is_whitespace) {
        None => complete_command_name(input),
        Some(idx) => {
            let cmd = input[..idx].to_ascii_lowercase();
            let arg = input[idx..].trim_start();
            if !matches!(cmd.as_str(), "/attach" | "/upload") && arg.contains(char::is_whitespace) {
                return Vec::new();
            }
            complete_command_arg(&cmd, arg, ctx)
        }
    }
}

/// Returns the dim inline ghost-text suffix for `current` if the top candidate extends it.
#[must_use]
pub(crate) fn ghost_suffix(current: &str, candidates: &[SlashCompletion]) -> Option<String> {
    if current.is_empty() || current.contains('\n') {
        return None;
    }
    let first = candidates.first()?;
    let mut ins_chars = first.insert.char_indices();
    for cur_ch in current.chars() {
        let (_, ins_ch) = ins_chars.next()?;
        if !cur_ch.to_lowercase().eq(ins_ch.to_lowercase()) {
            return None;
        }
    }
    let byte_offset = ins_chars.next().map_or(first.insert.len(), |(idx, _)| idx);
    if byte_offset >= first.insert.len() {
        return None;
    }
    let trimmed = first.insert[byte_offset..].trim_end();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Picks the next completion to insert when the user presses `Tab`.
#[must_use]
pub(crate) fn next_completion<'a>(
    current: &str,
    candidates: &'a [SlashCompletion],
) -> Option<&'a str> {
    cycle_completion(current, candidates, 1)
}

/// Picks the previous completion to insert when the user presses `Shift+Tab`.
#[must_use]
pub(crate) fn prev_completion<'a>(
    current: &str,
    candidates: &'a [SlashCompletion],
) -> Option<&'a str> {
    cycle_completion(current, candidates, -1)
}

fn cycle_completion<'a>(
    current: &str,
    candidates: &'a [SlashCompletion],
    delta: isize,
) -> Option<&'a str> {
    if candidates.is_empty() {
        return None;
    }
    if let Some(pos) = candidates.iter().position(|c| c.insert == current) {
        if candidates.len() == 1 {
            return None;
        }
        let len = candidates.len().cast_signed();
        let next = (pos.cast_signed() + delta).rem_euclid(len);
        return usize::try_from(next)
            .ok()
            .and_then(|idx| candidates.get(idx))
            .map(|c| c.insert.as_str());
    }
    Some(&candidates[0].insert)
}

fn complete_command_name(prefix: &str) -> Vec<SlashCompletion> {
    let needle = prefix.trim_start_matches('/').to_ascii_lowercase();
    let mut matched: Vec<(u8, &CommandSpec)> = COMMAND_SPECS
        .iter()
        .filter_map(|spec| {
            let rank = if needle.is_empty() {
                Some(0)
            } else {
                fuzzy_rank(spec.name, &needle)
            }?;
            Some((rank, spec))
        })
        .collect();
    matched.sort_by_key(|(rank, _)| *rank);

    matched
        .into_iter()
        .map(|(_, spec)| SlashCompletion {
            label: format!("/{}", spec.name),
            insert: if spec.takes_arg {
                format!("/{} ", spec.name)
            } else {
                format!("/{}", spec.name)
            },
        })
        .collect()
}

fn complete_command_arg(cmd: &str, arg: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    match cmd {
        "/theme" => complete_from_list(ThemePreset::ALL.iter().map(|p| p.as_str()), arg, "", |v| {
            format!("/theme {v}")
        }),
        "/status" => complete_from_list(
            PresenceState::STANDARD
                .iter()
                .map(PresenceState::as_str)
                .chain(["clear", "custom"]),
            arg,
            "",
            |v| format!("/status {v}"),
        ),
        "/ws" => complete_from_list(ctx.workspaces.iter().map(String::as_str), arg, "", |v| {
            format!("/ws {v}")
        }),
        "/join" => complete_from_list(
            ctx.channels.iter().map(String::as_str),
            arg.trim_start_matches('#'),
            "#",
            |v| format!("/join {v}"),
        ),
        "/msg" => complete_from_list(
            ctx.dm_users.iter().map(String::as_str),
            arg.trim_start_matches('@'),
            "@",
            |v| format!("/msg {v} "),
        ),
        "/attach" | "/upload" => crate::attachments::complete_attach_candidates(cmd, arg),
        _ => Vec::new(),
    }
}

fn complete_from_list<'a>(
    items: impl Iterator<Item = &'a str>,
    arg: &str,
    display_prefix: &str,
    format_insert: impl Fn(&str) -> String,
) -> Vec<SlashCompletion> {
    let all: Vec<&str> = items.collect();
    let needle = arg.to_lowercase();
    let exact_match = !needle.is_empty() && all.iter().any(|item| item.to_lowercase() == needle);

    let mut matched: Vec<(u8, &str)> = all
        .into_iter()
        .filter_map(|item| {
            if needle.is_empty() || exact_match {
                return Some((0, item));
            }
            let lower = item.to_lowercase();
            fuzzy_rank(&lower, &needle).map(|rank| (rank, item))
        })
        .collect();
    matched.sort_by_key(|(rank, _)| *rank);

    matched
        .into_iter()
        .map(|(_, item)| SlashCompletion {
            label: format!("{display_prefix}{item}"),
            insert: format_insert(item),
        })
        .collect()
}

/// Scores how well `haystack` (already lowercased) matches `needle`:
/// `0` = prefix, `1` = substring, `2` = ordered subsequence.
fn fuzzy_rank(haystack: &str, needle: &str) -> Option<u8> {
    if haystack.starts_with(needle) {
        return Some(0);
    }
    if haystack.contains(needle) {
        return Some(1);
    }
    let mut chars = haystack.chars();
    for target in needle.chars() {
        if !chars.any(|ch| ch == target) {
            return None;
        }
    }
    Some(2)
}
