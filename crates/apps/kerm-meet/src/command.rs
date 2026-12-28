//! Single-source-of-truth slash command registry and fuzzy autocomplete for `kerm-meet`.

use kerm_tui::{
    CommandDef, KeymapRegistry, SlashCompletion, ThemeRegistry, complete_from_list,
    complete_keymap_arg, complete_theme_arg, complete_update_arg, dispatch_slash_completion,
};

/// Canonical registry of all `kerm-meet` slash commands in display order.
pub(crate) const COMMAND_SPECS: &[CommandDef] = &[
    CommandDef {
        name: "audio",
        aliases: &[],
        usage: "/audio",
        takes_arg: false,
        description_key: "help.cmd_audio",
    },
    CommandDef {
        name: "camera",
        aliases: &[],
        usage: "/camera",
        takes_arg: false,
        description_key: "help.cmd_camera",
    },
    CommandDef {
        name: "cam",
        aliases: &[],
        usage: "/cam [on|off]",
        takes_arg: true,
        description_key: "help.cmd_cam",
    },
    CommandDef {
        name: "video",
        aliases: &[],
        usage: "/video [on|off]",
        takes_arg: true,
        description_key: "help.cmd_video",
    },
    CommandDef {
        name: "notify",
        aliases: &[],
        usage: "/notify [off|chat|all|test]",
        takes_arg: true,
        description_key: "help.cmd_notify",
    },
    CommandDef {
        name: "theme",
        aliases: &[],
        usage: "/theme [name|auto|new|edit|reload]",
        takes_arg: true,
        description_key: "help.cmd_theme",
    },
    CommandDef {
        name: "keymap",
        aliases: &[],
        usage: "/keymap [name|new|edit|reload|update]",
        takes_arg: true,
        description_key: "help.cmd_keymap",
    },
    CommandDef {
        name: "update",
        aliases: &[],
        usage: "/update [daily|weekly|startup|off]",
        takes_arg: true,
        description_key: "help.cmd_update",
    },
    CommandDef {
        name: "leave",
        aliases: &[],
        usage: "/leave",
        takes_arg: false,
        description_key: "help.cmd_leave",
    },
    CommandDef {
        name: "help",
        aliases: &["?"],
        usage: "/help · /?",
        takes_arg: false,
        description_key: "help.cmd_help",
    },
    CommandDef {
        name: "quit",
        aliases: &["q"],
        usage: "/quit · /q",
        takes_arg: false,
        description_key: "help.cmd_quit",
    },
];

/// Looks up the usage signature for a canonical command name in [`COMMAND_SPECS`].
#[must_use]
pub(crate) fn command_usage(canonical: &str) -> &'static str {
    COMMAND_SPECS
        .iter()
        .find(|spec| spec.name == canonical)
        .map_or("", |spec| spec.usage)
}

/// Computes fuzzy inline autocomplete suggestions for a single-line `/...` composer buffer.
#[must_use]
pub(crate) fn complete_slash(
    input: &str,
    themes: &ThemeRegistry,
    keymaps: &KeymapRegistry,
) -> Vec<SlashCompletion> {
    dispatch_slash_completion(input, COMMAND_SPECS, |cmd, arg| {
        if arg.contains(char::is_whitespace) {
            return Vec::new();
        }
        match cmd {
            "/theme" => complete_theme_arg(arg, themes),
            "/keymap" => complete_keymap_arg(arg, keymaps),
            "/update" => complete_update_arg(arg),
            "/cam" => {
                complete_from_list(["on", "off"].into_iter(), arg, "", |v| format!("/cam {v}"))
            }
            "/video" => complete_from_list(["on", "off"].into_iter(), arg, "", |v| {
                format!("/video {v}")
            }),
            "/notify" => {
                use crate::config::MeetNotifyMode;
                let opts = [
                    MeetNotifyMode::Off.as_str(),
                    MeetNotifyMode::Chat.as_str(),
                    MeetNotifyMode::All.as_str(),
                    "test",
                ];
                complete_from_list(opts.into_iter(), arg, "", |v| format!("/notify {v}"))
            }
            _ => Vec::new(),
        }
    })
}

#[cfg(test)]
mod tests {
    use kerm_tui::{SlashInput, parse_slash_input};

    use super::{COMMAND_SPECS, complete_slash};

    #[test]
    fn every_registered_command_is_parseable_and_completable() {
        for spec in COMMAND_SPECS {
            let slash = format!("/{}", spec.name);
            assert_eq!(
                parse_slash_input(&slash, COMMAND_SPECS),
                SlashInput::Command {
                    canonical: spec.name,
                    args: "",
                },
                "command {slash} failed to parse"
            );
            assert_eq!(
                parse_slash_input(&slash.to_ascii_uppercase(), COMMAND_SPECS),
                SlashInput::Command {
                    canonical: spec.name,
                    args: "",
                },
                "uppercase command {slash} failed to parse"
            );
            for alias in spec.aliases {
                assert_eq!(
                    parse_slash_input(&format!("/{alias}"), COMMAND_SPECS),
                    SlashInput::Command {
                        canonical: spec.name,
                        args: "",
                    },
                    "alias /{alias} failed to parse"
                );
            }

            let completions = complete_slash(
                &slash,
                &kerm_tui::ThemeRegistry::builtin(),
                &kerm_tui::KeymapRegistry::built_in(),
            );
            assert!(
                completions.iter().any(|item| item.label == slash),
                "command {slash} missing from autocomplete"
            );
        }
    }
}
