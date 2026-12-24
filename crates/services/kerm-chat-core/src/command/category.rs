//! Parsing for the `/category` sidebar category management slash command.

use kerm_chat_api::models::channel::CategorySorting;

use crate::sidebar::validate_category_name;

/// Parsed subcommand for `/category <subcommand> ...`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CategoryCommand {
    /// `/category create <name>` — create a new custom sidebar category.
    Create {
        /// Validated display name for the new custom category.
        name: String,
    },
    /// `/category rename <old> <new>` — rename an existing custom sidebar category.
    Rename {
        /// Existing custom category query (supports quoted multi-word names).
        target: String,
        /// New display name for the custom category.
        new_name: String,
    },
    /// `/category delete <name>` — delete an existing custom sidebar category.
    Delete {
        /// Existing custom category query (supports multi-word names).
        target: String,
    },
    /// `/category move <channel> <category>` — move a channel into another sidebar category.
    Move {
        /// Channel or DM query token (may carry a leading `#` or `@`).
        channel: String,
        /// Target category query (standard alias or custom display name).
        category: String,
    },
    /// `/category sort <category> <default|manual|alpha|recent>` — change a category's sort mode.
    Sort {
        /// Target category query (standard alias or custom display name; supports quotes).
        target: String,
        /// Requested sorting mode.
        sorting: CategorySorting,
    },
    /// `/category read [category]` — mark all unread channels in a category/section as read.
    Read {
        /// Optional target section or category query (defaults to selected section / active category).
        target: Option<String>,
    },
    /// Missing or unrecognized subcommand/arguments; frontends should display usage help.
    Usage,
}

/// Parses the trimmed argument tail of `/category <args>` into a [`CategoryCommand`].
#[must_use]
pub fn parse_category_args(raw_args: &str) -> CategoryCommand {
    let trimmed = raw_args.trim();
    if trimmed.eq_ignore_ascii_case("read") {
        return CategoryCommand::Read { target: None };
    }
    let Some((sub, rest)) = trimmed.split_once(char::is_whitespace) else {
        return CategoryCommand::Usage;
    };
    let rest = rest.trim();
    if sub.eq_ignore_ascii_case("read") {
        return parse_read_args(rest);
    }
    if rest.is_empty() {
        return CategoryCommand::Usage;
    }
    if sub.eq_ignore_ascii_case("create") {
        return parse_create_args(rest);
    }
    if sub.eq_ignore_ascii_case("rename") {
        return parse_rename_args(rest);
    }
    if sub.eq_ignore_ascii_case("delete") {
        return parse_delete_args(rest);
    }
    if sub.eq_ignore_ascii_case("move") {
        return parse_move_args(rest);
    }
    if sub.eq_ignore_ascii_case("sort") {
        return parse_sort_args(rest);
    }
    CategoryCommand::Usage
}

fn parse_create_args(rest: &str) -> CategoryCommand {
    let raw = strip_matching_quotes(rest);
    validate_category_name(raw).map_or(CategoryCommand::Usage, |name| CategoryCommand::Create {
        name,
    })
}

fn parse_rename_args(rest: &str) -> CategoryCommand {
    parse_target_and_value(rest, |raw_new| {
        validate_category_name(strip_matching_quotes(raw_new.trim()))
    })
    .map_or(CategoryCommand::Usage, |(target, new_name)| {
        CategoryCommand::Rename { target, new_name }
    })
}

fn parse_delete_args(rest: &str) -> CategoryCommand {
    let target = strip_matching_quotes(rest).trim();
    if target.is_empty() {
        return CategoryCommand::Usage;
    }
    CategoryCommand::Delete {
        target: target.to_owned(),
    }
}

fn parse_move_args(rest: &str) -> CategoryCommand {
    let Some((channel, category)) = rest.split_once(char::is_whitespace) else {
        return CategoryCommand::Usage;
    };
    let category = strip_matching_quotes(category).trim();
    if channel.is_empty() || category.is_empty() {
        return CategoryCommand::Usage;
    }
    CategoryCommand::Move {
        channel: channel.to_owned(),
        category: category.to_owned(),
    }
}

fn parse_sort_args(rest: &str) -> CategoryCommand {
    parse_target_and_value(rest, |raw_mode| {
        match raw_mode.trim().to_ascii_lowercase().as_str() {
            "default" => Some(CategorySorting::Default),
            "manual" => Some(CategorySorting::Manual),
            "alpha" | "alphabetical" => Some(CategorySorting::Alphabetical),
            "recent" | "recency" => Some(CategorySorting::Recent),
            _ => None,
        }
    })
    .map_or(CategoryCommand::Usage, |(target, sorting)| {
        CategoryCommand::Sort { target, sorting }
    })
}

fn parse_read_args(rest: &str) -> CategoryCommand {
    let target = strip_matching_quotes(rest).trim();
    CategoryCommand::Read {
        target: (!target.is_empty()).then(|| target.to_owned()),
    }
}

fn parse_target_and_value<T>(
    rest: &str,
    parse_rhs: impl FnOnce(&str) -> Option<T>,
) -> Option<(String, T)> {
    let (raw_target, rhs) = split_quoted_target_pair(rest, false)?;
    let target = raw_target.trim();
    if target.is_empty() {
        return None;
    }
    Some((target.to_owned(), parse_rhs(rhs)?))
}

pub(super) fn split_quoted_target_pair(rest: &str, keep_quotes: bool) -> Option<(&str, &str)> {
    let first = rest.chars().next()?;
    if first == '"' || first == '\'' {
        let after_open = &rest[first.len_utf8()..];
        let close_idx = after_open.find(first)?;
        let token_end = first.len_utf8() + close_idx + first.len_utf8();
        let tail = &rest[token_end..];
        if !tail.starts_with(char::is_whitespace) {
            return None;
        }
        let target = if keep_quotes {
            &rest[..token_end]
        } else {
            &after_open[..close_idx]
        };
        return Some((target, tail.trim_start()));
    }
    let (target, tail) = rest.split_once(char::is_whitespace)?;
    Some((target, tail.trim_start()))
}

fn strip_matching_quotes(s: &str) -> &str {
    let trimmed = s.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::channel::CategorySorting;

    use super::{CategoryCommand, parse_category_args};

    #[test]
    fn parses_category_create_with_single_and_multiword_names() {
        assert_eq!(
            parse_category_args("create Ops"),
            CategoryCommand::Create {
                name: "Ops".to_owned(),
            }
        );
        assert_eq!(
            parse_category_args("  CREATE   Project Alpha  "),
            CategoryCommand::Create {
                name: "Project Alpha".to_owned(),
            }
        );
        assert_eq!(
            parse_category_args(r#"create "Ops & Alerts""#),
            CategoryCommand::Create {
                name: "Ops & Alerts".to_owned(),
            }
        );
    }

    #[test]
    fn parses_category_rename_for_unquoted_and_quoted_targets() {
        assert_eq!(
            parse_category_args("rename Ops Platform"),
            CategoryCommand::Rename {
                target: "Ops".to_owned(),
                new_name: "Platform".to_owned(),
            }
        );
        assert_eq!(
            parse_category_args("rename Ops Platform & SRE"),
            CategoryCommand::Rename {
                target: "Ops".to_owned(),
                new_name: "Platform & SRE".to_owned(),
            }
        );
        assert_eq!(
            parse_category_args(r#"rename "Ops & Alerts" New Name"#),
            CategoryCommand::Rename {
                target: "Ops & Alerts".to_owned(),
                new_name: "New Name".to_owned(),
            }
        );
        assert_eq!(
            parse_category_args(r#"RENAME 'Project Alpha' "Project Beta""#),
            CategoryCommand::Rename {
                target: "Project Alpha".to_owned(),
                new_name: "Project Beta".to_owned(),
            }
        );
    }

    #[test]
    fn parses_category_delete_with_single_and_multiword_names() {
        assert_eq!(
            parse_category_args("delete Ops"),
            CategoryCommand::Delete {
                target: "Ops".to_owned(),
            }
        );
        assert_eq!(
            parse_category_args("  DELETE  Project Alpha  "),
            CategoryCommand::Delete {
                target: "Project Alpha".to_owned(),
            }
        );
        assert_eq!(
            parse_category_args(r#"delete "Ops & Alerts""#),
            CategoryCommand::Delete {
                target: "Ops & Alerts".to_owned(),
            }
        );
    }

    #[test]
    fn parses_category_move_with_single_and_multiword_target() {
        assert_eq!(
            parse_category_args("move #general favorites"),
            CategoryCommand::Move {
                channel: "#general".to_owned(),
                category: "favorites".to_owned(),
            }
        );
        assert_eq!(
            parse_category_args("  MOVE  alice   Project Alpha  "),
            CategoryCommand::Move {
                channel: "alice".to_owned(),
                category: "Project Alpha".to_owned(),
            }
        );
        assert_eq!(
            parse_category_args(r#"move #ops "Ops & Alerts""#),
            CategoryCommand::Move {
                channel: "#ops".to_owned(),
                category: "Ops & Alerts".to_owned(),
            }
        );
        assert_eq!(
            parse_category_args("move #ops 'Project Alpha'"),
            CategoryCommand::Move {
                channel: "#ops".to_owned(),
                category: "Project Alpha".to_owned(),
            }
        );
    }

    #[test]
    fn rejects_incomplete_blank_or_unknown_category_subcommands() {
        for raw in [
            "",
            "   ",
            "create",
            "create   ",
            "create \x1b[31m\x1b[0m",
            r#"create """#,
            "rename",
            "rename Ops",
            "rename Ops   ",
            r#"rename "Ops & Alerts""#,
            r#"rename "Ops & Alerts"New"#,
            r#"rename "unclosed New"#,
            r#"rename "" New"#,
            "delete",
            "delete   ",
            r#"delete """#,
            "move",
            "move #general",
            "move #general   ",
            r#"move #general """#,
            "sort",
            "sort Ops",
            "sort Ops unknown",
            r#"sort "" alpha"#,
            r#"sort "Ops & Alerts""#,
            "unknown a b",
        ] {
            assert_eq!(
                parse_category_args(raw),
                CategoryCommand::Usage,
                "raw={raw:?}"
            );
        }
    }

    #[test]
    fn parses_category_sort_subcommand() {
        for (raw, target, sorting) in [
            (
                "sort channels alpha",
                "channels",
                CategorySorting::Alphabetical,
            ),
            (
                r#"SORT "Ops & Alerts" recency"#,
                "Ops & Alerts",
                CategorySorting::Recent,
            ),
            (
                "sort 'Project Alpha' default",
                "Project Alpha",
                CategorySorting::Default,
            ),
            (
                "sort favorites manual",
                "favorites",
                CategorySorting::Manual,
            ),
            (
                "sort dms alphabetical",
                "dms",
                CategorySorting::Alphabetical,
            ),
        ] {
            assert_eq!(
                parse_category_args(raw),
                CategoryCommand::Sort {
                    target: target.to_owned(),
                    sorting,
                }
            );
        }
    }

    #[test]
    fn parses_category_read_subcommand() {
        assert_eq!(
            parse_category_args("read"),
            CategoryCommand::Read { target: None }
        );
        assert_eq!(
            parse_category_args("  READ  "),
            CategoryCommand::Read { target: None }
        );
        assert_eq!(
            parse_category_args("read channels"),
            CategoryCommand::Read {
                target: Some("channels".to_owned()),
            }
        );
        assert_eq!(
            parse_category_args(r#"read "Ops & Alerts""#),
            CategoryCommand::Read {
                target: Some("Ops & Alerts".to_owned()),
            }
        );
    }
}
