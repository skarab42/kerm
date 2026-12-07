//! Single-source-of-truth slash command registry, parser, and fuzzy autocomplete engine.

use kerm_chat_api::models::user::PresenceState;
use kerm_tui::ThemePreset;

/// Declarative specification of a built-in slash command (used by parser, `/help`, and autocomplete).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CommandSpec {
    /// Canonical command name without leading `/` (e.g. `"join"`).
    pub(crate) name: &'static str,
    /// Optional short aliases without leading `/` (e.g. `&["?"]`, `&["q"]`).
    pub(crate) aliases: &'static [&'static str],
    /// Usage signature rendered in the `/help` modal (e.g. `"/join <channel>"`).
    pub(crate) usage: &'static str,
    /// Whether `Tab` completion appends a trailing space after the command name.
    pub(crate) takes_arg: bool,
    /// Localization key for the command description in `help_modal.*`.
    pub(crate) help_key: &'static str,
}

/// Canonical registry of all supported `kerm-chat` slash commands in display order.
pub(crate) const COMMAND_SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "join",
        aliases: &[],
        usage: "/join <channel>",
        takes_arg: true,
        help_key: "help_modal.cmd_join",
    },
    CommandSpec {
        name: "msg",
        aliases: &[],
        usage: "/msg <user> [text]",
        takes_arg: true,
        help_key: "help_modal.cmd_msg",
    },
    CommandSpec {
        name: "me",
        aliases: &[],
        usage: "/me <action>",
        takes_arg: true,
        help_key: "help_modal.cmd_me",
    },
    CommandSpec {
        name: "attach",
        aliases: &["upload"],
        usage: "/attach <path>",
        takes_arg: true,
        help_key: "help_modal.cmd_attach",
    },
    CommandSpec {
        name: "ws",
        aliases: &[],
        usage: "/ws [name]",
        takes_arg: true,
        help_key: "help_modal.cmd_ws",
    },
    CommandSpec {
        name: "status",
        aliases: &[],
        usage: "/status [state]",
        takes_arg: true,
        help_key: "help_modal.cmd_status",
    },
    CommandSpec {
        name: "theme",
        aliases: &[],
        usage: "/theme [preset]",
        takes_arg: true,
        help_key: "help_modal.cmd_theme",
    },
    CommandSpec {
        name: "clear",
        aliases: &[],
        usage: "/clear",
        takes_arg: false,
        help_key: "help_modal.cmd_clear",
    },
    CommandSpec {
        name: "help",
        aliases: &["?"],
        usage: "/help | /?",
        takes_arg: false,
        help_key: "help_modal.cmd_help",
    },
    CommandSpec {
        name: "quit",
        aliases: &["q"],
        usage: "/quit | /q",
        takes_arg: false,
        help_key: "help_modal.cmd_quit",
    },
];

/// Result of parsing trimmed composer input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ParsedInput {
    /// Normal chat message to send verbatim to the active channel.
    Message(String),
    /// Recognized IRC slash command.
    Command(SlashCommand),
    /// Unrecognized `/...` command (must not be sent to kChat).
    UnknownCommand(String),
}

/// Supported slash commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SlashCommand {
    /// `/join <channel>` — jump to a channel in the active workspace.
    Join(Option<String>),
    /// `/msg <user> [text]` — open an existing DM and optionally send `text`.
    Msg {
        target: Option<String>,
        text: Option<String>,
    },
    /// `/me <action>` — send `_<action>_` in the active channel.
    Me(Option<String>),
    /// `/attach <path | clipboard>` (alias `/upload`) — queue a file or clipboard image.
    Attach(Option<String>),
    /// `/ws [name]` — open the workspace picker or switch to `name`.
    Workspace(Option<String>),
    /// `/theme [preset]` — open the live-preview theme picker or switch directly.
    Theme(Option<String>),
    /// `/status [state]` — open the status picker or set presence directly.
    Status(Option<String>),
    /// `/clear` — clear the local message view for the active channel.
    Clear,
    /// `/help` or `/?` — open the interactive help modal.
    Help,
    /// `/quit` or `/q` — exit cleanly.
    Quit,
}

/// Parses composer input into a chat message, known [`SlashCommand`], or unknown command.
///
/// A doubled leading slash (`//foo`) escapes command parsing and yields a literal message (`/foo`).
#[must_use]
pub(crate) fn parse_input(raw: &str) -> ParsedInput {
    let trimmed = raw.trim();
    if let Some(escaped) = trimmed.strip_prefix("//") {
        return ParsedInput::Message(format!("/{escaped}"));
    }
    let Some(after_slash) = trimmed.strip_prefix('/') else {
        return ParsedInput::Message(trimmed.to_owned());
    };

    let (cmd_raw, args_raw) = split_first_token(after_slash);
    let cmd_lower = cmd_raw.to_ascii_lowercase();
    let Some(spec) = find_spec(&cmd_lower) else {
        return ParsedInput::UnknownCommand(format!("/{cmd_raw}"));
    };
    let args = non_empty(args_raw);

    let command = match spec.name {
        "join" => SlashCommand::Join(args),
        "msg" => parse_msg_args(args_raw),
        "me" => SlashCommand::Me(args),
        "attach" => SlashCommand::Attach(args),
        "ws" => SlashCommand::Workspace(args),
        "theme" => SlashCommand::Theme(args),
        "status" => SlashCommand::Status(args),
        "clear" => SlashCommand::Clear,
        "help" => SlashCommand::Help,
        "quit" => SlashCommand::Quit,
        _ => return ParsedInput::UnknownCommand(format!("/{cmd_raw}")),
    };
    ParsedInput::Command(command)
}

fn find_spec(token_lower: &str) -> Option<&'static CommandSpec> {
    COMMAND_SPECS
        .iter()
        .find(|spec| spec.name == token_lower || spec.aliases.contains(&token_lower))
}

fn split_first_token(input: &str) -> (&str, &str) {
    let trimmed = input.trim_start();
    trimmed
        .find(char::is_whitespace)
        .map_or((trimmed, ""), |idx| {
            (&trimmed[..idx], trimmed[idx..].trim())
        })
}

fn non_empty(input: &str) -> Option<String> {
    let trimmed = input.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn parse_msg_args(args_raw: &str) -> SlashCommand {
    let (target_raw, text_raw) = split_first_token(args_raw);
    SlashCommand::Msg {
        target: non_empty(target_raw),
        text: non_empty(text_raw),
    }
}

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

#[cfg(test)]
mod tests {
    use super::{
        COMMAND_SPECS, CompletionContext, ParsedInput, SlashCommand, complete_slash, ghost_suffix,
        parse_input, prev_completion,
    };

    #[test]
    fn every_registered_command_and_alias_parses_cleanly() {
        for spec in COMMAND_SPECS {
            assert!(
                matches!(
                    parse_input(&format!("/{}", spec.name)),
                    ParsedInput::Command(_)
                ),
                "command /{} failed to parse",
                spec.name
            );
            for alias in spec.aliases {
                assert!(
                    matches!(parse_input(&format!("/{alias}")), ParsedInput::Command(_)),
                    "alias /{alias} failed to parse"
                );
            }
        }
    }

    #[test]
    fn parses_plain_messages_and_double_slash_escape() {
        assert_eq!(
            parse_input("  hello world  "),
            ParsedInput::Message("hello world".to_owned())
        );
        assert_eq!(
            parse_input("//join #general"),
            ParsedInput::Message("/join #general".to_owned())
        );
        assert_eq!(parse_input("//"), ParsedInput::Message("/".to_owned()));
    }

    #[test]
    fn parses_channel_and_message_slash_commands() {
        assert_eq!(
            parse_input("/join #general"),
            ParsedInput::Command(SlashCommand::Join(Some("#general".to_owned())))
        );
        assert_eq!(
            parse_input("/msg @alice hello there"),
            ParsedInput::Command(SlashCommand::Msg {
                target: Some("@alice".to_owned()),
                text: Some("hello there".to_owned()),
            })
        );
        assert_eq!(
            parse_input("/me waves"),
            ParsedInput::Command(SlashCommand::Me(Some("waves".to_owned())))
        );
    }

    #[test]
    fn rejects_unknown_slash_commands() {
        assert_eq!(
            parse_input("/foobar arg1"),
            ParsedInput::UnknownCommand("/foobar".to_owned())
        );
        assert_eq!(
            parse_input("/"),
            ParsedInput::UnknownCommand("/".to_owned())
        );
    }

    #[test]
    fn fuzzy_autocomplete_ghost_text_and_reverse_cycle_work() {
        let ctx = CompletionContext {
            channels: &["general".to_owned(), "engineering".to_owned()],
            dm_users: &[],
            workspaces: &[],
        };
        let fuzzy = complete_slash("/tm", &ctx);
        assert_eq!(fuzzy.first().map(|c| c.label.as_str()), Some("/theme"));

        let prefix = complete_slash("/th", &ctx);
        assert_eq!(ghost_suffix("/th", &prefix), Some("eme".to_owned()));

        let themes = complete_slash("/theme ", &ctx);
        assert_eq!(themes.len(), kerm_tui::ThemePreset::ALL.len());
        let last = prev_completion(&themes[0].insert, &themes);
        assert_eq!(last, themes.last().map(|c| c.insert.as_str()));

        // U+212A (3 bytes) folds to 'k' (1 byte); must not panic on multi-byte suffix.
        let unicode_candidates = [super::SlashCompletion {
            label: "#k🦀".to_owned(),
            insert: "/join k🦀".to_owned(),
        }];
        assert_eq!(
            ghost_suffix("/join \u{212A}", &unicode_candidates),
            Some("🦀".to_owned())
        );
    }
}
