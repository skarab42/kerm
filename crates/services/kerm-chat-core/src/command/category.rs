//! Parsing for the `/category` sidebar category management slash command.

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
    /// Missing or unrecognized subcommand/arguments; frontends should display usage help.
    Usage,
}

/// Parses the trimmed argument tail of `/category <args>` into a [`CategoryCommand`].
#[must_use]
pub fn parse_category_args(raw_args: &str) -> CategoryCommand {
    let trimmed = raw_args.trim();
    let Some((sub, rest)) = trimmed.split_once(char::is_whitespace) else {
        return CategoryCommand::Usage;
    };
    let rest = rest.trim();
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
    CategoryCommand::Usage
}

fn parse_create_args(rest: &str) -> CategoryCommand {
    let raw = strip_matching_quotes(rest);
    validate_category_name(raw).map_or(CategoryCommand::Usage, |name| CategoryCommand::Create {
        name,
    })
}

fn parse_rename_args(rest: &str) -> CategoryCommand {
    let Some((raw_target, raw_new)) = split_rename_pair(rest) else {
        return CategoryCommand::Usage;
    };
    let target = raw_target.trim();
    let new_raw = strip_matching_quotes(raw_new.trim());
    let Some(new_name) = validate_category_name(new_raw) else {
        return CategoryCommand::Usage;
    };
    if target.is_empty() {
        return CategoryCommand::Usage;
    }
    CategoryCommand::Rename {
        target: target.to_owned(),
        new_name,
    }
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
    let category = category.trim();
    if channel.is_empty() || category.is_empty() {
        return CategoryCommand::Usage;
    }
    CategoryCommand::Move {
        channel: channel.to_owned(),
        category: category.to_owned(),
    }
}

fn split_rename_pair(rest: &str) -> Option<(&str, &str)> {
    let first = rest.chars().next()?;
    if first == '"' || first == '\'' {
        let after_open = &rest[first.len_utf8()..];
        let close_idx = after_open.find(first)?;
        let target = &after_open[..close_idx];
        let tail = &after_open[close_idx + first.len_utf8()..];
        if !tail.starts_with(char::is_whitespace) {
            return None;
        }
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
            "unknown a b",
        ] {
            assert_eq!(
                parse_category_args(raw),
                CategoryCommand::Usage,
                "raw={raw:?}"
            );
        }
    }
}
