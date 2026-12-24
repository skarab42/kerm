//! JSON-over-TCP protocol and session discovery for `tui-pilot`.

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use super::contrast::{ContrastReport, ThemeBg};

/// Request sent from the `tui-pilot` CLI to a running PTY daemon.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub(crate) enum Request {
    /// Check daemon liveness and get screen geometry.
    Ping,
    /// Send raw bytes (keystrokes, text, or mouse escape sequences) to the PTY.
    Write {
        /// Bytes to write to the PTY master.
        bytes: Vec<u8>,
    },
    /// Resize the PTY and terminal emulator.
    Resize {
        /// New column count.
        cols: u16,
        /// New row count.
        rows: u16,
    },
    /// Wait until text appears on screen or output stabilizes.
    Wait {
        /// Substring to wait for, if any.
        text: Option<String>,
        /// Minimum quiet duration in milliseconds before considering output stable.
        stable_ms: u64,
        /// Overall timeout in milliseconds.
        timeout_ms: u64,
    },
    /// Capture current terminal screen state (text, cursor, and optional contrast audit).
    Snapshot {
        /// Background palette to evaluate default colors against.
        bg: ThemeBg,
        /// Include cell-level WCAG contrast report.
        include_contrast: bool,
    },
    /// Render the current terminal screen to a PNG file.
    Screenshot {
        /// Output PNG file path.
        out: PathBuf,
        /// Background palette (`dark` or `light`).
        bg: ThemeBg,
    },
    /// Terminate the child process and shut down the daemon.
    Stop,
}

/// Response returned by the PTY daemon.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Response {
    /// Whether the operation succeeded.
    pub(crate) ok: bool,
    /// Error message when `ok` is `false`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
    /// Current screen width in columns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cols: Option<u16>,
    /// Current screen height in rows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) rows: Option<u16>,
    /// Plain-text screen contents for `snapshot`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) text: Option<String>,
    /// Cursor position `(row, col)` (0-indexed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cursor: Option<(u16, u16)>,
    /// Whether the child process has already exited.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) exited: Option<bool>,
    /// WCAG contrast report when requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) contrast: Option<ContrastReport>,
    /// Saved screenshot path for `screenshot`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) screenshot: Option<PathBuf>,
}

impl Response {
    /// Build a minimal success response.
    pub(crate) const fn ok() -> Self {
        Self {
            ok: true,
            error: None,
            cols: None,
            rows: None,
            text: None,
            cursor: None,
            exited: None,
            contrast: None,
            screenshot: None,
        }
    }

    /// Build an error response.
    pub(crate) fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(msg.into()),
            cols: None,
            rows: None,
            text: None,
            cursor: None,
            exited: None,
            contrast: None,
            screenshot: None,
        }
    }
}

/// Persisted session metadata linking CLI invocations to the background daemon.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct SessionFile {
    /// Local TCP port bound by the daemon (`127.0.0.1:<port>`).
    pub(crate) port: u16,
    /// Daemon process ID.
    pub(crate) pid: u32,
}

/// Compute the temp-directory path for a named session file.
pub(crate) fn session_path(session: &str) -> PathBuf {
    let safe: String = session
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    std::env::temp_dir().join(format!("kerm-tui-pilot-{safe}.json"))
}

/// Write a session file atomically enough for local CLI use.
pub(crate) fn write_session(path: &Path, info: &SessionFile) -> Result<(), String> {
    let json = serde_json::to_string_pretty(info)
        .map_err(|err| format!("failed to serialize session metadata: {err}"))?;
    fs::write(path, json)
        .map_err(|err| format!("failed to write session file `{}`: {err}", path.display()))
}

/// Read an active session file.
pub(crate) fn read_session(path: &Path) -> Result<SessionFile, String> {
    let raw = fs::read_to_string(path).map_err(|err| {
        format!(
            "no active tui-pilot session at `{}` ({err}); run `tui-pilot start` first",
            path.display()
        )
    })?;
    serde_json::from_str(&raw)
        .map_err(|err| format!("corrupted session file `{}`: {err}", path.display()))
}

/// Send a single JSON-line request to the daemon and read its response.
pub(crate) fn send_request(
    session: &str,
    request: &Request,
    timeout: Duration,
) -> Result<Response, String> {
    let info = read_session(&session_path(session))?;
    send_to_port(info.port, request, timeout)
}

/// Send a JSON-line request directly to `127.0.0.1:<port>`.
pub(crate) fn send_to_port(
    port: u16,
    request: &Request,
    timeout: Duration,
) -> Result<Response, String> {
    let addr = format!("127.0.0.1:{port}");
    let mut stream = TcpStream::connect(&addr)
        .map_err(|err| format!("failed to connect to tui-pilot daemon on {addr}: {err}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|err| format!("failed to set read timeout: {err}"))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|err| format!("failed to set write timeout: {err}"))?;

    let mut payload = serde_json::to_string(request)
        .map_err(|err| format!("failed to serialize request: {err}"))?;
    payload.push('\n');
    stream
        .write_all(payload.as_bytes())
        .map_err(|err| format!("failed to write request: {err}"))?;
    stream
        .flush()
        .map_err(|err| format!("failed to flush request: {err}"))?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let bytes = reader
        .read_line(&mut line)
        .map_err(|err| format!("failed to read daemon response: {err}"))?;
    if bytes == 0 {
        return Err("tui-pilot daemon closed the connection unexpectedly".to_owned());
    }
    serde_json::from_str(&line).map_err(|err| format!("invalid daemon response JSON: {err}"))
}
