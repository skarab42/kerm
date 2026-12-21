//! Locale-agnostic domain slash command registry, parser, and fuzzy argument completion shared
//! across `kerm-chat` frontends.

mod complete;
pub mod inline;
mod server;

use kerm_app::{CommandDef, SlashInput, parse_slash_input};
use kerm_chat_api::models::user::PresenceState;

pub use self::{
    complete::{
        CompletionContext, SlashCompletion, complete_command_names_with_server,
        complete_domain_arg, complete_slash,
    },
    inline::{complete_channels, complete_emojis, complete_inline_token, complete_mentions},
    server::{
        AUTOCOMPLETE_HIDDEN_SERVER_COMMANDS, ServerCommand, WEB_ONLY_SERVER_COMMANDS,
        collides_with_local, is_execution_blocked_web_only, is_hidden_from_autocomplete,
        normalize_server_commands,
    },
};

/// Canonical registry of UI-agnostic domain chat slash commands in display order.
///
/// Frontend-specific commands (such as `/theme`, `/keymap`, `/mouse`) and localized description
/// keys belong in the frontend shell rather than `kerm-chat-core`.
pub const COMMAND_SPECS: &[CommandDef] = &[
    CommandDef {
        name: "join",
        aliases: &[],
        usage: "/join <channel>",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "msg",
        aliases: &[],
        usage: "/msg [user] [text]",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "meet",
        aliases: &[],
        usage: "/meet [target|web|decline|cancel]",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "me",
        aliases: &[],
        usage: "/me <action>",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "mute",
        aliases: &[],
        usage: "/mute [target]",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "unmute",
        aliases: &[],
        usage: "/unmute [target]",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "search",
        aliases: &[],
        usage: "/search [query]",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "saved",
        aliases: &["flagged"],
        usage: "/saved",
        takes_arg: false,
        description_key: "",
    },
    CommandDef {
        name: "pin",
        aliases: &[],
        usage: "/pin",
        takes_arg: false,
        description_key: "",
    },
    CommandDef {
        name: "pins",
        aliases: &["pinned"],
        usage: "/pins",
        takes_arg: false,
        description_key: "",
    },
    CommandDef {
        name: "reminders",
        aliases: &[],
        usage: "/reminders",
        takes_arg: false,
        description_key: "",
    },
    CommandDef {
        name: "attach",
        aliases: &["upload"],
        usage: "/attach <path>",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "ws",
        aliases: &[],
        usage: "/ws [name]",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "status",
        aliases: &[],
        usage: "/status [state]",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "threads",
        aliases: &[],
        usage: "/threads [all|unread]",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "drafts",
        aliases: &[],
        usage: "/drafts [drafts|scheduled]",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "schedule",
        aliases: &[],
        usage: "/schedule [when] [message]",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "notify",
        aliases: &[],
        usage: "/notify [off|mentions|all|test|channel [target]]",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "update",
        aliases: &[],
        usage: "/update [daily|weekly|startup|off]",
        takes_arg: true,
        description_key: "",
    },
    CommandDef {
        name: "clear",
        aliases: &[],
        usage: "/clear",
        takes_arg: false,
        description_key: "",
    },
    CommandDef {
        name: "help",
        aliases: &["?", "shortcuts"],
        usage: "/help | /?",
        takes_arg: false,
        description_key: "",
    },
    CommandDef {
        name: "logout",
        aliases: &[],
        usage: "/logout",
        takes_arg: false,
        description_key: "",
    },
    CommandDef {
        name: "quit",
        aliases: &["q"],
        usage: "/quit | /q",
        takes_arg: false,
        description_key: "",
    },
];

/// Result of parsing trimmed composer input against domain commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedInput {
    /// Normal chat message to send verbatim to the active channel.
    Message(String),
    /// Recognized domain IRC slash command.
    Command(SlashCommand),
    /// Unrecognized local `/...` command (not matching domain specs; frontends may dispatch it
    /// to server slash-command execution or reject it locally).
    UnknownCommand(String),
}

/// Supported UI-agnostic domain chat slash commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlashCommand {
    /// `/join <channel>` — jump to a channel in the active workspace.
    Join(Option<String>),
    /// `/msg [user] [text]` — open the DM user picker or open/create a DM and optionally send `text`.
    Msg {
        /// Optional target username or display query.
        target: Option<String>,
        /// Optional initial DM text to send immediately.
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
    /// `/pin` — pin or unpin the selected message in the active channel or thread.
    Pin,
    /// `/pins` (alias `/pinned`) — open the channel Pinned Posts modal.
    Pins,
    /// `/reminders` — open the active message reminders modal.
    Reminders,
    /// `/threads [all|unread]` — open the dedicated Threads view.
    Threads(Option<String>),
    /// `/drafts [drafts|scheduled]` — open the dedicated Drafts & Scheduled view.
    Drafts(Option<String>),
    /// `/schedule [when] [message]` — schedule a message for later delivery.
    Schedule(Option<String>),
    /// `/attach <path | clipboard>` (alias `/upload`) — queue a file or clipboard image.
    Attach(Option<String>),
    /// `/ws [name]` — open the workspace picker or switch to `name`.
    Workspace(Option<String>),
    /// `/notify [off|mentions|all|test|channel [target]]` — configure or test notifications.
    Notify(Option<String>),
    /// `/update [daily|weekly|startup|off]` — check for updates or set automatic check cadence.
    Update(Option<String>),
    /// `/status [state]` — open the status picker or set presence directly.
    Status(Option<String>),
    /// `/clear` — clear the local message view for the active channel.
    Clear,
    /// `/help` or `/?` — open interactive help.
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
    pub const fn is_persistable(&self) -> bool {
        !matches!(
            self,
            Self::Me(_) | Self::Msg { text: Some(_), .. } | Self::Schedule(Some(_))
        )
    }
}

/// Returns `true` when `raw` is a single-line, non-message-bearing domain slash command safe to
/// persist in or load from the shared command history file.
#[must_use]
pub fn is_persistable_command(raw: &str) -> bool {
    let trimmed = raw.trim();
    kerm_core::is_persistable_slash_command(trimmed)
        && matches!(parse_input(trimmed), ParsedInput::Command(cmd) if cmd.is_persistable())
}

/// Parses composer input into a chat message, known domain [`SlashCommand`], or unknown command.
///
/// A doubled leading slash (`//foo`) escapes command parsing and yields a literal message (`/foo`).
#[must_use]
pub fn parse_input(raw: &str) -> ParsedInput {
    match parse_slash_input(raw, COMMAND_SPECS) {
        SlashInput::Message(msg) => ParsedInput::Message(msg),
        SlashInput::Unknown(cmd) => {
            if let Some(state) = cmd
                .strip_prefix('/')
                .and_then(PresenceState::parse_standard)
            {
                return ParsedInput::Command(SlashCommand::Status(Some(state.as_str().to_owned())));
            }
            ParsedInput::UnknownCommand(cmd)
        }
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
                "pin" => SlashCommand::Pin,
                "pins" => SlashCommand::Pins,
                "reminders" => SlashCommand::Reminders,
                "threads" => SlashCommand::Threads(opt_arg),
                "drafts" => SlashCommand::Drafts(opt_arg),
                "schedule" => SlashCommand::Schedule(opt_arg),
                "attach" => SlashCommand::Attach(opt_arg),
                "ws" => SlashCommand::Workspace(opt_arg),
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
    use super::{COMMAND_SPECS, ParsedInput, SlashCommand, parse_input};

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
    fn persistable_command_excludes_message_bearing_commands() {
        assert!(!super::is_persistable_command("/me waves"));
        assert!(!super::is_persistable_command("  /ME waves  "));
        assert!(!super::is_persistable_command("/me"));
        assert!(!super::is_persistable_command("/msg @alice secret dm"));
        assert!(!super::is_persistable_command("  /MSG @alice secret dm "));
        assert!(!super::is_persistable_command("plain message"));
        assert!(!super::is_persistable_command("//status away"));
        assert!(!super::is_persistable_command("/status away\nsecond line"));
        assert!(!super::is_persistable_command("/unknown arg"));

        assert!(super::is_persistable_command("/msg @alice"));
        assert!(super::is_persistable_command("  /status away  "));
        assert!(super::is_persistable_command("/join #general"));
        assert!(super::is_persistable_command("/online"));
        assert!(super::is_persistable_command("  /AWAY  "));
        assert!(super::is_persistable_command("/dnd"));
        assert!(super::is_persistable_command("/offline"));
    }

    #[test]
    fn parses_shortcuts_alias_and_quick_presence_commands() {
        assert_eq!(
            parse_input("/shortcuts"),
            ParsedInput::Command(SlashCommand::Help)
        );
        assert_eq!(
            parse_input("/SHORTCUTS"),
            ParsedInput::Command(SlashCommand::Help)
        );
        for (raw, expected) in [
            ("/online", "online"),
            ("  /AWAY  ", "away"),
            ("/dnd ", "dnd"),
            ("/offline", "offline"),
        ] {
            assert_eq!(
                parse_input(raw),
                ParsedInput::Command(SlashCommand::Status(Some(expected.to_owned()))),
                "quick presence command {raw:?} failed"
            );
        }
        assert_eq!(
            parse_input("//online"),
            ParsedInput::Message("/online".to_owned())
        );
    }

    #[test]
    fn parses_reminders_command_and_marks_it_persistable() {
        assert_eq!(
            parse_input("/reminders"),
            ParsedInput::Command(SlashCommand::Reminders)
        );
        assert_eq!(
            parse_input("  /REMINDERS  "),
            ParsedInput::Command(SlashCommand::Reminders)
        );
        assert!(super::is_persistable_command("/reminders"));
    }

    #[test]
    fn parses_pin_command_and_marks_it_persistable() {
        assert_eq!(parse_input("/pin"), ParsedInput::Command(SlashCommand::Pin));
        assert_eq!(
            parse_input("  /PIN  "),
            ParsedInput::Command(SlashCommand::Pin)
        );
        assert!(super::is_persistable_command("/pin"));
    }

    #[test]
    fn parses_pins_command_and_alias_and_marks_them_persistable() {
        assert_eq!(
            parse_input("/pins"),
            ParsedInput::Command(SlashCommand::Pins)
        );
        assert_eq!(
            parse_input("  /PINS  "),
            ParsedInput::Command(SlashCommand::Pins)
        );
        assert_eq!(
            parse_input("/pinned"),
            ParsedInput::Command(SlashCommand::Pins)
        );
        assert_eq!(
            parse_input("  /PINNED  "),
            ParsedInput::Command(SlashCommand::Pins)
        );
        assert!(super::is_persistable_command("/pins"));
        assert!(super::is_persistable_command("/pinned"));
    }
}
