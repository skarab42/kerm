//! Single-source-of-truth slash command registry, parser, and fuzzy autocomplete engine.

mod complete;

pub(crate) use self::complete::{
    CompletionContext, SlashCompletion, complete_slash, ghost_suffix, next_completion,
    prev_completion,
};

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
