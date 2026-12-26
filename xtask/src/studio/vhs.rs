//! VHS process launching, validation, and output collection.

use std::{
    path::Path,
    process::{Command, Stdio},
    thread::JoinHandle,
};

use super::{
    plan::{StudioPaths, collect_validation_tapes, relative_tape_arg},
    process::{ChildGuard, TempDirGuard, assert_tools_available, spawn_string_drain},
};

pub(crate) const SCRUB_ENV_KEYS: [&str; 9] = [
    "KERM_API_TOKEN",
    "KERM_CHAT_API_TOKEN",
    "KERM_MEET_API_TOKEN",
    "IK_API_TOKEN",
    "IK_AGENT_API_TOKEN",
    "KERM_MEET_JWT",
    "NO_COLOR",
    "NO_MOTION",
    "REDUCED_MOTION",
];

pub(crate) struct VhsJob {
    guard: ChildGuard,
    rel_tape: String,
    stdout: JoinHandle<String>,
    stderr: JoinHandle<String>,
    _config_dir: TempDirGuard,
}

pub(crate) fn run_validate(repo_root: &Path) -> Result<(), String> {
    let tools = assert_tools_available(&["vhs"])?;
    let vhs_path = tools
        .get("vhs")
        .ok_or_else(|| String::from("resolved tool map missing `vhs`"))?;

    let paths = StudioPaths::from_repo_root(repo_root);
    let tapes = collect_validation_tapes(&paths)?;
    let mut failures = Vec::new();

    for tape in &tapes {
        let rel_tape = relative_tape_arg(repo_root, tape)?;
        let output = Command::new(vhs_path)
            .args(["validate", &rel_tape])
            .current_dir(repo_root)
            .output()
            .map_err(|err| format!("failed to run `vhs validate {rel_tape}`: {err}"))?;

        if output.status.success() {
            println!("  ok   {rel_tape}");
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            let detail = if stderr.is_empty() { stdout } else { stderr };
            failures.push(format!("{rel_tape}: {detail}"));
        }
    }

    if failures.is_empty() {
        println!("Validated {} studio tape(s).", tapes.len());
        Ok(())
    } else {
        Err(format!(
            "studio tape validation failed:\n  {}",
            failures.join("\n  ")
        ))
    }
}

pub(crate) fn spawn_vhs(
    vhs_path: &Path,
    repo_root: &Path,
    rel_tape: &str,
    env_overrides: &[(&str, String)],
    config_dir: TempDirGuard,
) -> Result<VhsJob, String> {
    let mut cmd = Command::new(vhs_path);
    cmd.arg(rel_tape)
        .current_dir(repo_root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    for key in SCRUB_ENV_KEYS {
        cmd.env_remove(key);
    }
    for (key, value) in env_overrides {
        cmd.env(key, value);
    }

    let mut child = cmd
        .spawn()
        .map_err(|err| format!("failed to launch vhs for `{rel_tape}`: {err}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("failed to capture vhs stdout for `{rel_tape}`"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| format!("failed to capture vhs stderr for `{rel_tape}`"))?;

    Ok(VhsJob {
        guard: ChildGuard::new(child, format!("vhs ({rel_tape})")),
        rel_tape: rel_tape.to_owned(),
        stdout: spawn_string_drain(stdout, format!("vhs ({rel_tape}) stdout")),
        stderr: spawn_string_drain(stderr, format!("vhs ({rel_tape}) stderr")),
        _config_dir: config_dir,
    })
}

fn join_output(handle: JoinHandle<String>, label: &str) -> String {
    handle.join().unwrap_or_else(|_| {
        eprintln!("warning: output reader thread panicked for `{label}`");
        String::new()
    })
}

pub(crate) fn finish_vhs_jobs(jobs: Vec<VhsJob>) -> Result<(), String> {
    let mut failures = Vec::new();
    for mut job in jobs {
        let status = job.guard.wait()?;
        let stdout = join_output(job.stdout, &job.rel_tape);
        let stderr = join_output(job.stderr, &job.rel_tape);

        if !stdout.trim().is_empty() {
            println!("{}", stdout.trim_end());
        }
        if !status.success() {
            failures.push(format!(
                "vhs exited with status {status} for `{}`: {}",
                job.rel_tape,
                stderr.trim()
            ));
        } else if !stderr.trim().is_empty() {
            eprintln!("{}", stderr.trim_end());
        }
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}
