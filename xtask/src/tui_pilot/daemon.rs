//! Background PTY daemon maintaining a `lipan_pty` session and `vt100::Parser`.

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    num::NonZeroU16,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use lipan_pty::{Command, Master, PtySize, open};
use vt100::Parser;

use super::{
    contrast::{ThemeBg, analyze_screen_contrast},
    protocol::{Request, Response, SessionFile, session_path, write_session},
    render::render_screen_png,
};

/// Configuration for launching a background PTY daemon.
#[derive(Debug)]
pub(crate) struct DaemonConfig {
    /// Logical session name (maps to the temp session metadata file).
    pub(crate) session: String,
    /// Initial terminal width in columns.
    pub(crate) cols: u16,
    /// Initial terminal height in rows.
    pub(crate) rows: u16,
    /// Optional `.env`-format file loaded into the child process environment.
    pub(crate) env_file: Option<PathBuf>,
    /// Optional working directory for the child process.
    pub(crate) cwd: Option<PathBuf>,
    /// Command and arguments to run inside the PTY.
    pub(crate) command: Vec<String>,
}

struct SharedState {
    parser: Parser,
    last_change: Instant,
    exited: bool,
}

/// Run the blocking PTY daemon loop until `Stop` is received.
pub(crate) fn run_daemon(cfg: &DaemonConfig) -> Result<(), String> {
    let (program, args) = cfg
        .command
        .split_first()
        .ok_or_else(|| "missing command to spawn in PTY".to_owned())?;

    let (mut master, slave) = open(PtySize::new(cfg.cols, cfg.rows))
        .map_err(|err| format!("failed to open PTY: {err}"))?;
    let reader = master
        .try_clone()
        .map_err(|err| format!("failed to clone PTY master reader: {err}"))?;

    let cmd = build_child_command(program, args, cfg.env_file.as_deref(), cfg.cwd.as_deref())?;
    let child = slave
        .spawn(cmd)
        .map_err(|err| format!("failed to spawn `{program}` in PTY: {err}"))?;
    let killer = child.killer();

    let nz_rows = NonZeroU16::new(cfg.rows).ok_or_else(|| "rows must be at least 1".to_owned())?;
    let nz_cols = NonZeroU16::new(cfg.cols).ok_or_else(|| "cols must be at least 1".to_owned())?;

    let state = Arc::new(Mutex::new(SharedState {
        parser: Parser::new(nz_rows, nz_cols, 0),
        last_change: Instant::now(),
        exited: false,
    }));
    let shutdown = Arc::new(AtomicBool::new(false));
    spawn_reader_thread(&reader, Arc::clone(&state));
    spawn_waiter_thread(child, Arc::clone(&state));

    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|err| format!("failed to bind local TCP listener: {err}"))?;
    let port = listener
        .local_addr()
        .map_err(|err| format!("failed to inspect listener address: {err}"))?
        .port();

    let meta_path = session_path(&cfg.session);
    write_session(
        &meta_path,
        &SessionFile {
            port,
            pid: std::process::id(),
        },
    )?;

    serve_requests(&listener, &mut master, &state, &shutdown);

    let _kill_res = killer.kill();
    let _remove_res = fs::remove_file(&meta_path);
    Ok(())
}

fn build_child_command(
    program: &str,
    args: &[String],
    env_file: Option<&Path>,
    cwd: Option<&Path>,
) -> Result<Command, String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    if let Some(path) = env_file {
        let iter = dotenvy::from_path_iter(path)
            .map_err(|err| format!("failed to load env file `{}`: {err}", path.display()))?;
        for item in iter {
            let (key, val) = item
                .map_err(|err| format!("invalid entry in env file `{}`: {err}", path.display()))?;
            cmd.env(key, val);
        }
    }
    Ok(cmd)
}

fn spawn_reader_thread(reader: &Master, state: Arc<Mutex<SharedState>>) {
    let Ok(mut cloned) = reader.try_clone() else {
        return;
    };
    thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match cloned.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if let Ok(mut guard) = state.lock() {
                        guard.parser.process(&buf[..n]);
                        guard.last_change = Instant::now();
                    }
                }
            }
        }
    });
}

fn spawn_waiter_thread(mut child: lipan_pty::Child, state: Arc<Mutex<SharedState>>) {
    thread::spawn(move || {
        let _wait = child.wait();
        if let Ok(mut guard) = state.lock() {
            guard.exited = true;
            guard.last_change = Instant::now();
        }
    });
}

fn serve_requests(
    listener: &TcpListener,
    master: &mut Master,
    state: &Arc<Mutex<SharedState>>,
    shutdown: &Arc<AtomicBool>,
) {
    for incoming in listener.incoming() {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = incoming else {
            continue;
        };
        handle_connection(stream, master, state, shutdown);
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
    }
}

fn handle_connection(
    stream: TcpStream,
    master: &mut Master,
    state: &Arc<Mutex<SharedState>>,
    shutdown: &Arc<AtomicBool>,
) {
    let Ok(writer_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let response = match reader.read_line(&mut line) {
        Ok(0) => return,
        Ok(_) => match serde_json::from_str::<Request>(&line) {
            Ok(req) => dispatch_request(req, master, state, shutdown),
            Err(err) => Response::err(format!("invalid request JSON: {err}")),
        },
        Err(err) => Response::err(format!("failed to read request: {err}")),
    };
    write_response(writer_stream, &response);
}

fn write_response(mut stream: TcpStream, response: &Response) {
    if let Ok(mut json) = serde_json::to_string(response) {
        json.push('\n');
        let _write = stream.write_all(json.as_bytes());
        let _flush = stream.flush();
    }
}

fn dispatch_request(
    request: Request,
    master: &mut Master,
    state: &Arc<Mutex<SharedState>>,
    shutdown: &Arc<AtomicBool>,
) -> Response {
    match request {
        Request::Ping => handle_ping(state),
        Request::Write { bytes } => handle_write(master, &bytes),
        Request::Resize { cols, rows } => handle_resize(master, state, cols, rows),
        Request::Wait {
            text,
            stable_ms,
            timeout_ms,
        } => handle_wait(state, text.as_deref(), stable_ms, timeout_ms),
        Request::Snapshot {
            bg,
            include_contrast,
        } => handle_snapshot(state, bg, include_contrast),
        Request::Screenshot { out, bg } => handle_screenshot(state, &out, bg),
        Request::Stop => {
            shutdown.store(true, Ordering::SeqCst);
            Response::ok()
        }
    }
}

fn handle_ping(state: &Arc<Mutex<SharedState>>) -> Response {
    let Ok(guard) = state.lock() else {
        return Response::err("daemon state mutex poisoned");
    };
    let (rows, cols) = guard.parser.screen().size();
    let mut resp = Response::ok();
    resp.cols = Some(cols.get());
    resp.rows = Some(rows.get());
    resp.exited = Some(guard.exited);
    resp
}

fn handle_write(master: &mut Master, bytes: &[u8]) -> Response {
    match master.write_all(bytes).and_then(|()| master.flush()) {
        Ok(()) => Response::ok(),
        Err(err) => Response::err(format!("PTY write failed: {err}")),
    }
}

fn handle_resize(
    master: &Master,
    state: &Arc<Mutex<SharedState>>,
    cols: u16,
    rows: u16,
) -> Response {
    let Some(nz_rows) = NonZeroU16::new(rows) else {
        return Response::err("rows must be at least 1");
    };
    let Some(nz_cols) = NonZeroU16::new(cols) else {
        return Response::err("cols must be at least 1");
    };
    if let Err(err) = master.resize(PtySize::new(cols, rows)) {
        return Response::err(format!("PTY resize failed: {err}"));
    }
    let Ok(mut guard) = state.lock() else {
        return Response::err("daemon state mutex poisoned");
    };
    guard.parser.screen_mut().set_size(nz_rows, nz_cols);
    guard.last_change = Instant::now();
    let mut resp = Response::ok();
    resp.cols = Some(cols);
    resp.rows = Some(rows);
    resp
}

fn handle_wait(
    state: &Arc<Mutex<SharedState>>,
    needle: Option<&str>,
    stable_ms: u64,
    timeout_ms: u64,
) -> Response {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let stable_dur = Duration::from_millis(stable_ms);

    loop {
        if let Ok(guard) = state.lock() {
            let text_ok = needle.is_none_or(|n| guard.parser.screen().contents().contains(n));
            let quiet_ok = guard.last_change.elapsed() >= stable_dur;
            if text_ok && quiet_ok {
                let mut resp = Response::ok();
                resp.exited = Some(guard.exited);
                return resp;
            }
        }
        if Instant::now() >= deadline {
            return Response::err(needle.map_or_else(
                || format!("timed out after {timeout_ms}ms waiting for screen stability"),
                |n| format!("timed out after {timeout_ms}ms waiting for `{n}`"),
            ));
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn handle_snapshot(
    state: &Arc<Mutex<SharedState>>,
    bg: ThemeBg,
    include_contrast: bool,
) -> Response {
    let Ok(guard) = state.lock() else {
        return Response::err("daemon state mutex poisoned");
    };
    let screen = guard.parser.screen();
    let (rows, cols) = screen.size();
    let mut resp = Response::ok();
    resp.cols = Some(cols.get());
    resp.rows = Some(rows.get());
    resp.text = Some(screen.contents());
    resp.cursor = Some(screen.cursor_position());
    resp.exited = Some(guard.exited);
    if include_contrast {
        resp.contrast = Some(analyze_screen_contrast(screen, bg));
    }
    resp
}

fn handle_screenshot(state: &Arc<Mutex<SharedState>>, out: &Path, bg: ThemeBg) -> Response {
    let Ok(guard) = state.lock() else {
        return Response::err("daemon state mutex poisoned");
    };
    match render_screen_png(guard.parser.screen(), bg, out) {
        Ok(()) => {
            let mut resp = Response::ok();
            resp.screenshot = Some(out.to_path_buf());
            resp
        }
        Err(err) => Response::err(err),
    }
}
