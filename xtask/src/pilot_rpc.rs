//! Generic JSON-line-over-TCP RPC and session-file helpers for pilot daemons.

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    path::Path,
    time::Duration,
};

use serde::{Serialize, de::DeserializeOwned};

/// Sanitize a session identifier by mapping any character outside `[A-Za-z0-9_-]` to `_`.
pub(crate) fn sanitize_session_name(session: &str) -> String {
    session
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Serialize `value` as pretty JSON and write it to `path`.
pub(crate) fn write_json_file<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let json = serde_json::to_string_pretty(value)
        .map_err(|err| format!("failed to serialize session metadata: {err}"))?;
    fs::write(path, json)
        .map_err(|err| format!("failed to write session file `{}`: {err}", path.display()))
}

/// Read and deserialize a JSON session file from `path`.
pub(crate) fn read_json_file<T: DeserializeOwned>(
    path: &Path,
    daemon_name: &str,
    missing_hint: &str,
) -> Result<T, String> {
    let raw = fs::read_to_string(path).map_err(|err| {
        format!(
            "no active {daemon_name} session at `{}` ({err}); {missing_hint}",
            path.display()
        )
    })?;
    serde_json::from_str(&raw)
        .map_err(|err| format!("corrupted session file `{}`: {err}", path.display()))
}

/// Send a single JSON-line request to `127.0.0.1:<port>` and deserialize one JSON-line response.
pub(crate) fn send_json_line<Req: Serialize, Resp: DeserializeOwned>(
    port: u16,
    request: &Req,
    timeout: Duration,
    daemon_name: &str,
) -> Result<Resp, String> {
    let addr = format!("127.0.0.1:{port}");
    let mut stream = TcpStream::connect(&addr)
        .map_err(|err| format!("failed to connect to {daemon_name} daemon on {addr}: {err}"))?;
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
        return Err(format!(
            "{daemon_name} daemon closed the connection unexpectedly"
        ));
    }
    serde_json::from_str(&line).map_err(|err| format!("invalid daemon response JSON: {err}"))
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
        thread,
        time::Duration,
    };

    use serde::{Deserialize, Serialize};

    use super::{read_json_file, sanitize_session_name, send_json_line, write_json_file};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    #[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
    struct SamplePayload {
        name: String,
        port: u16,
    }

    fn unique_temp_path(label: &str) -> PathBuf {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "kerm-pilot-rpc-test-{}-{}-{label}.json",
            std::process::id(),
            seq
        ))
    }

    #[test]
    fn sanitize_session_name_maps_non_identifier_chars() {
        assert_eq!(sanitize_session_name("dev_session-1"), "dev_session-1");
        assert_eq!(sanitize_session_name("my session!"), "my_session_");
        assert_eq!(sanitize_session_name("../a/b\\c:d"), "___a_b_c_d");
        assert_eq!(sanitize_session_name(""), "");
    }

    #[test]
    fn write_and_read_json_file_round_trip() -> Result<(), Box<dyn std::error::Error>> {
        let path = unique_temp_path("round-trip");
        let expected = SamplePayload {
            name: "alpha".to_owned(),
            port: 4321,
        };
        write_json_file(&path, &expected)?;
        let actual: SamplePayload = read_json_file(&path, "tui-pilot", "run start first")?;
        fs::remove_file(&path)?;
        assert_eq!(actual, expected);
        Ok(())
    }

    #[test]
    fn read_json_file_reports_missing_and_corrupted() -> Result<(), Box<dyn std::error::Error>> {
        let missing = unique_temp_path("missing");
        let err = read_json_file::<SamplePayload>(&missing, "tui-pilot", "run `tui-pilot start`")
            .err()
            .ok_or("expected missing-file error")?;
        assert!(err.contains("no active tui-pilot session"));
        assert!(err.contains("run `tui-pilot start`"));

        let corrupt = unique_temp_path("corrupt");
        fs::write(&corrupt, "{not valid json")?;
        let corrupt_err = read_json_file::<SamplePayload>(&corrupt, "tui-pilot", "hint")
            .err()
            .ok_or("expected corrupted-json error")?;
        fs::remove_file(&corrupt)?;
        assert!(corrupt_err.contains("corrupted session file"));
        Ok(())
    }

    #[test]
    fn send_json_line_round_trip() -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let server = thread::spawn(move || -> Result<(), String> {
            let (stream, _) = listener.accept().map_err(|err| err.to_string())?;
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).map_err(|err| err.to_string())?;
            let req: SamplePayload = serde_json::from_str(&line).map_err(|err| err.to_string())?;
            let resp = SamplePayload {
                name: format!("ack:{}", req.name),
                port: req.port,
            };
            let mut writer = reader.into_inner();
            let mut out = serde_json::to_string(&resp).map_err(|err| err.to_string())?;
            out.push('\n');
            writer
                .write_all(out.as_bytes())
                .map_err(|err| err.to_string())?;
            writer.flush().map_err(|err| err.to_string())
        });

        let req = SamplePayload {
            name: "ping".to_owned(),
            port,
        };
        let resp: SamplePayload = send_json_line(port, &req, Duration::from_secs(2), "test-pilot")?;
        assert_eq!(
            resp,
            SamplePayload {
                name: "ack:ping".to_owned(),
                port,
            }
        );
        let server_res = server.join().map_err(|_| "server thread panicked")?;
        server_res?;
        Ok(())
    }

    #[test]
    fn send_json_line_unexpected_eof() -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let server = thread::spawn(move || -> Result<(), String> {
            let (stream, _) = listener.accept().map_err(|err| err.to_string())?;
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).map_err(|err| err.to_string())?;
            Ok(())
        });

        let req = SamplePayload {
            name: "eof".to_owned(),
            port,
        };
        let err =
            send_json_line::<_, SamplePayload>(port, &req, Duration::from_secs(2), "test-pilot")
                .err()
                .ok_or("expected unexpected EOF error")?;
        assert!(
            err.contains("test-pilot daemon closed the connection unexpectedly"),
            "unexpected error: {err}"
        );
        let server_res = server.join().map_err(|_| "server thread panicked")?;
        server_res?;
        Ok(())
    }

    #[test]
    fn send_json_line_invalid_json_response() -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let server = thread::spawn(move || -> Result<(), String> {
            let (stream, _) = listener.accept().map_err(|err| err.to_string())?;
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).map_err(|err| err.to_string())?;
            let mut writer = reader.into_inner();
            writer
                .write_all(b"not-json\n")
                .map_err(|err| err.to_string())?;
            writer.flush().map_err(|err| err.to_string())
        });

        let req = SamplePayload {
            name: "bad-json".to_owned(),
            port,
        };
        let err =
            send_json_line::<_, SamplePayload>(port, &req, Duration::from_secs(2), "test-pilot")
                .err()
                .ok_or("expected invalid JSON error")?;
        assert!(
            err.contains("invalid daemon response JSON"),
            "unexpected error: {err}"
        );
        let server_res = server.join().map_err(|_| "server thread panicked")?;
        server_res?;
        Ok(())
    }
}
