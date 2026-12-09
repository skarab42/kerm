//! Single-source-of-truth slash command registry and fuzzy autocomplete for `kerm-meet`.

use kerm_tui::{
    CommandDef, SlashCompletion, ThemePreset, complete_command_names, complete_from_list,
};

/// Declarative specification of a `kerm-meet` slash command (used by `/help` and autocomplete).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CommandSpec {
    /// Primary slash-command name without leading `/`.
    pub(crate) name: &'static str,
    /// Usage signature rendered in the `/help` modal.
    pub(crate) usage: &'static str,
    /// Whether `Tab` completion appends a trailing space for arguments.
    pub(crate) takes_arg: bool,
    /// Localization key for the command description in `help.*`.
    pub(crate) help_key: &'static str,
}

/// Canonical registry of all `kerm-meet` slash commands in display order.
pub(crate) const COMMAND_SPECS: &[CommandSpec] = &[
    CommandSpec {
        name: "audio",
        usage: "/audio",
        takes_arg: false,
        help_key: "help.cmd_audio",
    },
    CommandSpec {
        name: "camera",
        usage: "/camera",
        takes_arg: false,
        help_key: "help.cmd_camera",
    },
    CommandSpec {
        name: "cam",
        usage: "/cam [on|off]",
        takes_arg: true,
        help_key: "help.cmd_cam",
    },
    CommandSpec {
        name: "video",
        usage: "/video [on|off]",
        takes_arg: true,
        help_key: "help.cmd_video",
    },
    CommandSpec {
        name: "theme",
        usage: "/theme [name]",
        takes_arg: true,
        help_key: "help.cmd_theme",
    },
    CommandSpec {
        name: "leave",
        usage: "/leave",
        takes_arg: false,
        help_key: "help.cmd_leave",
    },
    CommandSpec {
        name: "help",
        usage: "/help · /?",
        takes_arg: false,
        help_key: "help.cmd_help",
    },
    CommandSpec {
        name: "quit",
        usage: "/quit · /q",
        takes_arg: false,
        help_key: "help.cmd_quit",
    },
];

/// Computes fuzzy inline autocomplete suggestions for a single-line `/...` composer buffer.
#[must_use]
pub(crate) fn complete_slash(input: &str) -> Vec<SlashCompletion> {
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
            if arg.contains(char::is_whitespace) {
                return Vec::new();
            }
            match cmd.as_str() {
                "/theme" => {
                    complete_from_list(ThemePreset::ALL.iter().map(|p| p.as_str()), arg, "", |v| {
                        format!("/theme {v}")
                    })
                }
                "/cam" => {
                    complete_from_list(["on", "off"].into_iter(), arg, "", |v| format!("/cam {v}"))
                }
                "/video" => complete_from_list(["on", "off"].into_iter(), arg, "", |v| {
                    format!("/video {v}")
                }),
                _ => Vec::new(),
            }
        }
    }
}
