//! Single-source-of-truth slash command registry, parser, and fuzzy autocomplete engine.

mod complete;
mod inline_complete;

use kerm_tui::{CommandDef, SlashInput, parse_slash_input};

pub(crate) use self::{
    complete::{CompletionContext, SlashCompletion, complete_slash},
    inline_complete::complete_inline_token,
};

/// Canonical registry of all supported `kerm-chat` slash commands in display order.
pub(crate) const COMMAND_SPECS: &[CommandDef] = &[
    CommandDef {
        name: "join",
        aliases: &[],
        usage: "/join <channel>",
        takes_arg: true,
        description_key: "help_modal.cmd_join",
    },
    CommandDef {
        name: "msg",
        aliases: &[],
        usage: "/msg [user] [text]",
        takes_arg: true,
        description_key: "help_modal.cmd_msg",
    },
    CommandDef {
        name: "meet",
        aliases: &[],
        usage: "/meet [target|web|decline|cancel]",
        takes_arg: true,
        description_key: "help_modal.cmd_meet",
    },
    CommandDef {
        name: "me",
        aliases: &[],
        usage: "/me <action>",
        takes_arg: true,
        description_key: "help_modal.cmd_me",
    },
    CommandDef {
        name: "mute",
        aliases: &[],
        usage: "/mute [target]",
        takes_arg: true,
        description_key: "help_modal.cmd_mute",
    },
    CommandDef {
        name: "unmute",
        aliases: &[],
        usage: "/unmute [target]",
        takes_arg: true,
        description_key: "help_modal.cmd_unmute",
    },
    CommandDef {
        name: "search",
        aliases: &[],
        usage: "/search [query]",
        takes_arg: true,
        description_key: "help_modal.cmd_search",
    },
    CommandDef {
        name: "saved",
        aliases: &["flagged"],
        usage: "/saved",
        takes_arg: false,
        description_key: "help_modal.cmd_saved",
    },
    CommandDef {
        name: "attach",
        aliases: &["upload"],
        usage: "/attach <path>",
        takes_arg: true,
        description_key: "help_modal.cmd_attach",
    },
    CommandDef {
        name: "ws",
        aliases: &[],
        usage: "/ws [name]",
        takes_arg: true,
        description_key: "help_modal.cmd_ws",
    },
    CommandDef {
        name: "status",
        aliases: &[],
        usage: "/status [state]",
        takes_arg: true,
        description_key: "help_modal.cmd_status",
    },
    CommandDef {
        name: "theme",
        aliases: &[],
        usage: "/theme [name|new|edit|reload]",
        takes_arg: true,
        description_key: "help_modal.cmd_theme",
    },
    CommandDef {
        name: "threads",
        aliases: &[],
        usage: "/threads [all|unread]",
        takes_arg: true,
        description_key: "help_modal.cmd_threads",
    },
    CommandDef {
        name: "keymap",
        aliases: &[],
        usage: "/keymap [preset|edit|reload]",
        takes_arg: true,
        description_key: "help_modal.cmd_keymap",
    },
    CommandDef {
        name: "mouse",
        aliases: &[],
        usage: "/mouse [on|off]",
        takes_arg: true,
        description_key: "help_modal.cmd_mouse",
    },
    CommandDef {
        name: "notify",
        aliases: &[],
        usage: "/notify [off|mentions|all|test]",
        takes_arg: true,
        description_key: "help_modal.cmd_notify",
    },
    CommandDef {
        name: "update",
        aliases: &[],
        usage: "/update [daily|weekly|startup|off]",
        takes_arg: true,
        description_key: "help_modal.cmd_update",
    },
    CommandDef {
        name: "clear",
        aliases: &[],
        usage: "/clear",
        takes_arg: false,
        description_key: "help_modal.cmd_clear",
    },
    CommandDef {
        name: "help",
        aliases: &["?"],
        usage: "/help | /?",
        takes_arg: false,
        description_key: "help_modal.cmd_help",
    },
    CommandDef {
        name: "logout",
        aliases: &[],
        usage: "/logout",
        takes_arg: false,
        description_key: "help_modal.cmd_logout",
    },
    CommandDef {
        name: "quit",
        aliases: &["q"],
        usage: "/quit | /q",
        takes_arg: false,
        description_key: "help_modal.cmd_quit",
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
    /// `/msg [user] [text]` — open the DM user picker or open/create a DM and optionally send `text`.
    Msg {
        target: Option<String>,
        text: Option<String>,
    },
    /// `/meet [target|web|decline|cancel]` — start/join/manage a kMeet call from kerm-chat.
    Meet(Option<String>),
    /// `/me <action>` — send `_<action>_` in the active channel.
    Me(Option<String>),
    /// `/mute [channel|category]` — mute the active channel, a named channel, or a custom category.
    Mute(Option<String>),
    /// `/unmute [channel|category]` — unmute the active channel, a named channel, or a custom category.
    Unmute(Option<String>),
    /// `/search [query]` — open global workspace search (submitting `query` if provided).
    Search(Option<String>),
    /// `/saved` (alias `/flagged`) — open saved/flagged posts.
    Saved,
    /// `/threads [all|unread]` — open the dedicated Threads view.
    Threads(Option<String>),
    /// `/attach <path | clipboard>` (alias `/upload`) — queue a file or clipboard image.
    Attach(Option<String>),
    /// `/ws [name]` — open the workspace picker or switch to `name`.
    Workspace(Option<String>),
    /// `/theme [name|new <name>|edit [name]|reload]` — open theme picker, switch, create, edit, or reload.
    Theme(Option<String>),
    /// `/keymap [preset|edit|reload]` — open the keymap picker, switch preset, edit, or reload.
    Keymap(Option<String>),
    /// `/mouse [on|off]` — toggle or set terminal mouse capture.
    Mouse(Option<String>),
    /// `/notify [off|mentions|all|test]` — configure or test terminal & OS notifications.
    Notify(Option<String>),
    /// `/update [daily|weekly|startup|off]` — check for updates or set automatic check cadence.
    Update(Option<String>),
    /// `/status [state]` — open the status picker or set presence directly.
    Status(Option<String>),
    /// `/clear` — clear the local message view for the active channel.
    Clear,
    /// `/help` or `/?` — open the interactive help modal.
    Help,
    /// `/logout` — sign out, clear stored API tokens, and return to onboarding.
    Logout,
    /// `/quit` or `/q` — exit cleanly.
    Quit,
}

impl SlashCommand {
    /// Returns `true` when this command does not carry chat message text and is safe to store
    /// in the shared command history file.
    #[must_use]
    pub(crate) const fn is_persistable(&self) -> bool {
        !matches!(self, Self::Me(_) | Self::Msg { text: Some(_), .. })
    }
}

/// Returns `true` when `raw` is a single-line, non-message-bearing slash command safe to
/// persist in or load from the shared command history file.
#[must_use]
pub(crate) fn is_persistable_command(raw: &str) -> bool {
    let trimmed = raw.trim();
    kerm_core::is_persistable_slash_command(trimmed)
        && matches!(parse_input(trimmed), ParsedInput::Command(cmd) if cmd.is_persistable())
}

/// Parses composer input into a chat message, known [`SlashCommand`], or unknown command.
///
/// A doubled leading slash (`//foo`) escapes command parsing and yields a literal message (`/foo`).
#[must_use]
pub(crate) fn parse_input(raw: &str) -> ParsedInput {
    match parse_slash_input(raw, COMMAND_SPECS) {
        SlashInput::Message(msg) => ParsedInput::Message(msg),
        SlashInput::Unknown(cmd) => ParsedInput::UnknownCommand(cmd),
        SlashInput::Command { canonical, args } => {
            let opt_arg = non_empty(args);
            let command = match canonical {
                "join" => SlashCommand::Join(opt_arg),
                "msg" => parse_msg_args(args),
                "meet" => SlashCommand::Meet(opt_arg),
                "me" => SlashCommand::Me(opt_arg),
                "mute" => SlashCommand::Mute(opt_arg),
                "unmute" => SlashCommand::Unmute(opt_arg),
                "search" => SlashCommand::Search(opt_arg),
                "saved" => SlashCommand::Saved,
                "threads" => SlashCommand::Threads(opt_arg),
                "attach" => SlashCommand::Attach(opt_arg),
                "ws" => SlashCommand::Workspace(opt_arg),
                "theme" => SlashCommand::Theme(opt_arg),
                "keymap" => SlashCommand::Keymap(opt_arg),
                "mouse" => SlashCommand::Mouse(opt_arg),
                "notify" => SlashCommand::Notify(opt_arg),
                "update" => SlashCommand::Update(opt_arg),
                "status" => SlashCommand::Status(opt_arg),
                "clear" => SlashCommand::Clear,
                "help" => SlashCommand::Help,
                "logout" => SlashCommand::Logout,
                "quit" => SlashCommand::Quit,
                _ => return ParsedInput::UnknownCommand(format!("/{canonical}")),
            };
            ParsedInput::Command(command)
        }
    }
}

fn non_empty(input: &str) -> Option<String> {
    let trimmed = input.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn parse_msg_args(args_raw: &str) -> SlashCommand {
    let trimmed = args_raw.trim_start();
    let (target_raw, text_raw) = trimmed
        .find(char::is_whitespace)
        .map_or((trimmed, ""), |idx| {
            (&trimmed[..idx], trimmed[idx..].trim())
        });
    SlashCommand::Msg {
        target: non_empty(target_raw),
        text: non_empty(text_raw),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        COMMAND_SPECS, CompletionContext, ParsedInput, SlashCommand, complete_slash, parse_input,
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
        let themes_reg = kerm_tui::ThemeRegistry::builtin();
        let ctx = CompletionContext {
            channels: &["general".to_owned(), "engineering".to_owned()],
            dm_users: &[],
            categories: &[],
            workspaces: &[],
            themes: &themes_reg,
        };
        let fuzzy = complete_slash("/tm", &ctx);
        assert_eq!(fuzzy.first().map(|c| c.label.as_str()), Some("/theme"));

        let prefix = complete_slash("/th", &ctx);
        assert_eq!(
            kerm_tui::ghost_suffix("/th", &prefix),
            Some("eme".to_owned())
        );

        let themes = complete_slash("/theme ", &ctx);
        assert_eq!(themes.len(), kerm_tui::ThemePreset::ALL.len() + 3);
        let last = kerm_tui::prev_completion(&themes[0].insert, &themes);
        assert_eq!(last, themes.last().map(|c| c.insert.as_str()));

        // U+212A (3 bytes) folds to 'k' (1 byte); must not panic on multi-byte suffix.
        let unicode_candidates = [super::SlashCompletion {
            label: "#k🦀".to_owned(),
            insert: "/join k🦀".to_owned(),
        }];
        assert_eq!(
            kerm_tui::ghost_suffix("/join \u{212A}", &unicode_candidates),
            Some("🦀".to_owned())
        );
    }

    #[test]
    fn persistable_command_excludes_message_bearing_commands() {
        assert!(!super::is_persistable_command("/me waves"));
        assert!(!super::is_persistable_command("  /ME waves  "));
        assert!(!super::is_persistable_command("/me"));
        assert!(!super::is_persistable_command("/msg @alice secret dm"));
        assert!(!super::is_persistable_command("  /MSG @alice secret dm "));
        assert!(!super::is_persistable_command("plain message"));
        assert!(!super::is_persistable_command("//theme tokyo"));
        assert!(!super::is_persistable_command("/theme tokyo\nsecond line"));
        assert!(!super::is_persistable_command("/unknown arg"));

        assert!(super::is_persistable_command("/msg @alice"));
        assert!(super::is_persistable_command("/theme tokyo"));
        assert!(super::is_persistable_command("  /status away  "));
        assert!(super::is_persistable_command("/join #general"));
    }
}
