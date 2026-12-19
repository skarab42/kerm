//! Cross-platform OS file and URL launching without shell parsing.

use std::{
    io,
    path::Path,
    process::{Command, Stdio},
};

/// Opens a local file `path` in the OS default application without shell parsing.
///
/// # Errors
///
/// Returns [`io::Error`] if the path is not valid UTF-8, contains control characters, or the OS
/// launcher fails to spawn.
pub fn open_file_in_os(path: &Path) -> io::Result<()> {
    let target = path
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path is not valid UTF-8"))?;
    open_target_in_os(target)
}

/// Launches a local file path or `http(s)://` URL in the OS default application without shell
/// parsing.
///
/// # Errors
///
/// Returns [`io::Error`] if `target` is empty, contains control characters, or spawning fails.
pub fn open_target_in_os(target: &str) -> io::Result<()> {
    if target.trim().is_empty() || target.chars().any(char::is_control) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid OS open target",
        ));
    }
    spawn_os_open(target)
}

#[cfg(target_os = "windows")]
fn build_os_open_command(target: &str) -> Command {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "Start-Process -FilePath $env:KERM_OPEN_TARGET",
    ])
    .env("KERM_OPEN_TARGET", target)
    .creation_flags(CREATE_NO_WINDOW)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    kerm_core::strip_credential_env_vars(&mut cmd);
    cmd
}

#[cfg(not(target_os = "windows"))]
fn build_os_open_command(target: &str) -> Command {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(target_os = "macos"))]
    let program = "xdg-open";
    let mut cmd = Command::new(program);
    cmd.arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    kerm_core::strip_credential_env_vars(&mut cmd);
    cmd
}

fn spawn_os_open(target: &str) -> io::Result<()> {
    build_os_open_command(target).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsStr, io, path::Path};

    use super::{build_os_open_command, open_file_in_os, open_target_in_os};

    #[test]
    fn open_target_in_os_rejects_empty_whitespace_and_control_chars() {
        let invalid_targets = [
            "",
            "   \t  ",
            "https://example.com\nfoo",
            "https://example.com\rfoo",
            "file\0name.txt",
        ];

        for target in invalid_targets {
            let err = open_target_in_os(target);
            assert_eq!(
                err.err().map(|e| e.kind()),
                Some(io::ErrorKind::InvalidInput),
                "expected InvalidInput for target {target:?}"
            );
        }
    }

    #[test]
    fn open_file_in_os_rejects_invalid_paths() {
        for path in [Path::new(""), Path::new("bad\npath.txt")] {
            let err = open_file_in_os(path);
            assert_eq!(
                err.err().map(|e| e.kind()),
                Some(io::ErrorKind::InvalidInput)
            );
        }
    }

    #[test]
    fn os_open_command_strips_kerm_credential_env_vars() {
        let cmd = build_os_open_command("https://example.com");
        let envs: Vec<(&OsStr, Option<&OsStr>)> = cmd.get_envs().collect();
        for key in kerm_core::CREDENTIAL_ENV_VARS {
            assert!(
                envs.iter()
                    .any(|(k, v)| *k == OsStr::new(key) && v.is_none()),
                "expected credential env var {key} to be explicitly removed"
            );
        }
    }
}
