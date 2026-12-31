//! Locale-agnostic domain slash command registry, parser, and fuzzy argument completion shared
//! across `kerm-chat` frontends.

mod category;
mod complete;
pub mod inline;
mod server;
mod specs;

use kerm_app::{SlashInput, parse_slash_input};
use kerm_chat_api::models::user::PresenceState;

pub use self::{
    category::{CategoryCommand, parse_category_args},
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
    specs::COMMAND_SPECS,
};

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

/// Parsed argument for `/unreads [on|off]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnreadsArg {
    /// No argument: toggle the top `UNREADS` section.
    Toggle,
    /// Explicit `on`/`off` (`true`/`false`/`1`/`0`) value.
    Set(bool),
    /// Unrecognized non-empty argument: display usage error.
    Usage,
}

/// Parsed subcommand for `/channel <create|privacy|archive|unarchive|convert>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelCommand {
    /// `/channel create` — open the interactive Create Channel modal.
    Create,
    /// `/channel privacy` — toggle public ↔ private privacy on the active channel.
    Privacy,
    /// `/channel archive` — archive the active channel after confirmation.
    Archive,
    /// `/channel unarchive` — open the channel browser on the Archived tab to restore a channel.
    Unarchive,
    /// `/channel convert [name]` — convert the active group message into a private channel.
    Convert(Option<String>),
    /// Missing or unrecognized subcommand: display usage error.
    Usage,
}

/// Parses arguments following `/channel`.
#[must_use]
pub fn parse_channel_args(raw: &str) -> ChannelCommand {
    let trimmed = raw.trim();
    let (sub, rest) = trimmed
        .find(char::is_whitespace)
        .map_or((trimmed, ""), |idx| {
            (&trimmed[..idx], trimmed[idx..].trim())
        });
    match sub.to_ascii_lowercase().as_str() {
        "create" if rest.is_empty() => ChannelCommand::Create,
        "privacy" if rest.is_empty() => ChannelCommand::Privacy,
        "archive" if rest.is_empty() => ChannelCommand::Archive,
        "unarchive" if rest.is_empty() => ChannelCommand::Unarchive,
        "convert" => ChannelCommand::Convert(non_empty(rest)),
        _ => ChannelCommand::Usage,
    }
}

/// Supported UI-agnostic domain chat slash commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlashCommand {
    /// `/join <channel>` — jump to a channel in the active workspace.
    Join(Option<String>),
    /// `/browse` (alias `/channels`) — open the workspace channel browser modal.
    Browse,
    /// `/channel <create|privacy|archive|unarchive|convert>` — manage channels.
    Channel(ChannelCommand),
    /// `/info` — open the Channel Info & Members panel on the Info tab.
    Info,
    /// `/members` — open the Channel Info & Members panel on the Members tab.
    Members,
    /// `/rename [name]` — open the rename modal or rename the active channel directly.
    Rename(Option<String>),
    /// `/header [text]` — open the header modal or update the active channel's header directly.
    Header(Option<String>),
    /// `/purpose [text]` — open the purpose modal or update the active channel's purpose directly.
    Purpose(Option<String>),
    /// `/archive` — archive the active channel after confirmation.
    Archive,
    /// `/unarchive [query]` — browse archived channels (optionally prefiltered) to restore one.
    Unarchive(Option<String>),
    /// `/privacy` — convert the active channel between public and private after confirmation.
    Privacy,
    /// `/msg [user] [text]` — open the DM user picker or open/create a DM and optionally send `text`.
    Msg {
        /// Optional target username or display query.
        target: Option<String>,
        /// Optional initial DM text to send immediately.
        text: Option<String>,
    },
    /// `/close` — hide/close the active direct or group message from the sidebar.
    Close,
    /// `/meet [target|web|decline|cancel]` — start/join/manage a kMeet call from kerm-chat.
    Meet(Option<String>),
    /// `/me <action>` — send `_<action>_` in the active channel.
    Me(Option<String>),
    /// `/mute [channel|category]` — mute the active channel, a named channel, or a custom category.
    Mute(Option<String>),
    /// `/unmute [channel|category]` — unmute the active channel, a named channel, or a custom category.
    Unmute(Option<String>),
    /// `/fav [channel]` (alias `/favorite`) — toggle favorite status on the active or named channel.
    Favorite(Option<String>),
    /// `/category <subcommand> ...` — manage sidebar categories (`create`, `rename`, `delete`, `move`, `sort`, `read`).
    Category(CategoryCommand),
    /// `/unreads [on|off]` — toggle or set the optional top `UNREADS` sidebar section.
    Unreads(UnreadsArg),
    /// `/search [query]` — open global workspace search (submitting `query` if provided).
    Search(Option<String>),
    /// `/mentions` — open recent mentions across the workspace.
    Mentions,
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
    /// `/priority [standard|important|urgent] [ack] [persistent]` — set composer message priority.
    Priority(Option<String>),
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
    /// `/collapse` — collapse link and image previews across all channels.
    Collapse,
    /// `/expand` — expand link and image previews across all channels.
    Expand,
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
            Self::Me(_)
                | Self::Msg { text: Some(_), .. }
                | Self::Schedule(Some(_))
                | Self::Rename(Some(_))
                | Self::Header(Some(_))
                | Self::Purpose(Some(_))
                | Self::Channel(ChannelCommand::Convert(Some(_)))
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
        SlashInput::Command { canonical, args } => parse_canonical_command(canonical, args)
            .map_or_else(
                || ParsedInput::UnknownCommand(format!("/{canonical}")),
                ParsedInput::Command,
            ),
    }
}

fn parse_canonical_command(canonical: &str, args: &str) -> Option<SlashCommand> {
    let opt_arg = non_empty(args);
    let command = match canonical {
        "join" => SlashCommand::Join(opt_arg),
        "browse" => SlashCommand::Browse,
        "channel" => SlashCommand::Channel(parse_channel_args(args)),
        "info" => SlashCommand::Info,
        "members" => SlashCommand::Members,
        "rename" => SlashCommand::Rename(opt_arg),
        "header" => SlashCommand::Header(opt_arg),
        "purpose" => SlashCommand::Purpose(opt_arg),
        "archive" => SlashCommand::Archive,
        "unarchive" => SlashCommand::Unarchive(opt_arg),
        "privacy" => SlashCommand::Privacy,
        "msg" => parse_msg_args(args),
        "close" => SlashCommand::Close,
        "meet" => SlashCommand::Meet(opt_arg),
        "me" => SlashCommand::Me(opt_arg),
        "mute" => SlashCommand::Mute(opt_arg),
        "unmute" => SlashCommand::Unmute(opt_arg),
        "fav" => SlashCommand::Favorite(opt_arg),
        "category" => SlashCommand::Category(parse_category_args(args)),
        "unreads" => SlashCommand::Unreads(parse_unreads_arg(args)),
        "search" => SlashCommand::Search(opt_arg),
        "mentions" => SlashCommand::Mentions,
        "saved" => SlashCommand::Saved,
        "pin" => SlashCommand::Pin,
        "pins" => SlashCommand::Pins,
        "reminders" => SlashCommand::Reminders,
        "threads" => SlashCommand::Threads(opt_arg),
        "drafts" => SlashCommand::Drafts(opt_arg),
        "schedule" => SlashCommand::Schedule(opt_arg),
        "priority" => SlashCommand::Priority(opt_arg),
        "attach" => SlashCommand::Attach(opt_arg),
        "ws" => SlashCommand::Workspace(opt_arg),
        "notify" => SlashCommand::Notify(opt_arg),
        "update" => SlashCommand::Update(opt_arg),
        "status" => SlashCommand::Status(opt_arg),
        "collapse" => SlashCommand::Collapse,
        "expand" => SlashCommand::Expand,
        "clear" => SlashCommand::Clear,
        "help" => SlashCommand::Help,
        "logout" => SlashCommand::Logout,
        "quit" => SlashCommand::Quit,
        _ => return None,
    };
    Some(command)
}

fn non_empty(input: &str) -> Option<String> {
    let trimmed = input.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn parse_unreads_arg(raw: &str) -> UnreadsArg {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" => UnreadsArg::Toggle,
        "on" | "true" | "1" => UnreadsArg::Set(true),
        "off" | "false" | "0" => UnreadsArg::Set(false),
        _ => UnreadsArg::Usage,
    }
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

    #[test]
    fn parses_fav_and_category_move_commands_and_marks_them_persistable() {
        assert_eq!(
            parse_input("/fav"),
            ParsedInput::Command(SlashCommand::Favorite(None))
        );
        assert_eq!(
            parse_input("/favorite #general"),
            ParsedInput::Command(SlashCommand::Favorite(Some("#general".to_owned())))
        );
        assert_eq!(
            parse_input("/category move #general My Team"),
            ParsedInput::Command(SlashCommand::Category(super::CategoryCommand::Move {
                channel: "#general".to_owned(),
                category: "My Team".to_owned(),
            }))
        );
        assert_eq!(
            parse_input("/category"),
            ParsedInput::Command(SlashCommand::Category(super::CategoryCommand::Usage))
        );
        assert!(super::is_persistable_command("/fav"));
        assert!(super::is_persistable_command("/fav #general"));
        assert!(super::is_persistable_command(
            "/category move #general favorites"
        ));
    }

    #[test]
    fn parses_unreads_command_and_marks_it_persistable() {
        assert_eq!(
            parse_input("/unreads"),
            ParsedInput::Command(SlashCommand::Unreads(super::UnreadsArg::Toggle))
        );
        assert_eq!(
            parse_input("/unreads on"),
            ParsedInput::Command(SlashCommand::Unreads(super::UnreadsArg::Set(true)))
        );
        assert_eq!(
            parse_input("  /UNREADS  OFF  "),
            ParsedInput::Command(SlashCommand::Unreads(super::UnreadsArg::Set(false)))
        );
        assert_eq!(
            parse_input("/unreads of"),
            ParsedInput::Command(SlashCommand::Unreads(super::UnreadsArg::Usage))
        );
        assert!(super::is_persistable_command("/unreads"));
        assert!(super::is_persistable_command("/unreads on"));
        assert!(super::is_persistable_command("/unreads off"));
    }

    #[test]
    fn parses_mentions_command_and_marks_it_persistable() {
        assert_eq!(
            parse_input("/mentions"),
            ParsedInput::Command(SlashCommand::Mentions)
        );
        assert_eq!(
            parse_input("  /MENTIONS  "),
            ParsedInput::Command(SlashCommand::Mentions)
        );
        assert!(super::is_persistable_command("/mentions"));
    }

    #[test]
    fn parses_browse_command_and_alias_and_marks_them_persistable() {
        assert_eq!(
            parse_input("/browse"),
            ParsedInput::Command(SlashCommand::Browse)
        );
        assert_eq!(
            parse_input("  /BROWSE  "),
            ParsedInput::Command(SlashCommand::Browse)
        );
        assert_eq!(
            parse_input("/channels"),
            ParsedInput::Command(SlashCommand::Browse)
        );
        assert_eq!(
            parse_input("  /CHANNELS  "),
            ParsedInput::Command(SlashCommand::Browse)
        );
        assert!(super::is_persistable_command("/browse"));
        assert!(super::is_persistable_command("/channels"));
    }

    #[test]
    fn parses_channel_lifecycle_commands_and_enforces_persistability() {
        assert_eq!(
            parse_input("/channel create"),
            ParsedInput::Command(SlashCommand::Channel(super::ChannelCommand::Create))
        );
        assert_eq!(
            parse_input("  /CHANNEL   CREATE  "),
            ParsedInput::Command(SlashCommand::Channel(super::ChannelCommand::Create))
        );
        assert_eq!(
            parse_input("/channel"),
            ParsedInput::Command(SlashCommand::Channel(super::ChannelCommand::Usage))
        );
        assert_eq!(
            parse_input("/channel unknown"),
            ParsedInput::Command(SlashCommand::Channel(super::ChannelCommand::Usage))
        );
        assert_eq!(
            parse_input("/rename"),
            ParsedInput::Command(SlashCommand::Rename(None))
        );
        assert_eq!(
            parse_input("/rename Platform Ops"),
            ParsedInput::Command(SlashCommand::Rename(Some("Platform Ops".to_owned())))
        );
        assert_eq!(
            parse_input("/header"),
            ParsedInput::Command(SlashCommand::Header(None))
        );
        assert_eq!(
            parse_input("/header Deploy freeze until Monday"),
            ParsedInput::Command(SlashCommand::Header(Some(
                "Deploy freeze until Monday".to_owned()
            )))
        );
        assert_eq!(
            parse_input("/purpose"),
            ParsedInput::Command(SlashCommand::Purpose(None))
        );
        assert_eq!(
            parse_input("/purpose Incident triage"),
            ParsedInput::Command(SlashCommand::Purpose(Some("Incident triage".to_owned())))
        );

        assert!(super::is_persistable_command("/channel create"));
        assert!(super::is_persistable_command("/rename"));
        assert!(super::is_persistable_command("/header"));
        assert!(super::is_persistable_command("/purpose"));
        assert!(!super::is_persistable_command("/rename Secret Project"));
        assert!(!super::is_persistable_command("/header Secret topic"));
        assert!(!super::is_persistable_command("/purpose Secret purpose"));
    }

    #[test]
    fn parses_archive_unarchive_and_privacy_commands() {
        assert_eq!(
            parse_input("/channel privacy"),
            ParsedInput::Command(SlashCommand::Channel(super::ChannelCommand::Privacy))
        );
        assert_eq!(
            parse_input("  /CHANNEL  ARCHIVE "),
            ParsedInput::Command(SlashCommand::Channel(super::ChannelCommand::Archive))
        );
        assert_eq!(
            parse_input("/channel unarchive"),
            ParsedInput::Command(SlashCommand::Channel(super::ChannelCommand::Unarchive))
        );
        assert_eq!(
            parse_input("/archive"),
            ParsedInput::Command(SlashCommand::Archive)
        );
        assert_eq!(
            parse_input("/unarchive"),
            ParsedInput::Command(SlashCommand::Unarchive(None))
        );
        assert_eq!(
            parse_input("/unarchive legacy"),
            ParsedInput::Command(SlashCommand::Unarchive(Some("legacy".to_owned())))
        );
        assert_eq!(
            parse_input("/privacy"),
            ParsedInput::Command(SlashCommand::Privacy)
        );

        for cmd in [
            "/channel privacy",
            "/channel archive",
            "/channel unarchive",
            "/channel convert",
            "/archive",
            "/unarchive",
            "/unarchive legacy",
            "/privacy",
        ] {
            assert!(super::is_persistable_command(cmd), "{cmd} should persist");
        }
    }

    #[test]
    fn parses_channel_convert_subcommand_and_persistability() {
        assert_eq!(
            parse_input("/channel convert"),
            ParsedInput::Command(SlashCommand::Channel(super::ChannelCommand::Convert(None)))
        );
        assert_eq!(
            parse_input("  /CHANNEL   CONVERT  "),
            ParsedInput::Command(SlashCommand::Channel(super::ChannelCommand::Convert(None)))
        );
        assert_eq!(
            parse_input("/channel convert Platform Squad"),
            ParsedInput::Command(SlashCommand::Channel(super::ChannelCommand::Convert(Some(
                "Platform Squad".to_owned()
            ))))
        );
        assert_eq!(
            parse_input("/channel create extra"),
            ParsedInput::Command(SlashCommand::Channel(super::ChannelCommand::Usage))
        );
        assert!(super::is_persistable_command("/channel convert"));
        assert!(!super::is_persistable_command(
            "/channel convert Secret Squad"
        ));
    }

    #[test]
    fn parses_and_completes_close_command_and_marks_it_persistable() {
        assert_eq!(
            parse_input("/close"),
            ParsedInput::Command(SlashCommand::Close)
        );
        assert_eq!(
            parse_input("  /CLOSE  "),
            ParsedInput::Command(SlashCommand::Close)
        );
        assert!(super::is_persistable_command("/close"));

        let ctx = super::CompletionContext {
            channels: &[],
            dm_users: &[],
            categories: &[],
            workspaces: &[],
            server_commands: &[],
        };
        let completions = super::complete_slash("/clo", &ctx);
        assert_eq!(
            completions.first().map(|c| c.label.as_str()),
            Some("/close")
        );
        assert_eq!(
            completions.first().map(|c| c.insert.as_str()),
            Some("/close")
        );
    }

    #[test]
    fn parses_info_and_members_commands_and_marks_them_persistable() {
        assert_eq!(
            parse_input("/info"),
            ParsedInput::Command(SlashCommand::Info)
        );
        assert_eq!(
            parse_input("  /INFO  "),
            ParsedInput::Command(SlashCommand::Info)
        );
        assert_eq!(
            parse_input("/members"),
            ParsedInput::Command(SlashCommand::Members)
        );
        assert_eq!(
            parse_input("  /MEMBERS  "),
            ParsedInput::Command(SlashCommand::Members)
        );
        assert!(super::is_persistable_command("/info"));
        assert!(super::is_persistable_command("/members"));
    }

    #[test]
    fn parses_priority_command_and_marks_it_persistable() {
        assert_eq!(
            parse_input("/priority"),
            ParsedInput::Command(SlashCommand::Priority(None))
        );
        assert_eq!(
            parse_input("  /PRIORITY urgent ack persistent  "),
            ParsedInput::Command(SlashCommand::Priority(Some(
                "urgent ack persistent".to_owned()
            )))
        );
        assert!(super::is_persistable_command("/priority"));
        assert!(super::is_persistable_command("/priority urgent ack"));
    }

    #[test]
    fn parses_and_completes_collapse_and_expand_commands() {
        assert_eq!(
            parse_input("/collapse"),
            ParsedInput::Command(SlashCommand::Collapse)
        );
        assert_eq!(
            parse_input("  /COLLAPSE  "),
            ParsedInput::Command(SlashCommand::Collapse)
        );
        assert_eq!(
            parse_input("/expand"),
            ParsedInput::Command(SlashCommand::Expand)
        );
        assert_eq!(
            parse_input("  /EXPAND  "),
            ParsedInput::Command(SlashCommand::Expand)
        );
        assert!(super::is_persistable_command("/collapse"));
        assert!(super::is_persistable_command("/expand"));

        let ctx = super::CompletionContext {
            channels: &[],
            dm_users: &[],
            categories: &[],
            workspaces: &[],
            server_commands: &[],
        };
        let col = super::complete_slash("/col", &ctx);
        assert_eq!(col.first().map(|c| c.label.as_str()), Some("/collapse"));
        assert_eq!(col.first().map(|c| c.insert.as_str()), Some("/collapse"));

        let exp = super::complete_slash("/exp", &ctx);
        assert_eq!(exp.first().map(|c| c.label.as_str()), Some("/expand"));
        assert_eq!(exp.first().map(|c| c.insert.as_str()), Some("/expand"));
    }
}
