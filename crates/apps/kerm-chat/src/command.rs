//! TUI slash command registry, parser, argument completion, and inline `@mention`/`:emoji:`/
//! `~channel` autocomplete extending [`kerm_chat_core::command`] with TUI-only commands
//! (`/theme`, `/keymap`, `/mouse`) and localized `help_modal.*` description keys.

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use kerm_chat_api::models::{emoji::CustomEmoji, user::User};
pub(crate) use kerm_chat_core::command::{SlashCommand as DomainSlashCommand, SlashCompletion};
use kerm_chat_core::{
    command::{
        COMMAND_SPECS as DOMAIN_COMMAND_SPECS, CompletionContext as DomainCompletionContext,
        ParsedInput as DomainParsedInput, ServerCommand, complete_command_names_with_server,
        complete_domain_arg, parse_input as parse_domain_input,
    },
    domain::ChannelEntry,
};
use kerm_tui::{
    CommandDef, InlineToken, SlashInput, complete_from_list, complete_theme_names,
    completion::complete_named_subcommands, dispatch_slash_completion, parse_slash_input,
    sanitize_terminal_text,
};
use uuid::Uuid;

fn sanitize_completion(item: &SlashCompletion) -> SlashCompletion {
    SlashCompletion {
        label: sanitize_terminal_text(&item.label),
        insert: sanitize_terminal_text(&item.insert),
        hint: item
            .hint
            .as_deref()
            .map(sanitize_terminal_text)
            .filter(|s| !s.is_empty()),
        description: item
            .description
            .as_deref()
            .map(sanitize_terminal_text)
            .filter(|s| !s.is_empty()),
    }
}

/// Dispatches inline `@mention`, `:emoji:`, or `~channel` candidate lookup via `kerm-chat-core`
/// and applies terminal cell-width sanitization to candidate fields.
#[must_use]
pub(crate) fn complete_inline_token(
    token: InlineToken<'_>,
    users: &HashMap<Uuid, User>,
    channel_author_ids: &HashSet<Uuid>,
    custom_emojis: &[CustomEmoji],
    channels: &[ChannelEntry],
) -> Vec<SlashCompletion> {
    kerm_chat_core::command::inline::complete_inline_token(
        token,
        users,
        channel_author_ids,
        custom_emojis,
        channels,
    )
    .iter()
    .map(sanitize_completion)
    .collect()
}

const TUI_THEME_SPEC: CommandDef = CommandDef {
    name: "theme",
    aliases: &[],
    usage: "/theme [name|auto|new|edit|reload]",
    takes_arg: true,
    description_key: "help_modal.cmd_theme",
};

const TUI_KEYMAP_SPEC: CommandDef = CommandDef {
    name: "keymap",
    aliases: &[],
    usage: "/keymap [name|new|edit|reload|update]",
    takes_arg: true,
    description_key: "help_modal.cmd_keymap",
};

const TUI_MOUSE_SPEC: CommandDef = CommandDef {
    name: "mouse",
    aliases: &[],
    usage: "/mouse [on|off]",
    takes_arg: true,
    description_key: "help_modal.cmd_mouse",
};

const TUI_COMMAND_SPECS: &[CommandDef] = &[TUI_THEME_SPEC, TUI_KEYMAP_SPEC, TUI_MOUSE_SPEC];

static ALL_COMMAND_SPECS: LazyLock<Vec<CommandDef>> = LazyLock::new(|| {
    let mut specs = Vec::with_capacity(DOMAIN_COMMAND_SPECS.len() + TUI_COMMAND_SPECS.len());
    for &spec in DOMAIN_COMMAND_SPECS {
        specs.push(CommandDef {
            description_key: domain_description_key(spec.name),
            ..spec
        });
        if spec.name == "status" {
            specs.push(TUI_THEME_SPEC);
        } else if spec.name == "threads" {
            specs.push(TUI_KEYMAP_SPEC);
            specs.push(TUI_MOUSE_SPEC);
        }
    }
    specs
});

/// Canonical registry of all `kerm-chat` TUI slash commands (domain + TUI-only) in display order.
#[must_use]
pub(crate) fn command_specs() -> &'static [CommandDef] {
    ALL_COMMAND_SPECS.as_slice()
}

fn domain_description_key(name: &str) -> &'static str {
    match name {
        "join" => "help_modal.cmd_join",
        "browse" => "help_modal.cmd_browse",
        "channel" => "help_modal.cmd_channel",
        "info" => "help_modal.cmd_info",
        "members" => "help_modal.cmd_members",
        "rename" => "help_modal.cmd_rename",
        "header" => "help_modal.cmd_header",
        "purpose" => "help_modal.cmd_purpose",
        "archive" => "help_modal.cmd_archive",
        "unarchive" => "help_modal.cmd_unarchive",
        "privacy" => "help_modal.cmd_privacy",
        "msg" => "help_modal.cmd_msg",
        "close" => "help_modal.cmd_close",
        "meet" => "help_modal.cmd_meet",
        "me" => "help_modal.cmd_me",
        "mute" => "help_modal.cmd_mute",
        "unmute" => "help_modal.cmd_unmute",
        "fav" => "help_modal.cmd_fav",
        "category" => "help_modal.cmd_category",
        "unreads" => "help_modal.cmd_unreads",
        "search" => "help_modal.cmd_search",
        "mentions" => "help_modal.cmd_mentions",
        "saved" => "help_modal.cmd_saved",
        "pin" => "help_modal.cmd_pin",
        "pins" => "help_modal.cmd_pins",
        "reminders" => "help_modal.cmd_reminders",
        "attach" => "help_modal.cmd_attach",
        "ws" => "help_modal.cmd_ws",
        "status" => "help_modal.cmd_status",
        "threads" => "help_modal.cmd_threads",
        "drafts" => "help_modal.cmd_drafts",
        "schedule" => "help_modal.cmd_schedule",
        "priority" => "help_modal.cmd_priority",
        "notify" => "help_modal.cmd_notify",
        "update" => "help_modal.cmd_update",
        "collapse" => "help_modal.cmd_collapse",
        "expand" => "help_modal.cmd_expand",
        "clear" => "help_modal.cmd_clear",
        "help" => "help_modal.cmd_help",
        "logout" => "help_modal.cmd_logout",
        "quit" => "help_modal.cmd_quit",
        _ => "",
    }
}

/// Result of parsing trimmed composer input in the `kerm-chat` TUI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ParsedInput {
    /// Normal chat message to send verbatim to the active channel.
    Message(String),
    /// Recognized domain or TUI slash command.
    Command(SlashCommand),
    /// Unrecognized local `/...` command (not matching local specs; may be dispatched to
    /// server slash-command execution or rejected locally).
    UnknownCommand(String),
}

/// Supported `kerm-chat` TUI slash commands (domain commands + TUI shell commands).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SlashCommand {
    /// UI-agnostic chat domain command parsed by [`kerm_chat_core::command`].
    Domain(DomainSlashCommand),
    /// `/theme [name|new <name>|edit [name]|reload]` — open theme picker, switch, create, edit, or reload.
    Theme(Option<String>),
    /// `/keymap [name|new|edit|reload|update]` — open keymap picker, switch, scaffold, edit, update, or reload.
    Keymap(Option<String>),
    /// `/mouse [on|off]` — toggle or set terminal mouse capture.
    Mouse(Option<String>),
}

impl SlashCommand {
    /// Returns `true` when this command does not carry chat message text and is safe to store
    /// in the shared command history file.
    #[must_use]
    pub(crate) const fn is_persistable(&self) -> bool {
        match self {
            Self::Domain(cmd) => cmd.is_persistable(),
            Self::Theme(_) | Self::Keymap(_) | Self::Mouse(_) => true,
        }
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
#[must_use]
pub(crate) fn parse_input(raw: &str) -> ParsedInput {
    match parse_domain_input(raw) {
        DomainParsedInput::Message(msg) => ParsedInput::Message(msg),
        DomainParsedInput::Command(cmd) => ParsedInput::Command(SlashCommand::Domain(cmd)),
        DomainParsedInput::UnknownCommand(_) => parse_tui_command(raw),
    }
}

fn parse_tui_command(raw: &str) -> ParsedInput {
    match parse_slash_input(raw, TUI_COMMAND_SPECS) {
        SlashInput::Message(msg) => ParsedInput::Message(msg),
        SlashInput::Unknown(cmd) => ParsedInput::UnknownCommand(cmd),
        SlashInput::Command { canonical, args } => {
            let trimmed = args.trim();
            let opt_arg = (!trimmed.is_empty()).then(|| trimmed.to_owned());
            let command = match canonical {
                "theme" => SlashCommand::Theme(opt_arg),
                "keymap" => SlashCommand::Keymap(opt_arg),
                "mouse" => SlashCommand::Mouse(opt_arg),
                _ => return ParsedInput::UnknownCommand(format!("/{canonical}")),
            };
            ParsedInput::Command(command)
        }
    }
}

/// Dynamic workspace and TUI candidates supplied for slash-command argument completion.
#[derive(Debug)]
pub(crate) struct CompletionContext<'a> {
    pub(crate) channels: &'a [String],
    pub(crate) dm_users: &'a [String],
    pub(crate) categories: &'a [String],
    pub(crate) workspaces: &'a [String],
    pub(crate) themes: &'a [&'a str],
    pub(crate) keymaps: &'a [&'a str],
    pub(crate) server_commands: &'a [ServerCommand],
}

/// Computes inline fuzzy autocomplete candidates for a single-line `/...` composer buffer.
#[must_use]
pub(crate) fn complete_slash(input: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    let Some(after_slash) = input.strip_prefix('/') else {
        return Vec::new();
    };
    if after_slash.starts_with('/') || after_slash.contains('\n') {
        return Vec::new();
    }
    if !input.contains(char::is_whitespace) {
        return complete_command_names_with_server(input, command_specs(), ctx.server_commands)
            .iter()
            .map(sanitize_completion)
            .collect();
    }
    let domain_ctx = DomainCompletionContext {
        channels: ctx.channels,
        dm_users: ctx.dm_users,
        categories: ctx.categories,
        workspaces: ctx.workspaces,
        server_commands: ctx.server_commands,
    };
    dispatch_slash_completion(input, command_specs(), |cmd, arg| match cmd {
        "/theme" | "/keymap" | "/mouse" if arg.contains(char::is_whitespace) => Vec::new(),
        "/theme" => complete_theme_names(arg, ctx.themes.iter().copied()),
        "/keymap" => complete_named_subcommands(
            "/keymap",
            arg,
            ctx.keymaps.iter().copied(),
            &["new", "edit", "reload", "update"],
        ),
        "/mouse" => complete_from_list(["on", "off"].into_iter(), arg, "", |v| {
            format!("/mouse {v}")
        }),
        _ => complete_domain_arg(cmd, arg, &domain_ctx)
            .iter()
            .map(sanitize_completion)
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::{
        CompletionContext, ParsedInput, SlashCommand, command_specs, complete_slash, parse_input,
    };

    #[test]
    fn every_tui_and_domain_command_parses_and_has_description_key() {
        for spec in command_specs() {
            assert!(
                !spec.description_key.is_empty(),
                "missing description_key for /{}",
                spec.name
            );
            assert!(
                matches!(
                    parse_input(&format!("/{}", spec.name)),
                    ParsedInput::Command(_)
                ),
                "command /{} failed to parse",
                spec.name
            );
        }
        assert_eq!(
            parse_input("/theme tokyo-night"),
            ParsedInput::Command(SlashCommand::Theme(Some("tokyo-night".to_owned())))
        );
        assert_eq!(
            parse_input("/keymap vim"),
            ParsedInput::Command(SlashCommand::Keymap(Some("vim".to_owned())))
        );
        assert_eq!(
            parse_input("/mouse off"),
            ParsedInput::Command(SlashCommand::Mouse(Some("off".to_owned())))
        );
        assert!(super::is_persistable_command("/theme tokyo-night"));
        assert!(super::is_persistable_command("/keymap vim"));
        assert!(super::is_persistable_command("/mouse off"));
    }

    #[test]
    fn tui_theme_and_keymap_autocomplete_work() {
        let theme_names: Vec<&str> = kerm_tui::ThemePreset::ALL
            .iter()
            .copied()
            .map(kerm_tui::ThemePreset::as_str)
            .collect();
        let keymap_names: Vec<&str> = vec!["default", "vim"];
        let ctx = CompletionContext {
            channels: &["general".to_owned()],
            dm_users: &[],
            categories: &[],
            workspaces: &[],
            themes: &theme_names,
            keymaps: &keymap_names,
            server_commands: &[],
        };
        let fuzzy = complete_slash("/tm", &ctx);
        assert_eq!(fuzzy.first().map(|c| c.label.as_str()), Some("/theme"));

        let themes = complete_slash("/theme ", &ctx);
        assert_eq!(themes.len(), kerm_tui::ThemePreset::ALL.len() + 4);
    }

    fn sample_server_commands() -> Vec<kerm_chat_core::command::ServerCommand> {
        let mk = |name: &str, hint: &str| kerm_chat_core::command::ServerCommand {
            name: name.to_owned(),
            hint: hint.to_owned(),
            description: String::new(),
        };
        vec![
            mk("giphy", "[query]"),
            mk("leave", ""),
            mk("header", "[text]"),
            mk("mute", ""),
            mk("search", "[terms]"),
            mk("theme", ""),
            mk("shrug\x1b[31m", "[msg]"),
        ]
    }

    #[test]
    fn merged_slash_completion_prioritizes_local_and_includes_sanitized_server_commands() {
        let server_commands = sample_server_commands();
        let ctx = CompletionContext {
            channels: &[],
            dm_users: &[],
            categories: &[],
            workspaces: &[],
            themes: &["kerm"],
            keymaps: &["default"],
            server_commands: &server_commands,
        };

        assert_eq!(
            complete_slash("/gip", &ctx).first(),
            Some(
                &super::SlashCompletion::new("/giphy", "/giphy ")
                    .with_meta(Some("[query]".to_owned()), None)
            )
        );
        assert_eq!(
            complete_slash("/leav", &ctx).first(),
            Some(&super::SlashCompletion::new("/leave", "/leave"))
        );
        for cmd in ["/header", "/mute", "/search", "/theme"] {
            let matches = complete_slash(cmd, &ctx);
            assert_eq!(matches.iter().filter(|c| c.label == cmd).count(), 1);
            assert_eq!(
                matches.first().map(|c| c.insert.as_str()),
                Some(format!("{cmd} ").as_str())
            );
        }
        assert_eq!(
            complete_slash("/shr", &ctx)
                .first()
                .map(|c| c.label.as_str()),
            Some("/shrug")
        );
    }
}
