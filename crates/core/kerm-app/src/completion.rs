//! Locale-agnostic fuzzy slash-command and inline token completion engine shared across `kerm` TUIs.

pub(crate) mod inline;

use std::cmp::Reverse;

use kerm_core::UpdateCheckFrequency;

pub use self::inline::{
    InlineCycleState, InlineToken, InlineTriggerKind, MIN_EMOJI_QUERY_LEN, char_col_to_byte,
    detect_inline_token,
};
use crate::{
    fuzzy::{FuzzyMatcher, FuzzyQuery},
    presets::wrap_index,
};

/// A single autocomplete suggestion for the composer slash-command strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashCompletion {
    /// Short display label rendered in the suggestion bar (e.g. `"/theme"` or `"tokyo"`).
    pub label: String,
    /// Full composer line inserted when accepted with `Tab` or `→`.
    pub insert: String,
}

/// Declarative slash-command descriptor shared by parsers, `/help` modals, and autocomplete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandDef {
    /// Primary slash-command name without leading `/` (e.g. `"theme"`).
    pub name: &'static str,
    /// Optional short aliases without leading `/` (e.g. `&["?"]`, `&["q"]`).
    pub aliases: &'static [&'static str],
    /// Usage signature rendered in `/help` modals and usage errors (e.g. `"/theme [preset]"`).
    pub usage: &'static str,
    /// Whether accepting this command should append a trailing space for arguments.
    pub takes_arg: bool,
    /// Localization key for the command description in the app's locale files.
    pub description_key: &'static str,
}

/// Result of parsing trimmed composer input against a [`CommandDef`] registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlashInput<'a> {
    /// Normal message (including `//...` escaped text with one leading slash stripped).
    Message(String),
    /// Recognized slash command resolved to its canonical [`CommandDef::name`] and trimmed args.
    Command {
        /// Canonical command name without leading `/` (e.g. `"help"` even for `"/?`").
        canonical: &'static str,
        /// Trimmed argument tail after the command token (empty when no arguments were given).
        args: &'a str,
    },
    /// Unrecognized `/...` command token (including bare `"/"`).
    Unknown(String),
}

/// Parses composer input into a message, known slash command, or unknown command token.
///
/// A doubled leading slash (`//foo`) escapes command parsing and yields a literal message (`/foo`).
/// Matching is ASCII case-insensitive across both [`CommandDef::name`] and [`CommandDef::aliases`].
#[must_use]
pub fn parse_slash_input<'a>(raw: &'a str, defs: &[CommandDef]) -> SlashInput<'a> {
    let trimmed = raw.trim();
    if let Some(escaped) = trimmed.strip_prefix("//") {
        return SlashInput::Message(format!("/{escaped}"));
    }
    let Some(after_slash) = trimmed.strip_prefix('/') else {
        return SlashInput::Message(trimmed.to_owned());
    };

    let (cmd_raw, args) = split_first_token(after_slash);
    if cmd_raw.is_empty() {
        return SlashInput::Unknown("/".to_owned());
    }
    let cmd_lower = cmd_raw.to_ascii_lowercase();
    defs.iter()
        .find(|def| def.name == cmd_lower || def.aliases.contains(&cmd_lower.as_str()))
        .map_or_else(
            || SlashInput::Unknown(format!("/{cmd_raw}")),
            |def| SlashInput::Command {
                canonical: def.name,
                args,
            },
        )
}

fn split_first_token(input: &str) -> (&str, &str) {
    let trimmed = input.trim_start();
    trimmed
        .find(char::is_whitespace)
        .map_or((trimmed, ""), |idx| {
            (&trimmed[..idx], trimmed[idx..].trim())
        })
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

/// Dispatches single-line `/...` slash-command completion for both command names and arguments.
///
/// Rejects non-slash input, `//` escaped messages, and multiline buffers. When the buffer has no
/// whitespace, completes command names from `defs`; otherwise splits on the first whitespace and
/// delegates `(lowercased_cmd, trimmed_rest)` to `complete_arg`.
#[must_use]
pub fn dispatch_slash_completion<F>(
    input: &str,
    defs: &[CommandDef],
    complete_arg: F,
) -> Vec<SlashCompletion>
where
    F: FnOnce(&str, &str) -> Vec<SlashCompletion>,
{
    if !input.starts_with('/') || input.starts_with("//") || input.contains('\n') {
        return Vec::new();
    }

    input.find(char::is_whitespace).map_or_else(
        || complete_command_names(input, defs),
        |idx| {
            let cmd = input[..idx].to_ascii_lowercase();
            let rest = input[idx..].trim_start();
            complete_arg(&cmd, rest)
        },
    )
}

macro_rules! define_named_completer {
    ($(#[$meta:meta])* $fn_name:ident, $cmd:literal, $subs:expr) => {
        $(#[$meta])*
        #[must_use]
        pub fn $fn_name<'a>(
            arg: &str,
            names: impl Iterator<Item = &'a str>,
        ) -> Vec<SlashCompletion> {
            complete_named_subcommands($cmd, arg, names, $subs)
        }
    };
}

define_named_completer!(
    /// Fuzzy-completes a `/theme <arg>` argument against registered theme names plus `new`, `edit`,
    /// and `reload`.
    complete_theme_names,
    "/theme",
    &["new", "edit", "reload"]
);

define_named_completer!(
    /// Fuzzy-completes a `/keymap <arg>` argument against registered keymap names plus `new`, `edit`,
    /// `reload`, and `update`.
    complete_keymap_names,
    "/keymap",
    &["new", "edit", "reload", "update"]
);

fn complete_named_subcommands<'a>(
    cmd: &str,
    arg: &str,
    names: impl Iterator<Item = &'a str>,
    subcommands: &'static [&'static str],
) -> Vec<SlashCompletion> {
    let candidates = names.chain(subcommands.iter().copied());
    complete_from_list(candidates, arg, "", |item| format!("{cmd} {item}"))
}

/// Fuzzy-completes an `/update <arg>` argument against supported automatic check frequencies.
#[must_use]
pub fn complete_update_arg(arg: &str) -> Vec<SlashCompletion> {
    let candidates = UpdateCheckFrequency::ALL.iter().map(|freq| freq.as_str());
    complete_from_list(candidates, arg, "", |item| format!("/update {item}"))
}

/// Returns fuzzy-matched slash-command name suggestions for a `/...` prefix.
#[must_use]
pub fn complete_command_names(prefix: &str, commands: &[CommandDef]) -> Vec<SlashCompletion> {
    let needle = prefix.trim_start_matches('/').to_ascii_lowercase();
    let query = FuzzyQuery::new(&needle);
    let mut matcher = FuzzyMatcher::new();
    let mut scored: Vec<(u32, CommandDef)> = commands
        .iter()
        .filter_map(|&spec| {
            let score = matcher.score(spec.name, &query)?;
            Some((score, spec))
        })
        .collect();
    scored.sort_by_key(|(score, _)| Reverse(*score));

    scored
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
    let query = FuzzyQuery::new(arg);
    let needle_lower = arg.trim().to_lowercase();
    let exact_match =
        !needle_lower.is_empty() && all.iter().any(|item| item.to_lowercase() == needle_lower);
    let mut matcher = FuzzyMatcher::new();

    let mut scored: Vec<(u32, &str)> = all
        .into_iter()
        .filter_map(|item| {
            if query.is_empty() || exact_match {
                return Some((0, item));
            }
            matcher.score(item, &query).map(|score| (score, item))
        })
        .collect();
    scored.sort_by_key(|(score, _)| Reverse(*score));

    scored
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
        let idx = wrap_index(pos, delta, candidates.len())?;
        return candidates.get(idx).map(|c| c.insert.as_str());
    }
    Some(&candidates[0].insert)
}

#[cfg(test)]
mod tests {
    use kerm_core::UpdateCheckFrequency;

    use super::{
        CommandDef, SlashInput, complete_command_names, complete_from_list, complete_keymap_names,
        complete_theme_names, complete_update_arg, dispatch_slash_completion, ghost_suffix,
        next_completion, parse_slash_input, prev_completion,
    };
    use crate::presets::{KeymapPreset, ThemePreset};

    const TEST_COMMANDS: &[CommandDef] = &[
        CommandDef {
            name: "theme",
            aliases: &[],
            usage: "/theme [preset]",
            takes_arg: true,
            description_key: "help.theme",
        },
        CommandDef {
            name: "help",
            aliases: &["?"],
            usage: "/help | /?",
            takes_arg: false,
            description_key: "help.help",
        },
        CommandDef {
            name: "leave",
            aliases: &[],
            usage: "/leave",
            takes_arg: false,
            description_key: "help.leave",
        },
        CommandDef {
            name: "quit",
            aliases: &["q"],
            usage: "/quit | /q",
            takes_arg: false,
            description_key: "help.quit",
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

    #[test]
    fn dispatch_rejects_non_slash_double_slash_and_multiline() {
        for input in ["", "hello", "//escaped", "/theme\ntokyo", "/help\n"] {
            let items = dispatch_slash_completion(input, TEST_COMMANDS, |_, _| {
                unreachable!("guard should reject input before arg completion")
            });
            assert!(items.is_empty(), "expected no completions for {input:?}");
        }
    }

    #[test]
    fn dispatch_completes_command_names_and_delegates_arguments() {
        let names = dispatch_slash_completion("/th", TEST_COMMANDS, |_, _| {
            unreachable!("no whitespace should complete command names")
        });
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].insert, "/theme ");

        let args =
            dispatch_slash_completion("/THEME   multi word arg", TEST_COMMANDS, |cmd, rest| {
                assert_eq!(cmd, "/theme");
                assert_eq!(rest, "multi word arg");
                vec![super::SlashCompletion {
                    label: rest.to_owned(),
                    insert: format!("{cmd} {rest}"),
                }]
            });
        assert_eq!(args.len(), 1);
        assert_eq!(args[0].insert, "/theme multi word arg");
    }

    #[test]
    fn complete_theme_names_matches_registered_themes_and_subcommands() {
        let builtins = || ThemePreset::ALL.iter().map(|preset| preset.as_str());
        let all = complete_theme_names("", builtins());
        assert_eq!(all.len(), ThemePreset::ALL.len() + 3);

        let tokyo = complete_theme_names("tk", builtins());
        assert_eq!(tokyo.len(), 1);
        assert_eq!(tokyo[0].label, "tokyo");
        assert_eq!(tokyo[0].insert, "/theme tokyo");

        let new_cmd = complete_theme_names("ne", builtins());
        assert_eq!(
            new_cmd.first().map(|c| c.insert.as_str()),
            Some("/theme new")
        );

        let edit = complete_theme_names("ed", builtins());
        assert_eq!(edit.first().map(|c| c.insert.as_str()), Some("/theme edit"));

        let reload = complete_theme_names("rel", builtins());
        assert_eq!(reload.len(), 1);
        assert_eq!(reload[0].insert, "/theme reload");
    }

    #[test]
    fn complete_keymap_names_matches_registered_keymaps_and_subcommands() {
        let builtins = || KeymapPreset::ALL.iter().map(|preset| preset.as_str());
        let all = complete_keymap_names("", builtins());
        assert_eq!(all.len(), KeymapPreset::ALL.len() + 4);

        let vim = complete_keymap_names("vm", builtins());
        assert_eq!(vim.len(), 1);
        assert_eq!(vim[0].label, "vim");
        assert_eq!(vim[0].insert, "/keymap vim");

        let new_cmd = complete_keymap_names("ne", builtins());
        assert_eq!(
            new_cmd.first().map(|c| c.insert.as_str()),
            Some("/keymap new")
        );

        let edit = complete_keymap_names("ed", builtins());
        assert_eq!(
            edit.first().map(|c| c.insert.as_str()),
            Some("/keymap edit")
        );

        let reload = complete_keymap_names("rel", builtins());
        assert_eq!(reload.len(), 1);
        assert_eq!(reload[0].insert, "/keymap reload");

        let update = complete_keymap_names("upd", builtins());
        assert_eq!(update.len(), 1);
        assert_eq!(update[0].insert, "/keymap update");
    }

    #[test]
    fn complete_update_arg_matches_frequencies() {
        let all = complete_update_arg("");
        assert_eq!(all.len(), UpdateCheckFrequency::ALL.len());
        assert_eq!(
            all.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
            vec!["startup", "daily", "weekly", "off"]
        );

        let weekly = complete_update_arg("wk");
        assert_eq!(weekly.len(), 1);
        assert_eq!(weekly[0].label, "weekly");
        assert_eq!(weekly[0].insert, "/update weekly");

        let off = complete_update_arg("of");
        assert_eq!(off.len(), 1);
        assert_eq!(off[0].insert, "/update off");
    }

    #[test]
    fn parse_slash_input_handles_messages_escapes_and_unknowns() {
        for (raw, expected) in [
            (
                "  hello world  ",
                SlashInput::Message("hello world".to_owned()),
            ),
            ("//help", SlashInput::Message("/help".to_owned())),
            ("//", SlashInput::Message("/".to_owned())),
            ("/", SlashInput::Unknown("/".to_owned())),
            ("/   ", SlashInput::Unknown("/".to_owned())),
            ("/unknown arg", SlashInput::Unknown("/unknown".to_owned())),
        ] {
            assert_eq!(parse_slash_input(raw, TEST_COMMANDS), expected);
        }
    }

    #[test]
    fn parse_slash_input_resolves_case_insensitive_names_and_aliases() {
        for (raw, canonical, args) in [
            ("/HELP", "help", ""),
            ("/?", "help", ""),
            ("/Q", "quit", ""),
            ("/Theme   tokyo  ", "theme", "tokyo"),
        ] {
            assert_eq!(
                parse_slash_input(raw, TEST_COMMANDS),
                SlashInput::Command { canonical, args }
            );
        }
    }
}
