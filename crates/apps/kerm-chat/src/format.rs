//! Chat-specific text formatting (Markdown newline preservation, timestamps & presence labels)
//! plus `kerm-tui` text helpers.

use kerm_chat_api::models::user::PresenceState;
pub(crate) use kerm_tui::{init_local_offset, sanitize_multiline_text, sanitize_terminal_text};
use rust_i18n::t;

/// Formats a Unix millisecond timestamp as `HH:MM` in the local offset (fallback UTC).
#[must_use]
pub(crate) fn format_hhmm(unix_ms: u64) -> String {
    i64::try_from(unix_ms).map_or_else(|_| "--:--".to_owned(), kerm_tui::format_hhmm)
}

/// Formats a Unix millisecond timestamp as `YYYY-MM-DD` in the local offset (fallback UTC).
#[must_use]
pub(crate) fn format_date(unix_ms: u64) -> String {
    i64::try_from(unix_ms).map_or_else(|_| "----/--/--".to_owned(), kerm_tui::format_date)
}

/// Formats a Unix millisecond timestamp as `YYYY-MM-DD HH:MM` in the local offset (fallback UTC).
#[must_use]
pub(crate) fn format_scheduled_timestamp(unix_ms: u64) -> String {
    format!("{} {}", format_date(unix_ms), format_hhmm(unix_ms))
}

/// Returns the current UTC Unix timestamp in milliseconds, or `0` if the system clock precedes the epoch.
#[must_use]
pub(crate) fn current_unix_ms() -> u64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(elapsed) => u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
        Err(err) => {
            tracing::warn!(error = %err, "system clock precedes UNIX_EPOCH");
            0
        }
    }
}

/// Prepares a raw chat message for TUI Markdown rendering by applying terminal-safe multiline
/// sanitization and `:shortcode:` resolution (`kerm_tui::format_multiline_text`), then delegating
/// Markdown extension escaping and hard-break preservation to [`kerm_chat_core::markdown`].
#[must_use]
pub(crate) fn prepare_chat_markdown(raw: &str) -> String {
    let formatted = kerm_tui::format_multiline_text(raw);
    kerm_chat_core::markdown::prepare_formatted_chat_markdown(&formatted)
}

/// Returns the localized human-readable label for a [`PresenceState`].
#[must_use]
pub(crate) fn presence_label(status: &PresenceState) -> String {
    match status {
        PresenceState::Online => t!("status.presence_online").into_owned(),
        PresenceState::Away => t!("status.presence_away").into_owned(),
        PresenceState::Dnd => t!("status.presence_dnd").into_owned(),
        PresenceState::Offline => t!("status.presence_offline").into_owned(),
        PresenceState::Other(raw) => raw.clone(),
    }
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::user::PresenceState;

    use super::{
        format_date, format_hhmm, prepare_chat_markdown, presence_label, sanitize_multiline_text,
        sanitize_terminal_text,
    };

    #[test]
    fn formats_timestamps_cleanly() {
        assert_eq!(format_hhmm(1_765_026_000_000).len(), 5);
        assert_eq!(format_date(1_765_026_000_000).len(), 10);
    }

    #[test]
    fn strips_ansi_osc_and_control_characters_from_remote_text() {
        let evil = "hi\x1b]52;c;ZGF0YQ==\x07\x1b[2J\x1b[?1049l\u{009b}31m\x08world\nnext";
        let single = sanitize_terminal_text(evil);
        assert_eq!(single, "hiworld next");
        assert!(!single.chars().any(char::is_control));

        let multi = sanitize_multiline_text(evil);
        assert_eq!(multi, "hiworld\nnext");
        assert!(!multi.contains('\x1b'));
        assert!(!multi.contains('\x07'));
    }

    #[test]
    fn normalizes_macos_nfd_accents_and_narrow_spaces() {
        let macos_name = "Capture d'e\u{0301}cran\u{202f}2026-11-07.png";
        assert_eq!(
            sanitize_terminal_text(macos_name),
            "Capture d'écran 2026-11-07.png"
        );
    }

    #[test]
    fn prepare_chat_markdown_applies_terminal_width_hazard_sanitization() {
        assert_eq!(
            prepare_chat_markdown("Cafe\u{0301}\u{00a0}10\u{202f}€\u{200b} :rocket:"),
            "Café 10 € 🚀"
        );
    }

    #[test]
    fn formats_presence_labels_and_preserves_unknown_variants() {
        for status in PresenceState::STANDARD {
            assert_ne!(presence_label(status), "");
        }
        assert_eq!(
            presence_label(&PresenceState::Other("custom".to_owned())),
            "custom"
        );
    }

    #[test]
    fn prepare_chat_markdown_renders_frontmatter_inline_lists_blockquotes_and_fences_cleanly() {
        let theme = kerm_tui::Theme::from_preset(kerm_tui::ThemePreset::Charm);
        let fm = prepare_chat_markdown("---\nkey: value\n---");
        let rendered_fm: String = kerm_tui::render_markdown(&fm, &theme)
            .lines
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            rendered_fm.contains("key: value"),
            "leading --- must not swallow body as YAML front-matter:\n{rendered_fm}"
        );

        let inline_md = prepare_chat_markdown("**a**\n`b`");
        assert_eq!(kerm_tui::render_markdown(&inline_md, &theme).lines.len(), 2);

        let escaped_bs_md = prepare_chat_markdown("a\\\\\nb");
        assert_eq!(
            kerm_tui::render_markdown(&escaped_bs_md, &theme)
                .lines
                .len(),
            2
        );

        let hard_bs_md = prepare_chat_markdown("a\\\nb");
        assert_eq!(
            kerm_tui::render_markdown(&hard_bs_md, &theme).lines.len(),
            2
        );

        let quote_md = prepare_chat_markdown("> a\n> b");
        assert_eq!(kerm_tui::render_markdown(&quote_md, &theme).lines.len(), 2);

        let list_md = prepare_chat_markdown("- a\n- b");
        assert_eq!(kerm_tui::render_markdown(&list_md, &theme).lines.len(), 2);

        let code_md = prepare_chat_markdown("```rs\nlet x = 1;\nlet y = 2;\n```");
        let rendered_code = kerm_tui::render_markdown(&code_md, &theme);
        let code_lines: Vec<String> = rendered_code
            .lines
            .iter()
            .map(ToString::to_string)
            .collect();
        assert!(code_lines.iter().any(|l| l == "let x = 1;"));
        assert!(code_lines.iter().any(|l| l == "let y = 2;"));
    }

    #[test]
    fn prepare_chat_markdown_blocks_numeric_and_named_entity_bypass_in_tui_render() {
        let theme = kerm_tui::Theme::from_preset(kerm_tui::ThemePreset::Charm);
        let prepared =
            prepare_chat_markdown("ok &#x202e;spoof &#27;[31mred It&#39;s &#65; &ZeroWidthSpace;");
        let rendered = kerm_tui::render_markdown(&prepared, &theme);
        let joined: String = rendered
            .lines
            .iter()
            .flat_map(|line| line.spans.iter())
            .map(|span| span.content.as_ref())
            .collect();

        assert!(!joined.contains('\u{202e}'), "BiDi leaked: {joined:?}");
        assert!(!joined.contains('\x1b'), "ESC leaked: {joined:?}");
        assert!(!joined.contains('\u{200b}'), "ZWSP leaked: {joined:?}");
        assert!(
            !joined.chars().any(char::is_control),
            "control char leaked: {joined:?}"
        );
        assert!(
            !joined.chars().any(kerm_tui::text::is_bidi_override),
            "BiDi override leaked: {joined:?}"
        );
        assert!(joined.contains("It's A"), "benign refs broken: {joined:?}");
    }
}
