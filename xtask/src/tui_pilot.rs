//! Interactive PTY driver and visual inspector for `kerm` TUI applications.

mod contrast;
mod daemon;
mod keys;
mod png;
mod protocol;
mod render;
#[cfg(test)]
mod tests;

use std::{
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant},
};

use clap::{Parser, Subcommand};

use self::{
    contrast::ThemeBg,
    daemon::{DaemonConfig, run_daemon},
    keys::{MouseButton, ScrollDir, encode_key, encode_mouse_click, encode_mouse_scroll},
    protocol::{Request, Response, send_request, session_path},
};

#[derive(Debug, Parser)]
#[command(
    name = "tui-pilot",
    about = "Interactive PTY driver, PNG renderer, and WCAG contrast auditor for kerm TUIs"
)]
struct Cli {
    /// Named session identifier (allows multiple concurrent TUI sessions).
    #[arg(long, default_value = "default", global = true)]
    session: String,

    #[command(subcommand)]
    command: SubCmd,
}

#[derive(Debug, Subcommand)]
enum SubCmd {
    /// Start a background PTY session running a TUI command.
    Start {
        /// Terminal width in columns.
        #[arg(long, default_value_t = 120)]
        cols: u16,
        /// Terminal height in rows.
        #[arg(long, default_value_t = 36)]
        rows: u16,
        /// Optional `.env` file loaded into the child process (never printed).
        #[arg(long)]
        env_file: Option<PathBuf>,
        /// Optional working directory for the child process.
        #[arg(long)]
        cwd: Option<PathBuf>,
        /// Command and arguments to execute inside the PTY (after `--`).
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        cmd: Vec<String>,
    },
    /// Internal: run the PTY daemon in the foreground (spawned by `start`).
    #[command(hide = true)]
    Daemon {
        #[arg(long)]
        cols: u16,
        #[arg(long)]
        rows: u16,
        #[arg(long)]
        env_file: Option<PathBuf>,
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        cmd: Vec<String>,
    },
    /// Send one or more named keystrokes (e.g. `Tab`, `Shift+Tab`, `Enter`, `Ctrl+k`, `Down`).
    Press {
        /// Key names to send in sequence.
        #[arg(required = true)]
        keys: Vec<String>,
    },
    /// Type literal UTF-8 text into the active TUI.
    Type {
        /// Literal text to send.
        text: String,
    },
    /// Send an SGR mouse click at 0-indexed `(col, row)`.
    Click {
        /// 0-indexed column.
        col: u16,
        /// 0-indexed row.
        row: u16,
        /// Mouse button.
        #[arg(long, value_enum, default_value_t = MouseButton::Left)]
        button: MouseButton,
    },
    /// Send an SGR mouse wheel event at 0-indexed `(col, row)`.
    Scroll {
        /// Scroll direction.
        #[arg(value_enum)]
        direction: ScrollDir,
        /// 0-indexed column.
        col: u16,
        /// 0-indexed row.
        row: u16,
        /// Number of scroll ticks to send.
        #[arg(long, default_value_t = 1)]
        steps: u16,
    },
    /// Resize the PTY and terminal emulator.
    Resize {
        /// New width in columns.
        cols: u16,
        /// New height in rows.
        rows: u16,
    },
    /// Wait for text to appear and/or for terminal output to stabilize.
    Wait {
        /// Optional substring that must be visible on screen.
        #[arg(long)]
        text: Option<String>,
        /// Quiet window in milliseconds before considering the frame stable.
        #[arg(long, default_value_t = 150)]
        stable_ms: u64,
        /// Maximum wait time in milliseconds.
        #[arg(long, default_value_t = 10_000)]
        timeout_ms: u64,
    },
    /// Dump the current terminal screen as plain text or structured JSON (+ WCAG contrast).
    Snapshot {
        /// Emit structured JSON including cursor, dimensions, and WCAG contrast report.
        #[arg(long)]
        json: bool,
        /// Simulated terminal background for resolving default colors.
        #[arg(long, value_enum, default_value_t = ThemeBg::Dark)]
        bg: ThemeBg,
    },
    /// Render the current terminal screen to a crisp PNG image.
    Screenshot {
        /// Output PNG path.
        #[arg(long)]
        out: PathBuf,
        /// Simulated terminal background (`dark` or `light`).
        #[arg(long, value_enum, default_value_t = ThemeBg::Dark)]
        bg: ThemeBg,
    },
    /// Stop the running TUI process and shut down the daemon.
    Stop,
}

/// Entry point invoked by `tui_pilot_bin.rs`.
pub(crate) fn run() -> ExitCode {
    let cli = Cli::parse();
    match execute(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("tui-pilot error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn execute(cli: Cli) -> Result<(), String> {
    let session = cli.session;
    match cli.command {
        SubCmd::Start {
            cols,
            rows,
            env_file,
            cwd,
            cmd,
        } => start_detached(&session, cols, rows, env_file, cwd, cmd),
        SubCmd::Daemon {
            cols,
            rows,
            env_file,
            cwd,
            cmd,
        } => run_daemon(&DaemonConfig {
            session,
            cols,
            rows,
            env_file,
            cwd,
            command: cmd,
        }),
        SubCmd::Snapshot { json, bg } => run_snapshot(&session, json, bg),
        SubCmd::Screenshot { out, bg } => run_screenshot(&session, out, bg),
        SubCmd::Stop => send_checked(&session, &Request::Stop, Duration::from_secs(5)).map(|_| ()),
        other => execute_interaction(&session, other),
    }
}

fn execute_interaction(session: &str, cmd: SubCmd) -> Result<(), String> {
    match cmd {
        SubCmd::Press { keys } => run_press(session, &keys),
        SubCmd::Type { text } => {
            let req = Request::Write {
                bytes: text.into_bytes(),
            };
            send_checked(session, &req, Duration::from_secs(5)).map(|_| ())
        }
        SubCmd::Click { col, row, button } => {
            let req = Request::Write {
                bytes: encode_mouse_click(button, col, row),
            };
            send_checked(session, &req, Duration::from_secs(5)).map(|_| ())
        }
        SubCmd::Scroll {
            direction,
            col,
            row,
            steps,
        } => run_scroll(session, direction, col, row, steps),
        SubCmd::Resize { cols, rows } => send_checked(
            session,
            &Request::Resize { cols, rows },
            Duration::from_secs(5),
        )
        .map(|_| ()),
        SubCmd::Wait {
            text,
            stable_ms,
            timeout_ms,
        } => {
            let req = Request::Wait {
                text,
                stable_ms,
                timeout_ms,
            };
            let timeout = Duration::from_millis(timeout_ms.saturating_add(2_000));
            send_checked(session, &req, timeout).map(|_| ())
        }
        _ => Ok(()),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "daemon spawn forwards session geometry, env file, cwd, and command"
)]
fn start_detached(
    session: &str,
    cols: u16,
    rows: u16,
    env_file: Option<PathBuf>,
    cwd: Option<PathBuf>,
    cmd: Vec<String>,
) -> Result<(), String> {
    let meta = session_path(session);
    if meta.exists() && send_request(session, &Request::Ping, Duration::from_millis(500)).is_ok() {
        return Err(format!(
            "session `{session}` is already running; run `tui-pilot --session {session} stop` first"
        ));
    }

    let exe = std::env::current_exe()
        .map_err(|err| format!("failed to locate tui-pilot binary: {err}"))?;
    let mut daemon_cmd = Command::new(exe);
    daemon_cmd.args(["--session", session, "daemon"]).args([
        "--cols",
        &cols.to_string(),
        "--rows",
        &rows.to_string(),
    ]);
    if let Some(path) = env_file {
        daemon_cmd.arg("--env-file").arg(path);
    }
    if let Some(dir) = cwd {
        daemon_cmd.arg("--cwd").arg(dir);
    }
    daemon_cmd.arg("--").args(cmd);
    daemon_cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    let _child = daemon_cmd
        .spawn()
        .map_err(|err| format!("failed to spawn tui-pilot daemon: {err}"))?;

    wait_for_daemon_ready(session)
}

fn wait_for_daemon_ready(session: &str) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Ok(resp) = send_request(session, &Request::Ping, Duration::from_millis(300))
            && resp.ok
        {
            println!(
                "started session `{session}` ({}x{})",
                resp.cols.unwrap_or(0),
                resp.rows.unwrap_or(0)
            );
            return Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    }
    Err(format!(
        "tui-pilot daemon for session `{session}` did not become ready within 5s"
    ))
}

fn run_press(session: &str, keys: &[String]) -> Result<(), String> {
    for key in keys {
        let bytes = encode_key(key)?;
        let _resp = send_checked(session, &Request::Write { bytes }, Duration::from_secs(5))?;
    }
    Ok(())
}

fn run_scroll(session: &str, dir: ScrollDir, col: u16, row: u16, steps: u16) -> Result<(), String> {
    let seq = encode_mouse_scroll(dir, col, row);
    for _ in 0..steps {
        let _resp = send_checked(
            session,
            &Request::Write { bytes: seq.clone() },
            Duration::from_secs(5),
        )?;
    }
    Ok(())
}

fn run_snapshot(session: &str, json: bool, bg: ThemeBg) -> Result<(), String> {
    let req = Request::Snapshot {
        bg,
        include_contrast: json,
    };
    let resp = send_checked(session, &req, Duration::from_secs(5))?;
    if json {
        let out = serde_json::to_string_pretty(&resp)
            .map_err(|err| format!("failed to format snapshot JSON: {err}"))?;
        println!("{out}");
    } else if let Some(text) = resp.text {
        println!("{text}");
    }
    Ok(())
}

fn run_screenshot(session: &str, out: PathBuf, bg: ThemeBg) -> Result<(), String> {
    let abs_out = if out.is_absolute() {
        out
    } else {
        std::env::current_dir()
            .map_err(|err| format!("failed to resolve current directory: {err}"))?
            .join(out)
    };
    let req = Request::Screenshot { out: abs_out, bg };
    let resp = send_checked(session, &req, Duration::from_secs(10))?;
    if let Some(path) = resp.screenshot {
        println!("{}", path.display());
    }
    Ok(())
}

fn send_checked(session: &str, request: &Request, timeout: Duration) -> Result<Response, String> {
    let resp = send_request(session, request, timeout)?;
    if resp.ok {
        Ok(resp)
    } else {
        Err(resp
            .error
            .unwrap_or_else(|| "unknown daemon error".to_owned()))
    }
}
