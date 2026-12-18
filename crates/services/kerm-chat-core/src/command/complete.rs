//! Chat-specific slash-command argument completion built on `kerm-app`'s fuzzy engine.

pub use kerm_app::SlashCompletion;
use kerm_app::{
    complete_from_list, complete_named_subcommands, complete_theme_names, complete_update_arg,
    dispatch_slash_completion,
};
use kerm_chat_api::models::user::PresenceState;

use super::COMMAND_SPECS;

/// Dynamic workspace candidates supplied by a chat frontend for argument completion.
#[derive(Debug)]
pub struct CompletionContext<'a> {
    /// Channel names in the active workspace.
    pub channels: &'a [String],
    /// Direct-message peer usernames in the active workspace.
    pub dm_users: &'a [String],
    /// Custom sidebar category display names.
    pub categories: &'a [String],
    /// Accessible workspace subdomains.
    pub workspaces: &'a [String],
    /// Registered theme names (built-in and custom).
    pub themes: &'a [&'a str],
    /// Registered keymap names (built-in and custom).
    pub keymaps: &'a [&'a str],
}

/// Computes inline fuzzy autocomplete candidates for a single-line `/...` composer buffer.
#[must_use]
pub fn complete_slash(input: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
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
        "/theme" => complete_theme_names(arg, ctx.themes.iter().copied()),
        "/keymap" => complete_named_subcommands(
            "/keymap",
            arg,
            ctx.keymaps.iter().copied(),
            &["new", "edit", "reload", "update"],
        ),
        "/update" => complete_update_arg(arg),
        "/mouse" => complete_from_list(["on", "off"].into_iter(), arg, "", |v| {
            format!("/mouse {v}")
        }),
        "/threads" => complete_from_list(["all", "unread"].into_iter(), arg, "", |v| {
            format!("/threads {v}")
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
        "/meet" => complete_meet_arg(arg, ctx.dm_users),
        "/mute" | "/unmute" => complete_mute_arg(cmd, arg, ctx),
        "/attach" | "/upload" => crate::attachments::complete_attach_candidates(cmd, arg),
        _ => Vec::new(),
    }
}

fn complete_mute_arg(cmd: &str, arg: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    complete_from_list(
        ctx.channels
            .iter()
            .chain(ctx.dm_users.iter())
            .chain(ctx.categories.iter())
            .map(String::as_str),
        arg.trim_start_matches(['#', '@']),
        "",
        |v| format!("{cmd} {v}"),
    )
}

fn complete_meet_arg(arg: &str, dm_users: &[String]) -> Vec<SlashCompletion> {
    if let Some(user_query) = arg.strip_prefix('@') {
        return complete_from_list(dm_users.iter().map(String::as_str), user_query, "@", |v| {
            format!("/meet @{v}")
        });
    }
    let candidates: Vec<String> = ["web", "decline", "cancel"]
        .into_iter()
        .map(str::to_owned)
        .chain(dm_users.iter().map(|u| format!("@{u}")))
        .collect();
    complete_from_list(candidates.iter().map(String::as_str), arg, "", |v| {
        format!("/meet {v}")
    })
}

#[cfg(test)]
mod tests {
    use super::{CompletionContext, SlashCompletion, complete_slash};

    #[test]
    fn fuzzy_autocomplete_ghost_text_and_reverse_cycle_work() {
        let theme_names: Vec<&str> = kerm_app::ThemePreset::ALL
            .iter()
            .copied()
            .map(kerm_app::ThemePreset::as_str)
            .collect();
        let keymap_names: Vec<&str> = vec!["default", "vim", "vscode"];
        let ctx = CompletionContext {
            channels: &["general".to_owned(), "engineering".to_owned()],
            dm_users: &[],
            categories: &[],
            workspaces: &[],
            themes: &theme_names,
            keymaps: &keymap_names,
        };
        let fuzzy = complete_slash("/tm", &ctx);
        assert_eq!(fuzzy.first().map(|c| c.label.as_str()), Some("/theme"));

        let prefix = complete_slash("/th", &ctx);
        assert_eq!(
            kerm_app::ghost_suffix("/th", &prefix),
            Some("eme".to_owned())
        );

        let themes = complete_slash("/theme ", &ctx);
        assert_eq!(themes.len(), kerm_app::ThemePreset::ALL.len() + 3);
        let last = kerm_app::prev_completion(&themes[0].insert, &themes);
        assert_eq!(last, themes.last().map(|c| c.insert.as_str()));

        // U+212A (3 bytes) folds to 'k' (1 byte); must not panic on multi-byte suffix.
        let unicode_candidates = [SlashCompletion {
            label: "#k🦀".to_owned(),
            insert: "/join k🦀".to_owned(),
        }];
        assert_eq!(
            kerm_app::ghost_suffix("/join \u{212A}", &unicode_candidates),
            Some("🦀".to_owned())
        );
    }
}
