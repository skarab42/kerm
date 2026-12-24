//! Parsing for the `/category` sidebar category management slash command.

/// Parsed subcommand for `/category <subcommand> ...`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CategoryCommand {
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
    if !sub.eq_ignore_ascii_case("move") {
        return CategoryCommand::Usage;
    }
    let rest = rest.trim_start();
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

#[cfg(test)]
mod tests {
    use super::{CategoryCommand, parse_category_args};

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
    fn rejects_incomplete_or_unknown_category_subcommands() {
        for raw in [
            "",
            "   ",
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
