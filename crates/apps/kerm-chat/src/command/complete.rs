//! Chat-specific slash-command argument completion built on `kerm-tui`'s fuzzy engine.

use kerm_chat_api::models::user::PresenceState;
use kerm_tui::{CommandDef, ThemePreset, complete_command_names, complete_from_list};
pub(crate) use kerm_tui::{SlashCompletion, ghost_suffix, next_completion, prev_completion};

use super::COMMAND_SPECS;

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
        None => {
            let defs: Vec<CommandDef> = COMMAND_SPECS
                .iter()
                .map(|spec| CommandDef {
                    name: spec.name,
                    takes_arg: spec.takes_arg,
                })
                .collect();
            complete_command_names(input, &defs)
        }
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
