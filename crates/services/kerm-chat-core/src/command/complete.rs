//! Domain chat slash-command argument completion built on `kerm-app`'s fuzzy engine.

use std::cmp::Reverse;

pub use kerm_app::SlashCompletion;
use kerm_app::{
    CommandDef, complete_from_list, complete_update_arg,
    fuzzy::{FuzzyMatcher, FuzzyQuery},
};
use kerm_chat_api::models::user::PresenceState;

use super::{
    COMMAND_SPECS, ServerCommand,
    server::{collides_with_local, is_hidden_from_autocomplete},
};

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
    /// Normalized server-advertised slash commands for the active workspace.
    pub server_commands: &'a [ServerCommand],
}

struct ScoredCommand<'a> {
    score: u32,
    is_server: bool,
    name: &'a str,
    takes_arg: bool,
    hint: Option<String>,
    description: Option<String>,
}

/// Returns fuzzy-matched slash-command name suggestions across `local_defs` and `server_commands`.
///
/// Matches `prefix` (with optional leading `'/'`, lowercased) against both lists, excluding any
/// server command that is web-only or collides with a local command name or alias. Results are
/// ranked by fuzzy score descending, breaking ties with local commands first (preserving
/// `local_defs` order, then `server_commands` order).
#[must_use]
pub fn complete_command_names_with_server(
    prefix: &str,
    local_defs: &[CommandDef],
    server_commands: &[ServerCommand],
) -> Vec<SlashCompletion> {
    let needle = prefix.trim_start_matches('/').to_ascii_lowercase();
    let query = FuzzyQuery::new(&needle);
    let mut matcher = FuzzyMatcher::new();
    let mut scored: Vec<ScoredCommand<'_>> =
        Vec::with_capacity(local_defs.len() + server_commands.len());

    for spec in local_defs {
        if let Some(score) = matcher.score(spec.name, &query) {
            scored.push(ScoredCommand {
                score,
                is_server: false,
                name: spec.name,
                takes_arg: spec.takes_arg,
                hint: None,
                description: None,
            });
        }
    }
    for cmd in server_commands {
        if cmd.name.is_empty()
            || is_hidden_from_autocomplete(&cmd.name)
            || collides_with_local(&cmd.name, local_defs)
        {
            continue;
        }
        if let Some(score) = matcher.score(&cmd.name, &query) {
            scored.push(ScoredCommand {
                score,
                is_server: true,
                name: cmd.name.as_str(),
                takes_arg: cmd.takes_arg(),
                hint: (!cmd.hint.is_empty()).then(|| cmd.hint.clone()),
                description: (!cmd.description.is_empty()).then(|| cmd.description.clone()),
            });
        }
    }
    scored.sort_by_key(|c| (Reverse(c.score), c.is_server));

    scored
        .into_iter()
        .map(|c| {
            let insert = if c.takes_arg {
                format!("/{} ", c.name)
            } else {
                format!("/{}", c.name)
            };
            SlashCompletion::new(format!("/{}", c.name), insert).with_meta(c.hint, c.description)
        })
        .collect()
}

/// Computes inline fuzzy autocomplete candidates for a single-line `/...` domain command buffer.
#[must_use]
pub fn complete_slash(input: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    let Some(after_slash) = input.strip_prefix('/') else {
        return Vec::new();
    };
    if after_slash.starts_with('/') || after_slash.contains('\n') {
        return Vec::new();
    }
    match input.split_once(char::is_whitespace) {
        None => complete_command_names_with_server(input, COMMAND_SPECS, ctx.server_commands),
        Some((cmd, arg)) => complete_domain_arg(&cmd.to_ascii_lowercase(), arg.trim_start(), ctx),
    }
}

/// Computes argument autocomplete candidates for a recognized domain slash command.
#[must_use]
pub fn complete_domain_arg(
    cmd: &str,
    arg: &str,
    ctx: &CompletionContext<'_>,
) -> Vec<SlashCompletion> {
    if !matches!(
        cmd,
        "/attach" | "/upload" | "/mute" | "/unmute" | "/notify" | "/category"
    ) && arg.contains(char::is_whitespace)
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
        "/fav" | "/favorite" => complete_fav_arg(cmd, arg, ctx),
        "/category" => complete_category_arg(arg, ctx),
        "/attach" | "/upload" => crate::attachments::complete_attach_candidates(cmd, arg),
        _ => complete_server_command_hint(cmd, arg, ctx.server_commands),
    }
}

fn complete_server_command_hint(
    cmd: &str,
    arg: &str,
    server_commands: &[ServerCommand],
) -> Vec<SlashCompletion> {
    if !arg.is_empty() {
        return Vec::new();
    }
    let trigger = cmd.trim_start_matches('/');
    let Some(server_cmd) = server_commands.iter().find(|c| {
        c.name.eq_ignore_ascii_case(trigger)
            && !is_hidden_from_autocomplete(&c.name)
            && !collides_with_local(&c.name, COMMAND_SPECS)
    }) else {
        return Vec::new();
    };
    let hint = (!server_cmd.hint.is_empty()).then(|| server_cmd.hint.clone());
    let description = (!server_cmd.description.is_empty()).then(|| server_cmd.description.clone());
    if hint.is_none() && description.is_none() {
        return Vec::new();
    }
    vec![
        SlashCompletion::new(
            format!("/{}", server_cmd.name),
            format!("/{} ", server_cmd.name),
        )
        .with_meta(hint, description),
    ]
}

fn complete_notify_arg(arg: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    if let Some(target_query) = strip_keyword_prefix(arg, "channel") {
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

fn complete_fav_arg(cmd: &str, arg: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    complete_from_list(
        ctx.channels
            .iter()
            .chain(ctx.dm_users.iter())
            .map(String::as_str),
        arg.trim_start_matches(['#', '@']),
        "",
        |v| format!("{cmd} {v}"),
    )
}

fn complete_category_arg(arg: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    if strip_keyword_prefix(arg, "create").is_some() {
        return Vec::new();
    }
    if let Some(rest) = strip_keyword_prefix(arg, "rename") {
        return complete_category_rename_arg(rest, ctx);
    }
    if let Some(rest) = strip_keyword_prefix(arg, "delete") {
        return complete_from_list(ctx.categories.iter().map(String::as_str), rest, "", |v| {
            format!("/category delete {v}")
        });
    }
    if let Some(rest) = strip_keyword_prefix(arg, "move") {
        return complete_category_move_arg(rest, ctx);
    }
    if arg.contains(char::is_whitespace) {
        return Vec::new();
    }
    complete_from_list(
        ["create", "rename", "delete", "move"].into_iter(),
        arg,
        "",
        |v| format!("/category {v}"),
    )
}

fn complete_category_rename_arg(rest: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    if rest.contains(char::is_whitespace) {
        return Vec::new();
    }
    let needle = rest.trim_start_matches(['"', '\'']);
    complete_from_list(ctx.categories.iter().map(String::as_str), needle, "", |v| {
        if v.contains(char::is_whitespace) {
            format!("/category rename \"{v}\" ")
        } else {
            format!("/category rename {v} ")
        }
    })
}

fn complete_category_move_arg(rest: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    if let Some((ch_token, cat_query)) = rest.split_once(char::is_whitespace) {
        return complete_from_list(
            ["favorites", "channels", "direct_messages"]
                .into_iter()
                .chain(ctx.categories.iter().map(String::as_str)),
            cat_query.trim_start(),
            "",
            |v| format!("/category move {ch_token} {v}"),
        );
    }
    complete_from_list(
        ctx.channels
            .iter()
            .chain(ctx.dm_users.iter())
            .map(String::as_str),
        rest.trim_start_matches(['#', '@']),
        "",
        |v| format!("/category move {v}"),
    )
}

fn strip_keyword_prefix<'a>(arg: &'a str, keyword: &str) -> Option<&'a str> {
    let prefix = arg.get(..keyword.len())?;
    if !prefix.eq_ignore_ascii_case(keyword) {
        return None;
    }
    let after = arg.get(keyword.len()..)?;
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
    use super::{
        COMMAND_SPECS, CompletionContext, ServerCommand, SlashCompletion,
        complete_command_names_with_server, complete_slash,
    };

    #[test]
    fn fuzzy_autocomplete_ghost_text_and_reverse_cycle_work() {
        let ctx = CompletionContext {
            channels: &["general".to_owned(), "engineering".to_owned()],
            dm_users: &[],
            categories: &[],
            workspaces: &[],
            server_commands: &[],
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
        let unicode_candidates = [SlashCompletion::new("#k🦀", "/join k🦀")];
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
            server_commands: &[],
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

    fn sample_server_commands() -> Vec<ServerCommand> {
        vec![
            ServerCommand {
                name: "header".to_owned(),
                hint: "[text]".to_owned(),
                description: "Edit channel header".to_owned(),
            },
            ServerCommand {
                name: "leave".to_owned(),
                hint: String::new(),
                description: "Leave channel".to_owned(),
            },
            // Unfiltered collision & web-only safety-net entries:
            ServerCommand {
                name: "mute".to_owned(),
                hint: String::new(),
                description: "Server mute".to_owned(),
            },
            ServerCommand {
                name: "search".to_owned(),
                hint: "[terms]".to_owned(),
                description: "Server search".to_owned(),
            },
            ServerCommand {
                name: "poll".to_owned(),
                hint: "[question]".to_owned(),
                description: "Web-only poll".to_owned(),
            },
        ]
    }

    #[test]
    fn merged_command_completion_ranks_local_first_on_slash() {
        let server_commands = sample_server_commands();
        let all = complete_command_names_with_server("/", COMMAND_SPECS, &server_commands);
        let expected_local: Vec<String> = COMMAND_SPECS
            .iter()
            .map(|spec| format!("/{}", spec.name))
            .collect();
        let actual_labels: Vec<&str> = all.iter().map(|c| c.label.as_str()).collect();
        let expected_refs: Vec<&str> = expected_local.iter().map(String::as_str).collect();
        assert_eq!(&actual_labels[..expected_refs.len()], &expected_refs[..]);
        assert_eq!(
            &actual_labels[expected_refs.len()..],
            &["/header", "/leave"]
        );
    }

    #[test]
    fn complete_slash_fuzzy_matches_server_commands_with_local_precedence() {
        let server_commands = sample_server_commands();
        let ctx = CompletionContext {
            channels: &[],
            dm_users: &[],
            categories: &[],
            workspaces: &[],
            server_commands: &server_commands,
        };

        assert_eq!(
            complete_slash("/hdr", &ctx).first(),
            Some(&SlashCompletion::new("/header", "/header ").with_meta(
                Some("[text]".to_owned()),
                Some("Edit channel header".to_owned())
            ))
        );
        assert_eq!(
            complete_slash("/lv", &ctx).first(),
            Some(
                &SlashCompletion::new("/leave", "/leave")
                    .with_meta(None, Some("Leave channel".to_owned()))
            )
        );

        for cmd in ["/mute", "/search"] {
            let matches = complete_slash(cmd, &ctx);
            assert_eq!(matches.iter().filter(|c| c.label == cmd).count(), 1);
            assert_eq!(
                matches.first(),
                Some(&SlashCompletion::new(cmd, format!("{cmd} ")))
            );
        }
    }

    #[test]
    fn complete_slash_surfaces_server_hint_after_space_without_clobbering_args() {
        let server_commands = vec![
            ServerCommand {
                name: "shrug".to_owned(),
                hint: "[message]".to_owned(),
                description: "Appends ¯\\_(ツ)_/¯".to_owned(),
            },
            ServerCommand {
                name: "bare".to_owned(),
                hint: String::new(),
                description: String::new(),
            },
        ];
        let ctx = CompletionContext {
            channels: &[],
            dm_users: &[],
            categories: &[],
            workspaces: &[],
            server_commands: &server_commands,
        };

        // After trailing space, hint-only completion is surfaced; Tab and Right are no-ops.
        let hint_only = complete_slash("/shrug ", &ctx);
        assert_eq!(
            hint_only,
            vec![SlashCompletion::new("/shrug", "/shrug ").with_meta(
                Some("[message]".to_owned()),
                Some("Appends ¯\\_(ツ)_/¯".to_owned()),
            )]
        );
        assert_eq!(kerm_app::next_completion("/shrug ", &hint_only), None);
        assert_eq!(kerm_app::ghost_suffix("/shrug ", &hint_only), None);

        // Once the user starts typing an argument, no completion is returned so Tab cannot clobber it.
        assert_eq!(complete_slash("/shrug hello", &ctx), Vec::new());

        // Server command with neither hint nor description does not surface an empty detail bar.
        assert_eq!(complete_slash("/bare ", &ctx), Vec::new());
    }

    #[test]
    fn fav_and_category_move_completion_suggests_channels_and_categories() {
        let ctx = CompletionContext {
            channels: &["general".to_owned(), "engineering".to_owned()],
            dm_users: &["alice".to_owned()],
            categories: &["Ops".to_owned()],
            workspaces: &[],
            server_commands: &[],
        };

        let fav_targets = complete_slash("/fav gen", &ctx);
        assert_eq!(
            fav_targets.first().map(|c| c.insert.as_str()),
            Some("/fav general")
        );
        let fav_dm = complete_slash("/favorite @ali", &ctx);
        assert_eq!(
            fav_dm.first().map(|c| c.insert.as_str()),
            Some("/favorite alice")
        );

        let cat_sub = complete_slash("/category m", &ctx);
        assert_eq!(
            cat_sub.first().map(|c| c.insert.as_str()),
            Some("/category move")
        );
        let cat_ch = complete_slash("/category move #gen", &ctx);
        assert_eq!(
            cat_ch.first().map(|c| c.insert.as_str()),
            Some("/category move general")
        );
        let cat_dest_std = complete_slash("/category move general fav", &ctx);
        assert_eq!(
            cat_dest_std.first().map(|c| c.insert.as_str()),
            Some("/category move general favorites")
        );
        let cat_dest_custom = complete_slash("/category move general op", &ctx);
        assert_eq!(
            cat_dest_custom.first().map(|c| c.insert.as_str()),
            Some("/category move general Ops")
        );
    }

    #[test]
    fn category_crud_completion_suggests_subcommands_and_custom_categories() {
        let ctx = CompletionContext {
            channels: &["general".to_owned()],
            dm_users: &[],
            categories: &["Ops".to_owned(), "Project Alpha".to_owned()],
            workspaces: &[],
            server_commands: &[],
        };

        let subs: Vec<String> = complete_slash("/category ", &ctx)
            .into_iter()
            .map(|c| c.insert)
            .collect();
        assert_eq!(
            subs,
            vec![
                "/category create",
                "/category rename",
                "/category delete",
                "/category move",
            ]
        );
        assert_eq!(complete_slash("/category create New", &ctx), Vec::new());

        let rename_single = complete_slash("/category rename op", &ctx);
        assert_eq!(
            rename_single.first().map(|c| c.insert.as_str()),
            Some("/category rename Ops ")
        );
        let rename_multi = complete_slash("/category rename proj", &ctx);
        assert_eq!(
            rename_multi.first().map(|c| c.insert.as_str()),
            Some("/category rename \"Project Alpha\" ")
        );
        assert_eq!(
            complete_slash("/category rename Ops Platform", &ctx),
            Vec::new()
        );

        let del = complete_slash("/category delete alph", &ctx);
        assert_eq!(
            del.first().map(|c| c.insert.as_str()),
            Some("/category delete Project Alpha")
        );
    }
}
