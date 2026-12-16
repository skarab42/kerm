//! Subprocess regression test verifying `kerm-chat` returns a normal error (not a panic) when
//! TUI initialization fails without an interactive terminal.

use std::{
    fs, io,
    process::{Command, Stdio},
};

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
    let temp = tempfile::tempdir()?;
    let log_path = temp.path().join("kerm-chat.log");
    let config_dir = temp.path().join("config");
    let data_dir = temp.path().join("data");
    let home_dir = temp.path().join("home");
    fs::create_dir_all(&config_dir)?;
    fs::create_dir_all(&data_dir)?;
    fs::create_dir_all(&home_dir)?;
    fs::write(
        config_dir.join("config.toml"),
        "[auth]\nbackend = \"env\"\n",
    )?;

    let output = detached_command(env!("CARGO_BIN_EXE_kerm-chat"))
        .current_dir(temp.path())
        .env("KERM_CONFIG_DIR", &config_dir)
        .env("KERM_DATA_DIR", &data_dir)
        .env("XDG_CONFIG_HOME", &config_dir)
        .env("XDG_DATA_HOME", &data_dir)
        .env("HOME", &home_dir)
        .env("APPDATA", &config_dir)
        .env("LOCALAPPDATA", &data_dir)
        .env("USERPROFILE", &home_dir)
        .env("KERM_NO_UPDATE_CHECK", "1")
        .env("KERM_API_TOKEN", "kerm-startup-error-test-token")
        .env_remove("KERM_CHAT_API_TOKEN")
        .env_remove("IK_API_TOKEN")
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
