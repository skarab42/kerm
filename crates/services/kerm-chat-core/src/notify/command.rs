//! Slash-command argument parsing for `/notify`.

use crate::config::NotifyMode;

/// Parsed target argument for `/notify channel [target]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyChannelArg<'a> {
    /// Target the currently active channel.
    Active,
    /// Target a specific channel by query (slug, display name, or DM user).
    Target(&'a str),
}

/// Parsed argument for `/notify <off|mentions|all|test|channel [target]>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyCommandArg<'a> {
    /// Open or configure per-channel notification settings.
    Channel(NotifyChannelArg<'a>),
    /// Send a test notification.
    Test,
    /// Update the global notification mode.
    Mode(NotifyMode),
}

/// Parses a trimmed `/notify` argument when it addresses per-channel settings
/// (`channel` or `channel <target>`, case-insensitive).
#[must_use]
pub fn parse_notify_channel_arg(trimmed: &str) -> Option<NotifyChannelArg<'_>> {
    if trimmed.eq_ignore_ascii_case("channel") {
        return Some(NotifyChannelArg::Active);
    }
    let (head, rest) = trimmed.split_once(char::is_whitespace)?;
    head.eq_ignore_ascii_case("channel").then(|| {
        let target = rest.trim();
        if target.is_empty() {
            NotifyChannelArg::Active
        } else {
            NotifyChannelArg::Target(target)
        }
    })
}

/// Parses the raw argument string passed to `/notify` into a [`NotifyCommandArg`].
#[must_use]
pub fn parse_notify_command_arg(raw: &str) -> Option<NotifyCommandArg<'_>> {
    let trimmed = raw.trim();
    if let Some(ch_arg) = parse_notify_channel_arg(trimmed) {
        return Some(NotifyCommandArg::Channel(ch_arg));
    }
    if trimmed.eq_ignore_ascii_case("test") {
        return Some(NotifyCommandArg::Test);
    }
    NotifyMode::parse_arg(trimmed).map(NotifyCommandArg::Mode)
}
