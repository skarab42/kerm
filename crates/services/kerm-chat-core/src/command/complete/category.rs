//! Argument completion for the `/category` slash command.

use kerm_app::{SlashCompletion, complete_from_list};

use super::{CompletionContext, strip_keyword_prefix};
use crate::command::category::split_quoted_target_pair;

pub(super) fn complete_category_arg(
    arg: &str,
    ctx: &CompletionContext<'_>,
) -> Vec<SlashCompletion> {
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
    if let Some(rest) = strip_keyword_prefix(arg, "sort") {
        return complete_category_sort_arg(rest, ctx);
    }
    if let Some(rest) = strip_keyword_prefix(arg, "read") {
        return complete_from_list(
            [
                "unreads",
                "favorites",
                "channels",
                "direct_messages",
                "muted",
            ]
            .into_iter()
            .chain(ctx.categories.iter().map(String::as_str)),
            rest,
            "",
            |v| format!("/category read {v}"),
        );
    }
    if arg.contains(char::is_whitespace) {
        return Vec::new();
    }
    complete_from_list(
        ["create", "rename", "delete", "move", "sort", "read"].into_iter(),
        arg,
        "",
        |v| format!("/category {v}"),
    )
}

fn format_quoted_category_insert(subcmd: &str, name: &str) -> String {
    let q = if name.contains(char::is_whitespace) {
        "\""
    } else {
        ""
    };
    format!("/category {subcmd} {q}{name}{q} ")
}

fn complete_category_rename_arg(rest: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    if split_quoted_target_pair(rest, true).is_some() {
        return Vec::new();
    }
    let needle = rest.trim_start_matches(['"', '\'']);
    complete_from_list(ctx.categories.iter().map(String::as_str), needle, "", |v| {
        format_quoted_category_insert("rename", v)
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

fn complete_category_sort_arg(rest: &str, ctx: &CompletionContext<'_>) -> Vec<SlashCompletion> {
    if let Some((target_raw, mode_query)) = split_quoted_target_pair(rest, true) {
        return complete_from_list(
            ["manual", "alpha", "recent", "default"].into_iter(),
            mode_query,
            "",
            |v| format!("/category sort {target_raw} {v}"),
        );
    }
    let needle = rest.trim_start_matches(['"', '\'']);
    complete_from_list(
        ["favorites", "channels", "direct_messages"]
            .into_iter()
            .chain(ctx.categories.iter().map(String::as_str)),
        needle,
        "",
        |v| format_quoted_category_insert("sort", v),
    )
}
