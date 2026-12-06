//! IRC-style slash command parser for the `kirck` composer.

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

/// Supported v0.1 slash commands.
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
    /// `/ws [name]` — list accessible workspaces or switch to `name`.
    Workspace(Option<String>),
    /// `/theme [preset]` — show or hot-swap the active theme preset.
    Theme(Option<String>),
    /// `/status [state]` — open the status picker or set presence (`online`, `away`, `dnd`, `offline`).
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
    let args = non_empty(args_raw);

    match cmd_lower.as_str() {
        "join" => ParsedInput::Command(SlashCommand::Join(args)),
        "msg" => ParsedInput::Command(parse_msg_args(args_raw)),
        "me" => ParsedInput::Command(SlashCommand::Me(args)),
        "ws" => ParsedInput::Command(SlashCommand::Workspace(args)),
        "theme" => ParsedInput::Command(SlashCommand::Theme(args)),
        "status" => ParsedInput::Command(SlashCommand::Status(args)),
        "clear" => ParsedInput::Command(SlashCommand::Clear),
        "help" | "?" => ParsedInput::Command(SlashCommand::Help),
        "quit" | "q" => ParsedInput::Command(SlashCommand::Quit),
        _ => ParsedInput::UnknownCommand(format!("/{cmd_raw}")),
    }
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
    /// Full composer line inserted when accepted with `Tab`.
    pub(crate) insert: String,
}

/// Dynamic workspace candidates supplied by `AppState` for argument completion.
pub(crate) struct CompletionContext<'a> {
    pub(crate) channels: &'a [String],
    pub(crate) dm_users: &'a [String],
    pub(crate) workspaces: &'a [String],
}

const SLASH_COMMANDS: &[(&str, bool)] = &[
    ("/join", true),
    ("/msg", true),
    ("/me", true),
    ("/ws", true),
    ("/theme", true),
    ("/status", true),
    ("/clear", false),
    ("/help", false),
    ("/quit", false),
];

/// Computes inline autocomplete candidates for a single-line `/...` composer buffer.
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
            if arg.contains(char::is_whitespace) {
                return Vec::new();
            }
            complete_command_arg(&cmd, arg, ctx)
        }
    }
}

/// Picks the next completion to insert when the user presses `Tab`.
#[must_use]
pub(crate) fn next_completion<'a>(
    current: &str,
    candidates: &'a [SlashCompletion],
) -> Option<&'a str> {
    if candidates.is_empty() {
        return None;
    }
    if let Some(pos) = candidates.iter().position(|c| c.insert == current) {
        if candidates.len() == 1 {
            return None;
        }
        return Some(&candidates[(pos + 1) % candidates.len()].insert);
    }
    Some(&candidates[0].insert)
}

fn complete_command_name(prefix: &str) -> Vec<SlashCompletion> {
    let lower = prefix.to_ascii_lowercase();
    SLASH_COMMANDS
        .iter()
        .filter(|(cmd, _)| cmd.starts_with(&lower))
        .map(|(cmd, takes_arg)| SlashCompletion {
            label: (*cmd).to_owned(),
            insert: if *takes_arg {
                format!("{cmd} ")
            } else {
                (*cmd).to_owned()
            },
        })
        .collect()
}

fn complete_command_arg(cmd: &str, arg: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    match cmd {
        "/theme" => complete_from_list(
            crate::theme::ThemePreset::ALL.iter().map(|p| p.as_str()),
            arg,
            "",
            |v| format!("/theme {v}"),
        ),
        "/status" => complete_from_list(
            kchat_api::models::user::PresenceState::STANDARD
                .iter()
                .map(kchat_api::models::user::PresenceState::as_str),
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
            if lower.starts_with(&needle) {
                Some((0, item))
            } else if lower.contains(&needle) {
                Some((1, item))
            } else {
                None
            }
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

#[cfg(test)]
mod tests {
    use super::{ParsedInput, SlashCommand, parse_input};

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
            parse_input("/JOIN"),
            ParsedInput::Command(SlashCommand::Join(None))
        );
        assert_eq!(
            parse_input("/msg @alice hello there"),
            ParsedInput::Command(SlashCommand::Msg {
                target: Some("@alice".to_owned()),
                text: Some("hello there".to_owned()),
            })
        );
        assert_eq!(
            parse_input("/msg bob"),
            ParsedInput::Command(SlashCommand::Msg {
                target: Some("bob".to_owned()),
                text: None,
            })
        );
        assert_eq!(
            parse_input("/me waves enthusiastically"),
            ParsedInput::Command(SlashCommand::Me(Some("waves enthusiastically".to_owned())))
        );
    }

    #[test]
    fn parses_workspace_theme_and_session_slash_commands() {
        assert_eq!(
            parse_input("/ws acme"),
            ParsedInput::Command(SlashCommand::Workspace(Some("acme".to_owned())))
        );
        assert_eq!(
            parse_input("/ws"),
            ParsedInput::Command(SlashCommand::Workspace(None))
        );
        assert_eq!(
            parse_input("/theme tokyo"),
            ParsedInput::Command(SlashCommand::Theme(Some("tokyo".to_owned())))
        );
        assert_eq!(
            parse_input("/clear"),
            ParsedInput::Command(SlashCommand::Clear)
        );
        assert_eq!(
            parse_input("/help"),
            ParsedInput::Command(SlashCommand::Help)
        );
        assert_eq!(parse_input("/?"), ParsedInput::Command(SlashCommand::Help));
        assert_eq!(
            parse_input("/quit"),
            ParsedInput::Command(SlashCommand::Quit)
        );
        assert_eq!(parse_input("/q"), ParsedInput::Command(SlashCommand::Quit));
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
    fn theme_completions_match_theme_preset_registry() {
        let ctx = super::CompletionContext {
            channels: &[],
            dm_users: &[],
            workspaces: &[],
        };
        let completions = super::complete_slash("/theme ", &ctx);
        assert_eq!(completions.len(), crate::theme::ThemePreset::ALL.len());
        for preset in crate::theme::ThemePreset::ALL {
            assert!(completions.iter().any(|c| c.label == preset.as_str()
                && crate::theme::ThemePreset::parse_name(&c.label) == Some(*preset)));
        }
    }
}
