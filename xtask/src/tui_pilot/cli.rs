//! Command-line argument definitions for `tui-pilot`.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use super::{
    contrast::ThemeBg,
    keys::{MouseButton, ScrollDir},
};

/// Top-level `tui-pilot` CLI arguments.
#[derive(Debug, Parser)]
#[command(
    name = "tui-pilot",
    about = "Interactive PTY driver, PNG renderer, and WCAG contrast auditor for kerm TUIs"
)]
pub(crate) struct Cli {
    /// Named session identifier (allows multiple concurrent TUI sessions).
    #[arg(long, default_value = "default", global = true)]
    pub(crate) session: String,

    /// Subcommand to execute.
    #[command(subcommand)]
    pub(crate) command: SubCmd,
}

/// Supported `tui-pilot` subcommands.
#[derive(Debug, Subcommand)]
pub(crate) enum SubCmd {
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
