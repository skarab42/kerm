//! Subprocess regression test verifying `kerm-meet` returns a normal error (not a panic) when
//! TUI initialization fails without an interactive terminal.

use std::{
    fs, io,
    path::PathBuf,
    process::{Command, Stdio},
};

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.0.exists()
            && let Err(err) = fs::remove_file(&self.0)
        {
            eprintln!(
                "failed to clean up temp log file {}: {err}",
                self.0.display()
            );
        }
    }
}

fn detached_command(bin: &str) -> Command {
    #[cfg(target_os = "linux")]
    {
        let mut cmd = Command::new("setsid");
        cmd.arg("-w").arg(bin);
        cmd
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("perl");
        cmd.args([
            "-MPOSIX=setsid",
            "-e",
            "POSIX::setsid() > 0 or die \"setsid: $!\"; exec @ARGV or die \"exec: $!\"",
            "--",
            bin,
        ]);
        cmd
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        let mut cmd = Command::new(bin);
        cmd.creation_flags(DETACHED_PROCESS);
        cmd
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        Command::new(bin)
    }
}

#[test]
fn non_tty_startup_returns_error_without_panicking() -> io::Result<()> {
    let log_path = std::env::temp_dir().join(format!(
        "kerm-meet-startup-error-{}.log",
        std::process::id()
    ));
    let _guard = TempFileGuard(log_path.clone());

    let output = detached_command(env!("CARGO_BIN_EXE_kerm-meet"))
        .arg("--log-file")
        .arg(&log_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        log_path.exists(),
        "expected binary to initialize logging before terminal failure; stderr was:\n{stderr}"
    );
    assert!(
        !output.status.success(),
        "expected non-zero exit status without a TTY; stderr was:\n{stderr}"
    );
    assert!(
        !stderr.trim().is_empty(),
        "expected a non-empty error message on stderr"
    );
    assert!(
        !stderr.contains("panicked at"),
        "expected a normal error instead of a Rust panic; stderr was:\n{stderr}"
    );

    Ok(())
}
