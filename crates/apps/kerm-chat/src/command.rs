//! Re-export of slash command registry, parser, and fuzzy argument completion from
//! [`kerm_chat_core::command`] paired with TUI-specific inline `@mention`/`:emoji:` autocomplete.

mod inline_complete;

pub(crate) use kerm_chat_core::command::{
    COMMAND_SPECS, CompletionContext, ParsedInput, SlashCommand, SlashCompletion, complete_slash,
    is_persistable_command, parse_input,
};

pub(crate) use self::inline_complete::complete_inline_token;
