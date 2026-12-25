//! Normalized server-advertised slash command catalog and web-only command filtering.

use std::collections::HashSet;

use kerm_app::{CommandDef, sanitize_display_text};
use kerm_chat_api::models::command::CommandSuggestion;

/// Server slash commands that depend entirely on Mattermost/kChat web-client UI state and are
/// both hidden from autocomplete and blocked from execution in headless/TUI frontends.
pub const WEB_ONLY_SERVER_COMMANDS: &[&str] = &["settings", "collapse", "expand", "shortcuts"];

/// Server slash commands hidden from autocomplete (e.g. because their interactive web dialog
/// cannot be driven from a TUI) while still permitted for direct `/command ...` execution.
pub const AUTOCOMPLETE_HIDDEN_SERVER_COMMANDS: &[&str] = &["poll"];

/// Normalized server-advertised slash command discovered from kChat autocomplete suggestions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerCommand {
    /// Lowercased command trigger without leading `'/'` (e.g. `"header"`, `"leave"`).
    pub name: String,
    /// Trimmed argument hint advertised by the server (e.g. `"[text]"`), or empty if none.
    pub hint: String,
    /// Trimmed human-readable description advertised by the server.
    pub description: String,
}

impl ServerCommand {
    /// Returns `true` when the server advertised an argument hint for this command.
    #[must_use]
    pub const fn takes_arg(&self) -> bool {
        !self.hint.is_empty()
    }
}

fn matches_any_command(name: &str, list: &[&str]) -> bool {
    let normalized = name.trim().trim_start_matches('/');
    list.iter().any(|&cmd| cmd.eq_ignore_ascii_case(normalized))
}

/// Returns `true` when `name` (with optional leading `'/'`) is a web-only server command whose
/// execution is blocked in headless/TUI frontends (ASCII case-insensitive).
#[must_use]
pub fn is_execution_blocked_web_only(name: &str) -> bool {
    matches_any_command(name, WEB_ONLY_SERVER_COMMANDS)
}

/// Returns `true` when `name` (with optional leading `'/'`) should be hidden from server-command
/// autocomplete in headless/TUI frontends (ASCII case-insensitive).
#[must_use]
pub fn is_hidden_from_autocomplete(name: &str) -> bool {
    is_execution_blocked_web_only(name)
        || matches_any_command(name, AUTOCOMPLETE_HIDDEN_SERVER_COMMANDS)
}

/// Returns `true` when `name` collides with any local command's canonical name or alias
/// (ASCII case-insensitive).
#[must_use]
pub fn collides_with_local(name: &str, local_defs: &[CommandDef]) -> bool {
    local_defs.iter().any(|def| {
        def.name.eq_ignore_ascii_case(name)
            || def
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(name))
    })
}

/// Normalizes raw server command suggestions into a deduplicated [`ServerCommand`] catalog.
///
/// Extracts triggers from `complete` (falling back to `suggestion`), strips whitespace and
/// leading `'/'`, lowercases ASCII, drops empty/whitespace-containing triggers, excludes
/// web-only commands and any command colliding with `local_defs` (names or aliases), and
/// preserves first-seen input order.
#[must_use]
pub fn normalize_server_commands(
    suggestions: Vec<CommandSuggestion>,
    local_defs: &[CommandDef],
) -> Vec<ServerCommand> {
    let mut seen = HashSet::with_capacity(suggestions.len());
    let mut result = Vec::with_capacity(suggestions.len());
    for suggestion in suggestions {
        let Some(name) = extract_trigger(&suggestion) else {
            continue;
        };
        if is_hidden_from_autocomplete(&name)
            || collides_with_local(&name, local_defs)
            || !seen.insert(name.clone())
        {
            continue;
        }
        result.push(ServerCommand {
            name,
            hint: sanitize_display_text(&suggestion.hint).trim().to_owned(),
            description: sanitize_display_text(&suggestion.description)
                .trim()
                .to_owned(),
        });
    }
    result
}

fn extract_trigger(suggestion: &CommandSuggestion) -> Option<String> {
    let clean_complete = sanitize_display_text(&suggestion.complete);
    let from_complete = clean_complete.trim().trim_start_matches('/');
    let clean_suggestion;
    let raw = if from_complete.is_empty() {
        clean_suggestion = sanitize_display_text(&suggestion.suggestion);
        clean_suggestion.trim().trim_start_matches('/')
    } else {
        from_complete
    };
    let normalized = raw.to_ascii_lowercase();
    (!normalized.is_empty() && !normalized.contains(char::is_whitespace)).then_some(normalized)
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::command::CommandSuggestion;

    use super::{
        AUTOCOMPLETE_HIDDEN_SERVER_COMMANDS, ServerCommand, WEB_ONLY_SERVER_COMMANDS,
        is_execution_blocked_web_only, is_hidden_from_autocomplete, normalize_server_commands,
    };
    use crate::command::COMMAND_SPECS;

    fn suggestion(complete: &str, suggestion: &str, hint: &str, desc: &str) -> CommandSuggestion {
        CommandSuggestion {
            complete: complete.to_owned(),
            suggestion: suggestion.to_owned(),
            hint: hint.to_owned(),
            description: desc.to_owned(),
            icon_data: String::new(),
        }
    }

    #[test]
    fn web_only_policy_separates_blocked_commands_from_autocomplete_hidden_ones() {
        for cmd in WEB_ONLY_SERVER_COMMANDS {
            for variant in [
                (*cmd).to_owned(),
                format!("/{cmd}"),
                format!(" /{} ", cmd.to_ascii_uppercase()),
            ] {
                assert!(is_hidden_from_autocomplete(&variant));
                assert!(is_execution_blocked_web_only(&variant));
            }
        }
        for cmd in AUTOCOMPLETE_HIDDEN_SERVER_COMMANDS {
            for variant in [
                (*cmd).to_owned(),
                format!("/{cmd}"),
                format!(" /{} ", cmd.to_ascii_uppercase()),
            ] {
                assert!(is_hidden_from_autocomplete(&variant));
                assert!(!is_execution_blocked_web_only(&variant));
            }
        }
        for allowed in ["header", "/leave", ""] {
            assert!(!is_hidden_from_autocomplete(allowed));
            assert!(!is_execution_blocked_web_only(allowed));
        }
    }

    #[test]
    fn normalize_filters_web_only_local_collisions_invalid_and_duplicates() {
        let raw = vec![
            suggestion("/Giphy", "/giphy", "  [query]  ", "  Send a GIF  "),
            suggestion("", "/leave", "", "Leave channel"),
            // Collides with local canonical commands and aliases:
            suggestion("/Header", "/header", "[text]", "Server header"),
            suggestion("mute", "/mute", "", "Server mute"),
            suggestion("SEARCH", "/search", "[terms]", "Server search"),
            suggestion("help", "/help", "", "Server help"),
            suggestion("flagged", "/flagged", "", "Alias of saved"),
            suggestion("reminders", "/reminders", "", "Server reminders"),
            suggestion("upload", "/upload", "", "Alias of attach"),
            // Web-only commands:
            suggestion("settings", "/settings", "", "Open settings"),
            suggestion("/collapse", "/collapse", "", "Collapse"),
            suggestion("EXPAND", "/expand", "", "Expand"),
            suggestion("shortcuts", "/shortcuts", "", "Shortcuts"),
            suggestion("poll", "/poll", "[q]", "Poll"),
            // Invalid / blank / whitespace-containing triggers:
            suggestion("", "", "", "Blank"),
            suggestion("   ", "/", "", "Slash only"),
            suggestion("bad cmd", "/bad cmd", "", "Contains space"),
            // Duplicate of earlier `giphy` (case-insensitive):
            suggestion("GIPHY", "/giphy", "[other]", "Duplicate giphy"),
            // Quick presence shortcut (not in COMMAND_SPECS, so remains discoverable):
            suggestion("online", "/online", "", "Set status online"),
        ];

        let normalized = normalize_server_commands(raw, COMMAND_SPECS);
        assert_eq!(
            normalized,
            vec![
                ServerCommand {
                    name: "giphy".to_owned(),
                    hint: "[query]".to_owned(),
                    description: "Send a GIF".to_owned(),
                },
                ServerCommand {
                    name: "leave".to_owned(),
                    hint: String::new(),
                    description: "Leave channel".to_owned(),
                },
                ServerCommand {
                    name: "online".to_owned(),
                    hint: String::new(),
                    description: "Set status online".to_owned(),
                },
            ]
        );
        assert!(normalized[0].takes_arg());
        assert!(!normalized[1].takes_arg());
        assert!(!normalized[2].takes_arg());
    }

    #[test]
    fn normalize_sanitizes_ansi_osc_control_and_bidi_and_still_excludes_spoofed_triggers() {
        let raw = vec![
            suggestion(
                "\x1b[31m/gi\u{202E}phy\x07",
                "/giphy",
                "\x1b]8;;https://evil.example\x07[query]\x1b]8;;\x07\x00",
                "Send\t\x1b[1mgif\x1b[0m\u{2066}!\nnext",
            ),
            // Escape-prefixed web-only and local-colliding triggers must still be excluded:
            suggestion("\x1b[31msettings", "/settings", "", "Spoofed settings"),
            suggestion("\x1b[31mmute", "/mute", "", "Spoofed mute"),
            suggestion("", "\x1b[32m/poll", "", "Spoofed poll via suggestion"),
        ];

        let normalized = normalize_server_commands(raw, COMMAND_SPECS);
        assert_eq!(
            normalized,
            vec![ServerCommand {
                name: "giphy".to_owned(),
                hint: "[query]".to_owned(),
                description: "Send gif! next".to_owned(),
            }]
        );
    }
}
