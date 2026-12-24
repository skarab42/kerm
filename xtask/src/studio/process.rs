//! Process, temp directory, tool discovery, and mock server lifecycle helpers.

use std::{
    collections::HashMap,
    env::consts::EXE_SUFFIX,
    fs,
    io::{BufRead, BufReader, ErrorKind, Read},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

static TEMP_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);
const MOCK_STARTUP_TIMEOUT: Duration = Duration::from_secs(15);

pub(crate) fn find_tool_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let exe_name = if EXE_SUFFIX.is_empty() || name.ends_with(EXE_SUFFIX) {
        name.to_owned()
    } else {
        format!("{name}{EXE_SUFFIX}")
    };

    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(&exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub(crate) fn assert_tools_available(tools: &[&str]) -> Result<HashMap<String, PathBuf>, String> {
    let mut resolved = HashMap::with_capacity(tools.len());
    let mut missing = Vec::new();

    for &tool in tools {
        if let Some(path) = find_tool_in_path(tool) {
            resolved.insert(tool.to_owned(), path);
        } else {
            missing.push(tool);
        }
    }

    if !missing.is_empty() {
        return Err(format!(
            "required tool(s) not found on PATH: {}. Install vhs, ttyd, and ffmpeg and ensure they are on PATH.",
            missing.join(", ")
        ));
    }

    Ok(resolved)
}

#[derive(Debug)]
pub(crate) struct TempDirGuard {
    path: PathBuf,
    keep_config: bool,
}

impl TempDirGuard {
    pub(crate) fn create(prefix: &str, keep_config: bool) -> Result<Self, String> {
        let seq = TEMP_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |dur| dur.as_nanos());
        let dir_name = format!("{prefix}-{pid}-{nanos}-{seq}");
        let path = std::env::temp_dir().join(dir_name);

        fs::create_dir_all(&path).map_err(|err| {
            format!(
                "failed to create temp config dir `{}`: {err}",
                path.display()
            )
        })?;

        Ok(Self { path, keep_config })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if self.keep_config {
            println!("    Kept temp config dir: {}", self.path.display());
            return;
        }
        if self.path.exists()
            && let Err(err) = fs::remove_dir_all(&self.path)
        {
            eprintln!(
                "warning: failed to remove temp config dir `{}`: {err}",
                self.path.display()
            );
        }
    }
}

#[derive(Debug)]
pub(crate) struct ChildGuard {
    child: Option<Child>,
    label: String,
}

impl ChildGuard {
    pub(crate) fn new(child: Child, label: impl Into<String>) -> Self {
        Self {
            child: Some(child),
            label: label.into(),
        }
    }

    pub(crate) fn wait(&mut self) -> Result<ExitStatus, String> {
        let Some(mut child) = self.child.take() else {
            return Err(format!("process `{}` was already waited on", self.label));
        };
        child
            .wait()
            .map_err(|err| format!("failed to wait on `{}`: {err}", self.label))
    }

    pub(crate) fn kill_and_wait(&mut self) -> Option<i32> {
        let mut child = self.child.take()?;
        match child.try_wait() {
            Ok(Some(status)) => status.code(),
            Ok(None) => {
                if let Err(err) = child.kill()
                    && err.kind() != ErrorKind::InvalidInput
                {
                    eprintln!("warning: failed to kill `{}`: {err}", self.label);
                }
                match child.wait() {
                    Ok(status) => status.code(),
                    Err(err) => {
                        eprintln!("warning: failed to wait on `{}`: {err}", self.label);
                        None
                    }
                }
            }
            Err(err) => {
                eprintln!("warning: failed to check status of `{}`: {err}", self.label);
                None
            }
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _code = self.kill_and_wait();
    }
}

pub(crate) fn parse_endpoint_line(line: &str, expected_keys: &[&str]) -> Option<(String, String)> {
    let (key, raw_value) = line.split_once('=')?;
    let key = key.trim();
    let value = raw_value.trim();
    if expected_keys.contains(&key) && !value.is_empty() {
        Some((key.to_owned(), value.to_owned()))
    } else {
        None
    }
}

pub(crate) fn spawn_string_drain<R: Read + Send + 'static>(
    mut reader: R,
    label: String,
) -> JoinHandle<String> {
    thread::spawn(move || {
        let mut buf = String::new();
        if let Err(err) = reader.read_to_string(&mut buf) {
            eprintln!("warning: failed draining `{label}` output: {err}");
        }
        buf
    })
}

type LineEvent = Option<Result<String, std::io::Error>>;

fn spawn_stdout_line_reader<R: Read + Send + 'static>(
    reader: R,
) -> (mpsc::Receiver<LineEvent>, JoinHandle<()>) {
    let (tx, rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        let mut forwarding = true;
        for line in BufReader::new(reader).lines() {
            if forwarding && tx.send(Some(line)).is_err() {
                forwarding = false;
            }
        }
        if forwarding {
            let _disconnected = tx.send(None);
        }
    });
    (rx, handle)
}

fn join_stderr(handle: JoinHandle<String>) -> String {
    handle.join().map_or_else(
        |_| String::from("<stderr thread panicked>"),
        |text| text.trim().to_owned(),
    )
}

pub(crate) fn read_expected_endpoints(
    rx: &mpsc::Receiver<LineEvent>,
    expected_keys: &[&str],
    label: &str,
) -> Result<HashMap<String, String>, String> {
    let mut vars = HashMap::with_capacity(expected_keys.len());
    let deadline = Instant::now() + MOCK_STARTUP_TIMEOUT;

    while vars.len() < expected_keys.len() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(format!(
                "timed out waiting for `{label}` endpoints on stdout"
            ));
        }

        match rx.recv_timeout(remaining) {
            Ok(Some(Ok(line))) => {
                if let Some((key, value)) = parse_endpoint_line(&line, expected_keys) {
                    vars.insert(key, value);
                }
            }
            Ok(Some(Err(err))) => {
                return Err(format!("failed reading stdout from `{label}`: {err}"));
            }
            Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                return Err(format!(
                    "`{label}` closed stdout before emitting all endpoints"
                ));
            }
            Err(RecvTimeoutError::Timeout) => {
                return Err(format!("timed out reading endpoint line from `{label}`"));
            }
        }
    }

    Ok(vars)
}

#[derive(Debug)]
pub(crate) struct MockServer {
    _guard: ChildGuard,
    pub(crate) env: HashMap<String, String>,
    _stdout_drain: JoinHandle<()>,
    _stderr_drain: JoinHandle<String>,
}

pub(crate) fn start_mock_server(
    binary_path: &Path,
    label: &str,
    expected_keys: &[&str],
    args: &[&str],
) -> Result<MockServer, String> {
    let mut child = Command::new(binary_path)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            format!(
                "failed to start `{label}` at `{}`: {err}",
                binary_path.display()
            )
        })?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("failed to capture stdout for `{label}`"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| format!("failed to capture stderr for `{label}`"))?;

    let mut guard = ChildGuard::new(child, label);
    let stderr_handle = spawn_string_drain(stderr, format!("{label} stderr"));
    let (rx, stdout_handle) = spawn_stdout_line_reader(stdout);

    match read_expected_endpoints(&rx, expected_keys, label) {
        Ok(env) => Ok(MockServer {
            _guard: guard,
            env,
            _stdout_drain: stdout_handle,
            _stderr_drain: stderr_handle,
        }),
        Err(reason) => {
            let exit_code = guard.kill_and_wait();
            let stderr_text = join_stderr(stderr_handle);
            let code_label =
                exit_code.map_or_else(|| String::from("unknown"), |code| code.to_string());
            if stderr_text.is_empty() {
                Err(format!("{reason} (exit code {code_label})"))
            } else {
                Err(format!("{reason} (exit code {code_label}): {stderr_text}"))
            }
        }
    }
}
