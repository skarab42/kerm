//! Terminal & OS desktop notifications, terminal bell, window title (`OSC 0`),
//! and shared `tmux` DCS passthrough wrapping.
//!
//! Strictly locale-agnostic: callers in binary crates format and localize all user-facing text.

#[cfg(test)]
mod tests;

use std::{
    io::{self, Write, stdout},
    sync::atomic::{AtomicBool, Ordering},
};

use crate::text::{sanitize_terminal_text, truncate_to_width};

/// Tracks whether this process has set a custom `OSC 0` window title since startup/last reset.
static WINDOW_TITLE_MODIFIED: AtomicBool = AtomicBool::new(false);

/// ASCII bell (`BEL`) byte used to alert the terminal emulator.
pub const BEL: &str = "\x07";

/// Maximum display width for notification titles before ellipsis truncation.
const MAX_NOTIFY_TITLE_WIDTH: usize = 64;
/// Maximum display width for notification bodies before ellipsis truncation.
const MAX_NOTIFY_BODY_WIDTH: usize = 200;
/// Maximum display width for terminal window/tab titles (`OSC 0`).
const MAX_WINDOW_TITLE_WIDTH: usize = 80;
/// Replacement identifier used for Kitty `OSC 99` notifications.
const KITTY_NOTIFY_ID: &str = "kerm";

/// Active delivery mechanism selected for desktop/terminal notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyTransport {
    /// Kitty desktop notification protocol (`OSC 99`, title + body + replacement ID).
    Osc99,
    /// `rxvt`/Ghostty/WezTerm/VTE/foot desktop notification (`OSC 777;notify;title;body`).
    Osc777,
    /// iTerm2/Warp/SSH fallback notification (`OSC 9;payload`).
    Osc9,
    /// Native OS notification center via `notify-rust`.
    NativeOs,
}

/// Detected terminal or host environment hint (locale-agnostic identifier for UI diagnostics).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyTerminalHint {
    /// Kitty terminal (`KITTY_WINDOW_ID`).
    Kitty,
    /// Ghostty terminal (`GHOSTTY_RESOURCES_DIR` or `TERM_PROGRAM=ghostty`).
    Ghostty,
    /// `WezTerm` (`TERM_PROGRAM=WezTerm`).
    WezTerm,
    /// VTE-based terminal (`VTE_VERSION`).
    Vte,
    /// Foot terminal (`TERM=foot*`).
    Foot,
    /// iTerm2 (`TERM_PROGRAM=iTerm.app`).
    ITerm2,
    /// Warp (`TERM_PROGRAM=WarpTerminal`).
    Warp,
    /// Remote SSH session without a recognized outer terminal variable.
    Ssh,
    /// Local terminal delegating to the OS notification daemon.
    NativeOs,
}

/// Terminal notification capabilities detected once at startup from environment variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotifyCapabilities {
    /// Selected notification delivery transport.
    pub transport: NotifyTransport,
    /// Detected terminal or environment hint.
    pub hint: NotifyTerminalHint,
    /// Whether the session is running inside `tmux` (`TMUX` is set).
    pub in_tmux: bool,
    /// Whether the session is running over SSH (`SSH_TTY` or `SSH_CONNECTION` is set).
    pub over_ssh: bool,
}

impl NotifyCapabilities {
    /// Detects notification capabilities from the current process environment.
    #[must_use]
    pub fn from_env() -> Self {
        Self::detect_from_env(|key| std::env::var(key).ok())
    }

    /// Pure capability detection using an injectable environment lookup for deterministic tests.
    #[must_use]
    pub fn detect_from_env<F>(lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let in_tmux = is_non_empty(&lookup, "TMUX");
        let over_ssh = is_non_empty(&lookup, "SSH_TTY") || is_non_empty(&lookup, "SSH_CONNECTION");

        let fallback = if over_ssh {
            (NotifyTransport::Osc9, NotifyTerminalHint::Ssh)
        } else {
            (NotifyTransport::NativeOs, NotifyTerminalHint::NativeOs)
        };
        let (transport, hint) = detect_osc_terminal(&lookup).unwrap_or(fallback);
        Self {
            transport,
            hint,
            in_tmux,
            over_ssh,
        }
    }
}

fn is_non_empty<F>(lookup: &F, key: &str) -> bool
where
    F: Fn(&str) -> Option<String>,
{
    lookup(key).is_some_and(|val| !val.is_empty())
}

fn detect_osc_terminal<F>(lookup: &F) -> Option<(NotifyTransport, NotifyTerminalHint)>
where
    F: Fn(&str) -> Option<String>,
{
    if is_non_empty(lookup, "KITTY_WINDOW_ID") {
        return Some((NotifyTransport::Osc99, NotifyTerminalHint::Kitty));
    }
    let term_program = lookup("TERM_PROGRAM");
    if is_non_empty(lookup, "GHOSTTY_RESOURCES_DIR") || term_program.as_deref() == Some("ghostty") {
        return Some((NotifyTransport::Osc777, NotifyTerminalHint::Ghostty));
    }
    if term_program.as_deref() == Some("WezTerm") {
        return Some((NotifyTransport::Osc777, NotifyTerminalHint::WezTerm));
    }
    if is_non_empty(lookup, "VTE_VERSION") {
        return Some((NotifyTransport::Osc777, NotifyTerminalHint::Vte));
    }
    if lookup("TERM").is_some_and(|term| term.starts_with("foot")) {
        return Some((NotifyTransport::Osc777, NotifyTerminalHint::Foot));
    }
    match term_program.as_deref() {
        Some("iTerm.app") => Some((NotifyTransport::Osc9, NotifyTerminalHint::ITerm2)),
        Some("WarpTerminal") => Some((NotifyTransport::Osc9, NotifyTerminalHint::Warp)),
        _ => None,
    }
}

/// Wraps an escape sequence in a `tmux` DCS passthrough envelope (`\x1bPtmux;...\x1b\\`)
/// with internal `ESC` bytes doubled when `in_tmux` is `true`.
#[must_use]
pub fn wrap_tmux_passthrough(sequence: &str, in_tmux: bool) -> String {
    if in_tmux {
        let escaped = sequence.replace('\x1b', "\x1b\x1b");
        format!("\x1bPtmux;{escaped}\x1b\\")
    } else {
        sequence.to_owned()
    }
}

/// Sanitizes a string for inclusion in an OSC payload: strips escape sequences, control
/// characters (`\x00..=\x1f`, `\x7f`, C1), optional `;` delimiters, and truncates to `max_width`.
#[must_use]
fn sanitize_osc_field(input: &str, max_width: usize, strip_semicolons: bool) -> String {
    let cleaned: String = sanitize_terminal_text(input)
        .chars()
        .filter(|&ch| !ch.is_control() && (!strip_semicolons || ch != ';'))
        .collect();
    truncate_to_width(cleaned.trim(), max_width)
}

/// Encodes an `OSC 9` notification (`\x1b]9;<payload>\x07`), optionally wrapped for `tmux`.
#[must_use]
pub fn encode_osc9(title: &str, body: &str, in_tmux: bool) -> String {
    let clean_title = sanitize_osc_field(title, MAX_NOTIFY_TITLE_WIDTH, false);
    let clean_body = sanitize_osc_field(body, MAX_NOTIFY_BODY_WIDTH, false);
    let payload = match (clean_title.is_empty(), clean_body.is_empty()) {
        (true, true) => String::new(),
        (false, true) => clean_title,
        (true, false) => clean_body,
        (false, false) => format!("{clean_title}: {clean_body}"),
    };
    wrap_tmux_passthrough(&format!("\x1b]9;{payload}\x07"), in_tmux)
}

/// Encodes an `OSC 777` notification (`\x1b]777;notify;<title>;<body>\x07`), optionally wrapped
/// for `tmux`.
#[must_use]
pub fn encode_osc777(title: &str, body: &str, in_tmux: bool) -> String {
    let clean_title = sanitize_osc_field(title, MAX_NOTIFY_TITLE_WIDTH, true);
    let clean_body = sanitize_osc_field(body, MAX_NOTIFY_BODY_WIDTH, true);
    wrap_tmux_passthrough(
        &format!("\x1b]777;notify;{clean_title};{clean_body}\x07"),
        in_tmux,
    )
}

/// Encodes a Kitty `OSC 99` notification with replacement ID, title, and optional body,
/// optionally wrapped for `tmux`.
#[must_use]
pub fn encode_osc99(id: &str, title: &str, body: &str, in_tmux: bool) -> String {
    let clean_id: String = id
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        .collect();
    let effective_id = if clean_id.is_empty() {
        KITTY_NOTIFY_ID
    } else {
        clean_id.as_str()
    };
    let clean_title = sanitize_osc_field(title, MAX_NOTIFY_TITLE_WIDTH, true);
    let clean_body = sanitize_osc_field(body, MAX_NOTIFY_BODY_WIDTH, true);
    let seq = if clean_body.is_empty() {
        format!("\x1b]99;i={effective_id}:d=1:p=title;{clean_title}\x1b\\")
    } else {
        format!(
            "\x1b]99;i={effective_id}:d=0:p=title;{clean_title}\x1b\\\x1b]99;i={effective_id}:d=1:p=body;{clean_body}\x1b\\"
        )
    };
    wrap_tmux_passthrough(&seq, in_tmux)
}

/// Encodes an `OSC 0` terminal window/tab title sequence (`\x1b]0;<title>\x07`).
#[must_use]
pub fn encode_osc0_title(title: &str) -> String {
    let clean = sanitize_osc_field(title, MAX_WINDOW_TITLE_WIDTH, false);
    format!("\x1b]0;{clean}\x07")
}

/// Sends a desktop or terminal notification using the detected [`NotifyCapabilities`].
///
/// Native OS notifications are dispatched on a dedicated OS thread so Linux `zbus` never calls
/// `block_on` inside a Tokio worker thread. All failures are logged via `tracing`.
pub fn send_desktop_notification(caps: NotifyCapabilities, title: &str, body: &str) {
    match caps.transport {
        NotifyTransport::Osc99 => {
            let seq = encode_osc99(KITTY_NOTIFY_ID, title, body, caps.in_tmux);
            write_stdout_sequence(&seq, "OSC 99 notification");
        }
        NotifyTransport::Osc777 => {
            let seq = encode_osc777(title, body, caps.in_tmux);
            write_stdout_sequence(&seq, "OSC 777 notification");
        }
        NotifyTransport::Osc9 => {
            let seq = encode_osc9(title, body, caps.in_tmux);
            write_stdout_sequence(&seq, "OSC 9 notification");
        }
        NotifyTransport::NativeOs => {
            spawn_native_notification(title, body);
        }
    }
}

fn spawn_native_notification(title: &str, body: &str) {
    let clean_title = sanitize_osc_field(title, MAX_NOTIFY_TITLE_WIDTH, false);
    let clean_body = sanitize_osc_field(body, MAX_NOTIFY_BODY_WIDTH, false);
    let spawn = std::thread::Builder::new()
        .name("kerm-notify".to_owned())
        .spawn(move || {
            let mut notification = notify_rust::Notification::new();
            notification
                .appname("kerm")
                .summary(&clean_title)
                .body(&clean_body);
            if let Err(err) = notification.show() {
                tracing::debug!(error = %err, "native OS notification failed");
            }
        });
    if let Err(err) = spawn {
        tracing::warn!(error = %err, "failed to spawn native notification thread");
    }
}

/// Dispatches a desktop/terminal notification and/or terminal bell based on `desktop` and `bell`.
pub fn dispatch_notification(
    caps: NotifyCapabilities,
    title: &str,
    body: &str,
    desktop: bool,
    bell: bool,
) {
    if desktop {
        send_desktop_notification(caps, title, body);
    }
    if bell {
        ring_bell();
    }
}

/// Applies `title` via `OSC 0`, or resets the window title when `title` is empty.
pub fn apply_window_title(title: &str) {
    if title.is_empty() {
        reset_window_title();
    } else {
        set_window_title(title);
    }
}

/// Rings the terminal bell (`BEL`, `\x07`) on `stdout`.
pub fn ring_bell() {
    write_stdout_sequence(BEL, "terminal bell");
}

/// Sets the terminal window/tab title via `OSC 0` and records that the title was modified.
pub fn set_window_title(title: &str) {
    WINDOW_TITLE_MODIFIED.store(true, Ordering::Relaxed);
    let seq = encode_osc0_title(title);
    write_stdout_sequence(&seq, "OSC 0 window title");
}

/// Resets the terminal window/tab title via an empty `OSC 0` sequence and clears the modified flag.
pub fn reset_window_title() {
    WINDOW_TITLE_MODIFIED.store(false, Ordering::Relaxed);
    write_stdout_sequence("\x1b]0;\x07", "OSC 0 window title reset");
}

/// Resets the terminal window/tab title only if [`set_window_title`] was called since startup or
/// the previous reset.
pub fn reset_window_title_if_modified() {
    let _ = reset_window_title_if_modified_with(|seq| {
        write_stdout_sequence(seq, "OSC 0 window title reset");
    });
}

fn reset_window_title_if_modified_with(emit: impl FnOnce(&str)) -> bool {
    if WINDOW_TITLE_MODIFIED.swap(false, Ordering::Relaxed) {
        emit("\x1b]0;\x07");
        true
    } else {
        false
    }
}

fn write_stdout_sequence(sequence: &str, label: &str) {
    if let Err(err) = write_stdout_bytes(sequence.as_bytes()) {
        tracing::debug!(error = %err, kind = label, "failed to write terminal sequence");
    }
}

fn write_stdout_bytes(bytes: &[u8]) -> io::Result<()> {
    let mut out = stdout().lock();
    out.write_all(bytes)?;
    out.flush()
}
