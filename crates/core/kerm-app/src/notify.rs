//! Native OS desktop notifications via `notify-rust` and UI-agnostic payload sanitization.

use std::{sync::mpsc, time::Duration};

use crate::text::{sanitize_display_text, truncate_chars};

/// Maximum length for notification titles before ellipsis truncation.
pub const MAX_NOTIFY_TITLE_CHARS: usize = 64;
/// Maximum length for notification bodies before ellipsis truncation.
pub const MAX_NOTIFY_BODY_CHARS: usize = 200;

/// Filters remaining control characters and optional `;` delimiters from an already-sanitized
/// notification string, trimming leading and trailing whitespace.
#[must_use]
pub fn filter_notification_chars(sanitized: &str, strip_semicolons: bool) -> String {
    sanitized
        .chars()
        .filter(|&ch| !ch.is_control() && (!strip_semicolons || ch != ';'))
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Sanitizes and truncates a notification title or body field to `max_chars`.
///
/// Strips ANSI/OSC escape sequences, control characters, `BiDi` overrides, and optional `;`
/// delimiters, then trims whitespace and appends `…` when clipped.
#[must_use]
pub fn sanitize_notification_field(
    input: &str,
    max_chars: usize,
    strip_semicolons: bool,
) -> String {
    let cleaned = filter_notification_chars(&sanitize_display_text(input), strip_semicolons);
    truncate_chars(&cleaned, max_chars)
}

/// Sanitizes and truncates a `(title, body)` pair for native OS desktop notifications.
#[must_use]
pub fn sanitize_notification_payload(title: &str, body: &str) -> (String, String) {
    (
        sanitize_notification_field(title, MAX_NOTIFY_TITLE_CHARS, false),
        sanitize_notification_field(body, MAX_NOTIFY_BODY_CHARS, false),
    )
}

fn show_notification(title: &str, body: &str) -> bool {
    let mut notification = notify_rust::Notification::new();
    notification.appname("kerm").summary(title).body(body);
    match notification.show() {
        Ok(_handle) => true,
        Err(err) => {
            tracing::debug!(error = %err, "native OS notification failed");
            false
        }
    }
}

/// Dispatches a native OS notification with already-sanitized `title` and `body` on a dedicated OS
/// thread so Linux `zbus` never calls `block_on` inside a Tokio worker thread.
pub fn send_native_os_notification(title: String, body: String) {
    let spawn = std::thread::Builder::new()
        .name("kerm-notify".to_owned())
        .spawn(move || {
            let _delivered = show_notification(&title, &body);
        });
    if let Err(err) = spawn {
        tracing::warn!(error = %err, "failed to spawn native notification thread");
    }
}

/// Dispatches a native OS notification with already-sanitized `title` and `body` on a dedicated OS
/// thread and waits up to `timeout` for delivery to succeed.
///
/// Returns `true` only if the notification was successfully shown by the OS within `timeout`;
/// returns `false` on thread spawn failure, OS delivery error, or timeout.
///
/// Intended for fatal-error exit paths where a detached thread would otherwise be terminated by
/// process exit before the OS notification daemon receives the message.
pub fn send_native_os_notification_blocking(
    title: String,
    body: String,
    timeout: Duration,
) -> bool {
    let (done_tx, done_rx) = mpsc::channel();
    let spawn = std::thread::Builder::new()
        .name("kerm-notify".to_owned())
        .spawn(move || {
            let delivered = show_notification(&title, &body);
            if done_tx.send(delivered).is_err() {
                tracing::debug!(
                    "bounded native OS notification receiver dropped before delivery finished"
                );
            }
        });
    if let Err(err) = spawn {
        tracing::warn!(error = %err, "failed to spawn native notification thread");
        return false;
    }
    match done_rx.recv_timeout(timeout) {
        Ok(delivered) => delivered,
        Err(err) => {
            tracing::debug!(error = %err, "bounded native OS notification did not finish in time");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_NOTIFY_BODY_CHARS, MAX_NOTIFY_TITLE_CHARS, sanitize_notification_field,
        sanitize_notification_payload,
    };

    #[test]
    fn sanitize_notification_field_strips_controls_escapes_and_optional_semicolons() {
        let dirty = "  \x1b[31mAlice;Bob\x1b[0m\x07\n\u{202e}hi  ";
        assert_eq!(sanitize_notification_field(dirty, 64, true), "AliceBob hi");
        assert_eq!(
            sanitize_notification_field(dirty, 64, false),
            "Alice;Bob hi"
        );
    }

    #[test]
    fn sanitize_notification_payload_truncates_title_and_body() {
        let long_title = "a".repeat(MAX_NOTIFY_TITLE_CHARS + 20);
        let long_body = "b".repeat(MAX_NOTIFY_BODY_CHARS + 40);
        let (title, body) = sanitize_notification_payload(&long_title, &long_body);
        assert_eq!(title.chars().count(), MAX_NOTIFY_TITLE_CHARS);
        assert!(title.ends_with('…'));
        assert_eq!(body.chars().count(), MAX_NOTIFY_BODY_CHARS);
        assert!(body.ends_with('…'));
    }
}
