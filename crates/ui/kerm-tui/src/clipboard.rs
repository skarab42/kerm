//! Cross-platform clipboard text copy with environment-aware routing
//! (native OS clipboard via `arboard` locally, OSC 52 with `tmux` passthrough over SSH or fallback).

use std::io::{self, Write, stdout};

use base64::{Engine as _, engine::general_purpose::STANDARD};
pub use kerm_app::clipboard::write_os_clipboard;

use crate::notify::wrap_tmux_passthrough;

/// Terminal environment properties that govern clipboard transport selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipboardEnvironment {
    /// Whether the session is running over SSH (`SSH_TTY` or `SSH_CONNECTION` is non-empty).
    pub over_ssh: bool,
    /// Whether the session is running inside `tmux` (`TMUX` is non-empty).
    pub in_tmux: bool,
}

impl ClipboardEnvironment {
    /// Detects clipboard environment flags from the current process environment.
    #[must_use]
    pub fn from_env() -> Self {
        Self::detect_from_env(|key| std::env::var(key).ok())
    }

    /// Pure environment detection using an injectable lookup for deterministic tests.
    #[must_use]
    pub fn detect_from_env<F>(lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let is_non_empty = |key: &str| lookup(key).is_some_and(|val| !val.is_empty());
        Self {
            over_ssh: is_non_empty("SSH_TTY") || is_non_empty("SSH_CONNECTION"),
            in_tmux: is_non_empty("TMUX"),
        }
    }
}

/// Transport that fulfilled a clipboard copy request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardRoute {
    /// Copied directly to the local OS clipboard via `arboard`.
    Os,
    /// Copied directly via OSC 52 because the session is running over SSH.
    Osc52,
    /// Fell back to OSC 52 after the local OS clipboard write failed.
    Osc52Fallback,
}

/// Encodes `text` as an OSC 52 clipboard escape sequence targeting the system clipboard (`c`).
///
/// When `in_tmux` is `true`, wraps the sequence in a `tmux` DCS passthrough envelope
/// (`\x1bPtmux;...\x1b\\`) with internal `ESC` bytes doubled.
#[must_use]
pub fn encode_osc52_sequence(text: &str, in_tmux: bool) -> String {
    let encoded = STANDARD.encode(text.as_bytes());
    let osc52 = format!("\x1b]52;c;{encoded}\x1b\\");
    wrap_tmux_passthrough(&osc52, in_tmux)
}

fn write_osc52_with_tmux(text: &str, in_tmux: bool) -> io::Result<()> {
    let seq = encode_osc52_sequence(text, in_tmux);
    let mut out = stdout().lock();
    out.write_all(seq.as_bytes())?;
    out.flush()
}

/// Writes `text` to the terminal clipboard via OSC 52 on `stdout`, auto-detecting `tmux`.
///
/// # Errors
///
/// Returns any I/O error raised when writing to or flushing `stdout`.
pub fn write_osc52_clipboard(text: &str) -> io::Result<()> {
    let in_tmux = ClipboardEnvironment::from_env().in_tmux;
    write_osc52_with_tmux(text, in_tmux)
}

/// Copies `text` to the clipboard using environment-aware routing.
///
/// - Over SSH (`SSH_TTY` or `SSH_CONNECTION` non-empty): skips the remote host's OS clipboard
///   and writes directly via OSC 52 (with `tmux` passthrough when `TMUX` is non-empty).
/// - Locally: writes to the native OS clipboard first, falling back to OSC 52 only when the
///   OS clipboard fails.
///
/// # Errors
///
/// Returns the OSC 52 I/O error if copying fails over SSH, or if both the local OS clipboard
/// and the OSC 52 fallback fail.
pub fn copy_to_clipboard(text: &str) -> io::Result<ClipboardRoute> {
    copy_to_clipboard_with(
        text,
        ClipboardEnvironment::from_env(),
        write_os_clipboard,
        write_osc52_with_tmux,
    )
}

/// Environment-aware clipboard routing with injectable OS and OSC 52 writers for deterministic tests.
///
/// # Errors
///
/// Returns the error produced by `write_osc52` when running over SSH, or when `write_os` fails
/// locally and the OSC 52 fallback also fails.
pub fn copy_to_clipboard_with<FOs, FOsc>(
    text: &str,
    env: ClipboardEnvironment,
    write_os: FOs,
    write_osc52: FOsc,
) -> io::Result<ClipboardRoute>
where
    FOs: FnOnce(&str) -> io::Result<()>,
    FOsc: FnOnce(&str, bool) -> io::Result<()>,
{
    if env.over_ssh {
        write_osc52(text, env.in_tmux)?;
        return Ok(ClipboardRoute::Osc52);
    }

    match write_os(text) {
        Ok(()) => Ok(ClipboardRoute::Os),
        Err(os_err) => {
            tracing::debug!(
                error = %os_err,
                in_tmux = env.in_tmux,
                "OS clipboard write failed; falling back to OSC 52"
            );
            write_osc52(text, env.in_tmux)?;
            Ok(ClipboardRoute::Osc52Fallback)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::Cell,
        io::{self, ErrorKind},
    };

    use super::{
        ClipboardEnvironment, ClipboardRoute, copy_to_clipboard_with, encode_osc52_sequence,
    };

    fn env_lookup<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |key| {
            pairs
                .iter()
                .find_map(|(k, v)| (*k == key).then(|| (*v).to_string()))
        }
    }

    #[test]
    fn encodes_plain_ascii_osc52() {
        let seq = encode_osc52_sequence("hello world", false);
        assert_eq!(seq, "\x1b]52;c;aGVsbG8gd29ybGQ=\x1b\\");
    }

    #[test]
    fn encodes_utf8_and_emoji_osc52() {
        let seq = encode_osc52_sequence("Café 🚀", false);
        assert_eq!(seq, "\x1b]52;c;Q2Fmw6kg8J+agA==\x1b\\");
    }

    #[test]
    fn wraps_osc52_in_tmux_dcs_passthrough_with_doubled_esc() {
        let seq = encode_osc52_sequence("hello", true);
        assert_eq!(seq, "\x1bPtmux;\x1b\x1b]52;c;aGVsbG8=\x1b\x1b\\\x1b\\");
    }

    #[test]
    fn encodes_empty_text_osc52() {
        assert_eq!(encode_osc52_sequence("", false), "\x1b]52;c;\x1b\\");
        assert_eq!(
            encode_osc52_sequence("", true),
            "\x1bPtmux;\x1b\x1b]52;c;\x1b\x1b\\\x1b\\"
        );
    }

    #[test]
    fn detects_local_environment_without_ssh_or_tmux() {
        let env = ClipboardEnvironment::detect_from_env(env_lookup(&[]));
        assert_eq!(
            env,
            ClipboardEnvironment {
                over_ssh: false,
                in_tmux: false,
            }
        );
    }

    #[test]
    fn detects_ssh_from_ssh_tty_and_ssh_connection() {
        let from_tty =
            ClipboardEnvironment::detect_from_env(env_lookup(&[("SSH_TTY", "/dev/pts/1")]));
        assert!(from_tty.over_ssh);
        assert!(!from_tty.in_tmux);

        let from_conn = ClipboardEnvironment::detect_from_env(env_lookup(&[(
            "SSH_CONNECTION",
            "10.0.0.1 12345 10.0.0.2 22",
        )]));
        assert!(from_conn.over_ssh);
        assert!(!from_conn.in_tmux);
    }

    #[test]
    fn ignores_empty_ssh_and_tmux_env_vars() {
        let env = ClipboardEnvironment::detect_from_env(env_lookup(&[
            ("SSH_TTY", ""),
            ("SSH_CONNECTION", ""),
            ("TMUX", ""),
        ]));
        assert_eq!(
            env,
            ClipboardEnvironment {
                over_ssh: false,
                in_tmux: false,
            }
        );
    }

    #[test]
    fn detects_tmux_when_non_empty() {
        let local_tmux = ClipboardEnvironment::detect_from_env(env_lookup(&[(
            "TMUX",
            "/tmp/tmux-1000/default,123,0",
        )]));
        assert!(!local_tmux.over_ssh);
        assert!(local_tmux.in_tmux);

        let ssh_tmux = ClipboardEnvironment::detect_from_env(env_lookup(&[
            ("SSH_TTY", "/dev/pts/0"),
            ("TMUX", "/tmp/tmux-1000/default,123,0"),
        ]));
        assert!(ssh_tmux.over_ssh);
        assert!(ssh_tmux.in_tmux);
    }

    #[test]
    fn local_os_success_returns_os_route_without_calling_osc52() {
        let env = ClipboardEnvironment {
            over_ssh: false,
            in_tmux: false,
        };
        let os_called = Cell::new(false);
        let terminal_called = Cell::new(false);

        let result = copy_to_clipboard_with(
            "hello",
            env,
            |text| {
                assert_eq!(text, "hello");
                os_called.set(true);
                Ok(())
            },
            |_text, _in_tmux| {
                terminal_called.set(true);
                Ok(())
            },
        );

        assert_eq!(result.map_err(|err| err.kind()), Ok(ClipboardRoute::Os));
        assert!(os_called.get());
        assert!(!terminal_called.get());
    }

    #[test]
    fn local_os_failure_falls_back_to_osc52_and_forwards_in_tmux() {
        for in_tmux in [false, true] {
            let env = ClipboardEnvironment {
                over_ssh: false,
                in_tmux,
            };
            let os_called = Cell::new(false);
            let terminal_tmux = Cell::new(None);

            let result = copy_to_clipboard_with(
                "fallback text",
                env,
                |_text| {
                    os_called.set(true);
                    Err(io::Error::other("no display server"))
                },
                |text, passed_tmux| {
                    assert_eq!(text, "fallback text");
                    terminal_tmux.set(Some(passed_tmux));
                    Ok(())
                },
            );

            assert_eq!(
                result.map_err(|err| err.kind()),
                Ok(ClipboardRoute::Osc52Fallback)
            );
            assert!(os_called.get());
            assert_eq!(terminal_tmux.get(), Some(in_tmux));
        }
    }

    #[test]
    fn local_os_and_osc52_both_failing_returns_error() {
        let env = ClipboardEnvironment {
            over_ssh: false,
            in_tmux: false,
        };

        let result = copy_to_clipboard_with(
            "hello",
            env,
            |_text| Err(io::Error::other("os clipboard unavailable")),
            |_text, _in_tmux| Err(io::Error::new(ErrorKind::BrokenPipe, "stdout closed")),
        );

        assert_eq!(result.map_err(|err| err.kind()), Err(ErrorKind::BrokenPipe));
    }

    #[test]
    fn remote_ssh_skips_os_clipboard_and_routes_directly_to_osc52() {
        for in_tmux in [false, true] {
            let env = ClipboardEnvironment {
                over_ssh: true,
                in_tmux,
            };
            let os_called = Cell::new(false);
            let terminal_tmux = Cell::new(None);

            let result = copy_to_clipboard_with(
                "remote text",
                env,
                |_text| {
                    os_called.set(true);
                    Ok(())
                },
                |text, passed_tmux| {
                    assert_eq!(text, "remote text");
                    terminal_tmux.set(Some(passed_tmux));
                    Ok(())
                },
            );

            assert_eq!(result.map_err(|err| err.kind()), Ok(ClipboardRoute::Osc52));
            assert!(!os_called.get());
            assert_eq!(terminal_tmux.get(), Some(in_tmux));
        }
    }

    #[test]
    fn remote_ssh_osc52_failure_returns_error_without_calling_os() {
        let env = ClipboardEnvironment {
            over_ssh: true,
            in_tmux: true,
        };
        let os_called = Cell::new(false);

        let result = copy_to_clipboard_with(
            "remote text",
            env,
            |_text| {
                os_called.set(true);
                Ok(())
            },
            |_text, _in_tmux| Err(io::Error::new(ErrorKind::BrokenPipe, "stdout closed")),
        );

        assert!(!os_called.get());
        assert_eq!(result.map_err(|err| err.kind()), Err(ErrorKind::BrokenPipe));
    }
}
