//! Compact slash-command summary rows rendered in the `/help` modal.

use rust_i18n::t;

use crate::command::command_specs;

const HELP_CMD_OVERRIDES: &[(&str, &str, &str)] = &[
    (
        "join",
        "/join|/browse|/ws|/fav|/category|/unreads",
        "help_modal.cmd_join_ws",
    ),
    (
        "channel",
        "/channel|/info|/members|/rename",
        "help_modal.cmd_channel_manage",
    ),
    (
        "msg",
        "/msg|/close|/me|/meet|/status",
        "help_modal.cmd_msg_me",
    ),
    (
        "mute",
        "/mute | /unmute | /pin | /pins",
        "help_modal.cmd_mute_pin",
    ),
    (
        "search",
        "/search|/mentions|/saved|/reminders",
        "help_modal.cmd_search_saved",
    ),
    (
        "drafts",
        "/drafts | /schedule | /attach",
        "help_modal.cmd_drafts_schedule",
    ),
    (
        "priority",
        "/priority [level] [ack|persist]",
        "help_modal.cmd_priority_short",
    ),
    (
        "theme",
        "/theme|/keymap|/mouse|/notify|/update",
        "help_modal.cmd_theme_keymap",
    ),
    ("help", "/clear | /help | /?", "help_modal.cmd_clear_help"),
    (
        "logout",
        "/logout | /quit | /q",
        "help_modal.cmd_logout_quit",
    ),
];

const HIDDEN_HELP_COMMANDS: &[&str] = &[
    "browse",
    "info",
    "members",
    "rename",
    "header",
    "purpose",
    "archive",
    "unarchive",
    "privacy",
    "ws",
    "status",
    "close",
    "me",
    "meet",
    "unmute",
    "fav",
    "category",
    "unreads",
    "mentions",
    "saved",
    "pin",
    "pins",
    "reminders",
    "threads",
    "schedule",
    "attach",
    "mouse",
    "notify",
    "keymap",
    "update",
    "clear",
    "quit",
];

pub(super) fn help_command_rows() -> Vec<(String, String)> {
    command_specs()
        .iter()
        .filter(|spec| !HIDDEN_HELP_COMMANDS.contains(&spec.name))
        .map(|spec| {
            if let Some(&(_, usage, desc_key)) = HELP_CMD_OVERRIDES
                .iter()
                .find(|&&(name, _, _)| name == spec.name)
            {
                (usage.to_owned(), t!(desc_key).into_owned())
            } else {
                (spec.usage.to_owned(), t!(spec.description_key).into_owned())
            }
        })
        .collect()
}
