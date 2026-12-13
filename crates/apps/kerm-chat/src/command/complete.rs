//! Chat-specific slash-command argument completion built on `kerm-tui`'s fuzzy engine.

use kerm_chat_api::models::user::PresenceState;
pub(crate) use kerm_tui::SlashCompletion;
use kerm_tui::{
    ThemeRegistry, complete_from_list, complete_keymap_arg, complete_theme_arg,
    complete_update_arg, dispatch_slash_completion,
};

use super::COMMAND_SPECS;

/// Dynamic workspace candidates supplied by `AppState` for argument completion.
pub(crate) struct CompletionContext<'a> {
    pub(crate) channels: &'a [String],
    pub(crate) dm_users: &'a [String],
    pub(crate) categories: &'a [String],
    pub(crate) workspaces: &'a [String],
    pub(crate) themes: &'a ThemeRegistry,
}

/// Computes inline fuzzy autocomplete candidates for a single-line `/...` composer buffer.
#[must_use]
pub(crate) fn complete_slash(input: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    dispatch_slash_completion(input, COMMAND_SPECS, |cmd, arg| {
        if !matches!(cmd, "/attach" | "/upload" | "/mute" | "/unmute")
            && arg.contains(char::is_whitespace)
        {
            return Vec::new();
        }
        complete_command_arg(cmd, arg, ctx)
    })
}

fn complete_command_arg(cmd: &str, arg: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    match cmd {
        "/theme" => complete_theme_arg(arg, ctx.themes),
        "/keymap" => complete_keymap_arg(arg),
        "/update" => complete_update_arg(arg),
        "/mouse" => complete_from_list(["on", "off"].into_iter(), arg, "", |v| {
            format!("/mouse {v}")
        }),
        "/notify" => complete_from_list(
            ["off", "mentions", "all", "test"].into_iter(),
            arg,
            "",
            |v| format!("/notify {v}"),
        ),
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
        "/mute" | "/unmute" => complete_from_list(
            ctx.channels
                .iter()
                .chain(ctx.dm_users.iter())
                .chain(ctx.categories.iter())
                .map(String::as_str),
            arg.trim_start_matches(['#', '@']),
            "",
            |v| format!("{cmd} {v}"),
        ),
        "/attach" | "/upload" => crate::attachments::complete_attach_candidates(cmd, arg),
        _ => Vec::new(),
    }
}
