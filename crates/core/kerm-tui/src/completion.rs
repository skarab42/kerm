//! Locale-agnostic fuzzy slash-command completion engine shared across all `kerm` TUIs.

/// A single autocomplete suggestion for the composer slash-command strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCompletion {
    /// Short display label rendered in the suggestion bar (e.g. `"/theme"` or `"tokyo"`).
    pub label: String,
    /// Full composer line inserted when accepted with `Tab` or `→`.
    pub insert: String,
}

/// Lightweight command descriptor used by [`complete_command_names`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandDef {
    /// Primary slash-command name without leading `/` (e.g. `"theme"`).
    pub name: &'static str,
    /// Whether accepting this command should append a trailing space for arguments.
    pub takes_arg: bool,
}

/// Whether the inline slash-command completion strip is currently visible or dismissed via `Esc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompletionVisibility {
    /// Show matching slash-command suggestions when the composer starts with `/`.
    #[default]
    Visible,
    /// Temporarily dismissed by `Esc` until the user edits the composer again.
    Dismissed,
}

/// Returns fuzzy-matched slash-command name suggestions for a `/...` prefix.
#[must_use]
pub fn complete_command_names(prefix: &str, commands: &[CommandDef]) -> Vec<SlashCompletion> {
    let needle = prefix.trim_start_matches('/').to_ascii_lowercase();
    let mut matched: Vec<(u8, CommandDef)> = commands
        .iter()
        .filter_map(|&spec| {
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

/// Fuzzy-completes an argument from a list of candidate strings.
#[must_use]
pub fn complete_from_list<'a>(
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

/// Returns the dim inline ghost-text suffix for `current` if the top candidate extends it.
#[must_use]
pub fn ghost_suffix(current: &str, candidates: &[SlashCompletion]) -> Option<String> {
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
pub fn next_completion<'a>(current: &str, candidates: &'a [SlashCompletion]) -> Option<&'a str> {
    cycle_completion(current, candidates, 1)
}

/// Picks the previous completion to insert when the user presses `Shift+Tab`.
#[must_use]
pub fn prev_completion<'a>(current: &str, candidates: &'a [SlashCompletion]) -> Option<&'a str> {
    cycle_completion(current, candidates, -1)
}

/// Scores how well `haystack` (already lowercased) matches `needle`:
/// `0` = prefix, `1` = substring, `2` = ordered subsequence.
#[must_use]
pub fn fuzzy_rank(haystack: &str, needle: &str) -> Option<u8> {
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

#[cfg(test)]
mod tests {
    use super::{
        CommandDef, complete_command_names, complete_from_list, ghost_suffix, next_completion,
        prev_completion,
    };

    const TEST_COMMANDS: &[CommandDef] = &[
        CommandDef {
            name: "theme",
            takes_arg: true,
        },
        CommandDef {
            name: "help",
            takes_arg: false,
        },
        CommandDef {
            name: "leave",
            takes_arg: false,
        },
        CommandDef {
            name: "quit",
            takes_arg: false,
        },
    ];

    #[test]
    fn fuzzy_completes_commands_ghost_suffix_and_cycles() {
        let items = complete_command_names("/th", TEST_COMMANDS);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].insert, "/theme ");
        assert_eq!(ghost_suffix("/th", &items), Some("eme".to_owned()));

        let all = complete_command_names("/", TEST_COMMANDS);
        assert_eq!(next_completion("/", &all), Some("/theme "));
        assert_eq!(next_completion("/theme ", &all), Some("/help"));
        assert_eq!(prev_completion("/theme ", &all), Some("/quit"));
    }

    #[test]
    fn completes_argument_lists_with_prefix_and_fuzzy_ranking() {
        let presets = ["charm", "tokyo", "nord", "light"];
        let items = complete_from_list(presets.into_iter(), "tk", "", |v| format!("/theme {v}"));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "tokyo");
        assert_eq!(items[0].insert, "/theme tokyo");
    }
}
