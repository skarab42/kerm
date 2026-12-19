//! Domain chat slash-command argument completion built on `kerm-app`'s fuzzy engine.

pub use kerm_app::SlashCompletion;
use kerm_app::{complete_from_list, complete_update_arg, dispatch_slash_completion};
use kerm_chat_api::models::user::PresenceState;

use super::COMMAND_SPECS;

/// Dynamic workspace candidates supplied by a chat frontend for domain argument completion.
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
}

/// Computes inline fuzzy autocomplete candidates for a single-line `/...` domain command buffer.
#[must_use]
pub fn complete_slash(input: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    dispatch_slash_completion(input, COMMAND_SPECS, |cmd, arg| {
        complete_domain_arg(cmd, arg, ctx)
    })
}

/// Computes argument autocomplete candidates for a recognized domain slash command.
#[must_use]
pub fn complete_domain_arg(
    cmd: &str,
    arg: &str,
    ctx: &CompletionContext<'_>,
) -> Vec<SlashCompletion> {
    if !matches!(cmd, "/attach" | "/upload" | "/mute" | "/unmute" | "/notify")
        && arg.contains(char::is_whitespace)
    {
        return Vec::new();
    }
    match cmd {
        "/update" => complete_update_arg(arg),
        "/threads" => complete_from_list(["all", "unread"].into_iter(), arg, "", |v| {
            format!("/threads {v}")
        }),
        "/drafts" => complete_from_list(["drafts", "scheduled"].into_iter(), arg, "", |v| {
            format!("/drafts {v}")
        }),
        "/notify" => complete_notify_arg(arg, ctx),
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

fn complete_notify_arg(arg: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    if let Some(target_query) = strip_notify_channel_prefix(arg) {
        return complete_from_list(
            ctx.channels
                .iter()
                .chain(ctx.dm_users.iter())
                .map(String::as_str),
            target_query.trim_start_matches(['#', '@']),
            "",
            |v| format!("/notify channel {v}"),
        );
    }
    if arg.contains(char::is_whitespace) {
        return Vec::new();
    }
    complete_from_list(
        ["channel", "off", "mentions", "all", "test"].into_iter(),
        arg,
        "",
        |v| format!("/notify {v}"),
    )
}

fn strip_notify_channel_prefix(arg: &str) -> Option<&str> {
    let rest = arg.get(.."channel".len())?;
    if !rest.eq_ignore_ascii_case("channel") {
        return None;
    }
    let after = arg.get("channel".len()..)?;
    let first = after.chars().next()?;
    first.is_whitespace().then(|| after.trim_start())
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
        let ctx = CompletionContext {
            channels: &["general".to_owned(), "engineering".to_owned()],
            dm_users: &[],
            categories: &[],
            workspaces: &[],
        };
        let fuzzy = complete_slash("/nt", &ctx);
        assert_eq!(fuzzy.first().map(|c| c.label.as_str()), Some("/notify"));

        let prefix = complete_slash("/st", &ctx);
        assert_eq!(
            kerm_app::ghost_suffix("/st", &prefix),
            Some("atus".to_owned())
        );

        let notify_args = complete_slash("/notify ", &ctx);
        assert_eq!(notify_args.len(), 5);
        let last = kerm_app::prev_completion(&notify_args[0].insert, &notify_args);
        assert_eq!(last, notify_args.last().map(|c| c.insert.as_str()));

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

    #[test]
    fn notify_channel_completion_matches_channels_and_dms_excluding_categories() {
        let ctx = CompletionContext {
            channels: &["general".to_owned(), "engineering".to_owned()],
            dm_users: &["alice".to_owned()],
            categories: &["Projects".to_owned()],
            workspaces: &[],
        };
        let sub = complete_slash("/notify ch", &ctx);
        assert_eq!(
            sub.first().map(|c| c.insert.as_str()),
            Some("/notify channel")
        );

        let all_targets = complete_slash("/notify channel ", &ctx);
        let labels: Vec<&str> = all_targets.iter().map(|c| c.label.as_str()).collect();
        assert!(labels.contains(&"general"));
        assert!(labels.contains(&"engineering"));
        assert!(labels.contains(&"alice"));
        assert!(!labels.contains(&"Projects"));

        let filtered = complete_slash("/notify channel #gen", &ctx);
        assert_eq!(
            filtered.first().map(|c| c.insert.as_str()),
            Some("/notify channel general")
        );

        assert_eq!(complete_slash("/notify off extra", &ctx), Vec::new());
    }
}
