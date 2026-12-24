//! Recording orchestration for `cargo xtask studio` (`docs`, `showcase`, `all`).

use std::{
    env::consts::EXE_SUFFIX,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use super::{
    RecordOptions, RecordTarget,
    plan::{
        JobKind, PlanRequirements, RecordingJob, StudioPaths, relative_tape_arg, resolve_plan,
        summarize_plan,
    },
    process::{MockServer, TempDirGuard, assert_tools_available, start_mock_server},
    vhs::{finish_vhs_jobs, spawn_vhs},
};

struct ResolvedBinaries {
    chat: PathBuf,
    chat_mock: PathBuf,
    meet: PathBuf,
    meet_mock: PathBuf,
}

const CHAT_MOCK_KEYS: [&str; 3] = ["KERM_CHAT_API_URL", "KERM_CHAT_WS_URL", "KERM_API_TOKEN"];
const MEET_MOCK_KEYS: [&str; 1] = ["KERM_MEET_WS_URL"];

struct RunContext<'a> {
    vhs_path: &'a Path,
    paths: &'a StudioPaths,
    bins: &'a ResolvedBinaries,
    keep_config: bool,
}

pub(crate) fn run_record(
    repo_root: &Path,
    target: RecordTarget,
    options: &RecordOptions,
) -> Result<(), String> {
    let tools = assert_tools_available(&["vhs", "ttyd", "ffmpeg"])?;
    let vhs_path = tools
        .get("vhs")
        .ok_or_else(|| String::from("resolved tool map missing `vhs`"))?;

    let paths = StudioPaths::from_repo_root(repo_root);
    let plan = resolve_plan(&paths, target, options.tape.as_deref())?;
    let reqs = summarize_plan(&plan);

    prepare_output_dirs(&paths, reqs)?;
    if !options.skip_build {
        build_required_binaries(repo_root, reqs)?;
    }

    let cargo_target_dir = std::env::var_os("CARGO_TARGET_DIR");
    let bins = resolve_binaries(repo_root, cargo_target_dir.as_deref());
    verify_required_binaries(&bins, reqs)?;

    let ctx = RunContext {
        vhs_path,
        paths: &paths,
        bins: &bins,
        keep_config: options.keep_config,
    };
    for job in &plan {
        run_job(&ctx, job)?;
    }

    println!("\n==> Done!");
    print_output_summary(&paths, reqs)
}

fn ensure_dir(dir: &Path, label: &str) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|err| format!("failed to create {label} `{}`: {err}", dir.display()))
}

fn prepare_output_dirs(paths: &StudioPaths, reqs: PlanRequirements) -> Result<(), String> {
    if reqs.has_docs_tapes() {
        ensure_dir(&paths.out_dir, "docs output dir")?;
    }
    if reqs.has_showcase_tapes() {
        ensure_dir(&paths.captures_dir, "showcase captures dir")?;
    }
    Ok(())
}

fn build_required_binaries(repo_root: &Path, reqs: PlanRequirements) -> Result<(), String> {
    let mut args = vec!["build"];
    if reqs.needs_chat() {
        args.extend(["-p", "kerm-chat", "-p", "kerm-chat-mock"]);
    }
    if reqs.needs_meet() {
        args.extend(["-p", "kerm-meet", "-p", "kerm-meet-mock"]);
    }

    println!("==> Running cargo {}...", args.join(" "));
    let status = Command::new(env!("CARGO"))
        .args(&args)
        .current_dir(repo_root)
        .status()
        .map_err(|err| format!("failed to invoke cargo build: {err}"))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("cargo build failed with status {status}"))
    }
}

fn run_job(ctx: &RunContext<'_>, job: &RecordingJob) -> Result<(), String> {
    match job.kind {
        JobKind::ChatDocs | JobKind::ChatShowcase => run_chat_job(ctx, job),
        JobKind::MeetSplit | JobKind::MeetSingle => run_meet_job(ctx, job),
    }
}

fn mock_env_value<'a>(server: &'a MockServer, key: &str, label: &str) -> Result<&'a str, String> {
    server
        .env
        .get(key)
        .map(String::as_str)
        .ok_or_else(|| format!("`{label}` did not emit expected key `{key}`"))
}

fn build_chat_env(
    ctx: &RunContext<'_>,
    chat_server: &MockServer,
    chat_config_dir: &Path,
) -> Result<Vec<(&'static str, String)>, String> {
    let api_url = mock_env_value(chat_server, "KERM_CHAT_API_URL", "kerm-chat-mock")?;
    let ws_url = mock_env_value(chat_server, "KERM_CHAT_WS_URL", "kerm-chat-mock")?;
    let api_token = mock_env_value(chat_server, "KERM_API_TOKEN", "kerm-chat-mock")?;

    println!("    Chat API: {api_url} | WS: {ws_url}");
    Ok(vec![
        ("KERM_CHAT_API_URL", api_url.to_owned()),
        ("KERM_CHAT_WS_URL", ws_url.to_owned()),
        ("KERM_API_TOKEN", api_token.to_owned()),
        (
            "KERM_CHAT_CONFIG_DIR",
            chat_config_dir.to_string_lossy().into_owned(),
        ),
        (
            "KERM_CHAT_BIN",
            ctx.bins.chat.to_string_lossy().into_owned(),
        ),
    ])
}

fn build_meet_env(
    ctx: &RunContext<'_>,
    meet_ws: &str,
    config_dir: &Path,
) -> [(&'static str, String); 4] {
    [
        ("KERM_MEET_WS_URL", meet_ws.to_owned()),
        (
            "KERM_MEET_CONFIG_DIR",
            config_dir.to_string_lossy().into_owned(),
        ),
        (
            "KERM_MEET_MOCK_VIDEO_DIR",
            ctx.paths.portraits_dir.to_string_lossy().into_owned(),
        ),
        (
            "KERM_MEET_BIN",
            ctx.bins.meet.to_string_lossy().into_owned(),
        ),
    ]
}

fn run_chat_job(ctx: &RunContext<'_>, job: &RecordingJob) -> Result<(), String> {
    let tape_path = job
        .files
        .first()
        .ok_or_else(|| String::from("chat recording job has no tape file"))?;
    let rel_tape = relative_tape_arg(&ctx.paths.repo_root, tape_path)?;
    println!("\n==> Recording {rel_tape}...");

    let config_dir = TempDirGuard::create("kerm-chat-mock", ctx.keep_config)?;
    let chat_server =
        start_mock_server(&ctx.bins.chat_mock, "kerm-chat-mock", &CHAT_MOCK_KEYS, &[])?;
    let mut env_overrides = build_chat_env(ctx, &chat_server, config_dir.path())?;

    let _meet_server = if job.kind == JobKind::ChatShowcase {
        let config_file = config_dir.path().join("config.toml");
        fs::write(&config_file, "[ui]\nlang = \"en\"\n")
            .map_err(|err| format!("failed to seed `{}`: {err}", config_file.display()))?;

        let server = start_mock_server(
            &ctx.bins.meet_mock,
            "kerm-meet-mock",
            &MEET_MOCK_KEYS,
            &["--no-seed-peers"],
        )?;
        let meet_ws = mock_env_value(&server, "KERM_MEET_WS_URL", "kerm-meet-mock")?;
        println!("    Meet WS:  {meet_ws}");

        env_overrides.extend(build_meet_env(ctx, meet_ws, config_dir.path()));
        Some(server)
    } else {
        None
    };

    let vhs_job = spawn_vhs(
        ctx.vhs_path,
        &ctx.paths.repo_root,
        &rel_tape,
        &env_overrides,
        config_dir,
    )?;
    finish_vhs_jobs(vec![vhs_job])
}

fn run_meet_job(ctx: &RunContext<'_>, job: &RecordingJob) -> Result<(), String> {
    let mut rel_tapes = Vec::with_capacity(job.files.len());
    for file in &job.files {
        rel_tapes.push(relative_tape_arg(&ctx.paths.repo_root, file)?);
    }
    println!("\n==> Recording concurrently: {}...", rel_tapes.join(" + "));

    let meet_server = start_mock_server(
        &ctx.bins.meet_mock,
        "kerm-meet-mock",
        &MEET_MOCK_KEYS,
        &["--no-seed-peers"],
    )?;
    let meet_ws = mock_env_value(&meet_server, "KERM_MEET_WS_URL", "kerm-meet-mock")?;
    println!("    Shared Meet WS: {meet_ws}");

    let mut vhs_jobs = Vec::with_capacity(rel_tapes.len());
    for rel_tape in &rel_tapes {
        let config_dir = TempDirGuard::create("kerm-meet-mock", ctx.keep_config)?;
        let env_overrides = build_meet_env(ctx, meet_ws, config_dir.path());
        let vhs_job = spawn_vhs(
            ctx.vhs_path,
            &ctx.paths.repo_root,
            rel_tape,
            &env_overrides,
            config_dir,
        )?;
        vhs_jobs.push(vhs_job);
    }

    finish_vhs_jobs(vhs_jobs)
}

fn print_dir_listing(header: &str, dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Ok(());
    }
    let mut files = Vec::new();
    let entries =
        fs::read_dir(dir).map_err(|err| format!("failed to read `{}`: {err}", dir.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|err| format!("failed to read entry in `{}`: {err}", dir.display()))?;
        let meta = entry
            .metadata()
            .map_err(|err| format!("failed to stat `{}`: {err}", entry.path().display()))?;
        if meta.is_file() {
            files.push((entry.file_name().to_string_lossy().into_owned(), meta.len()));
        }
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));

    println!("    {header}:");
    for (name, bytes) in files {
        let whole_kib = bytes / 1024;
        let tenths_kib = (bytes % 1024) * 10 / 1024;
        println!("      {name:<28} {whole_kib:>6}.{tenths_kib} KiB");
    }
    Ok(())
}

fn print_output_summary(paths: &StudioPaths, reqs: PlanRequirements) -> Result<(), String> {
    if reqs.has_docs_tapes() {
        print_dir_listing("Docs assets in studio/out/", &paths.out_dir)?;
    }
    if reqs.has_showcase_tapes() {
        print_dir_listing(
            "Video captures in studio/remotion/public/captures/",
            &paths.captures_dir,
        )?;
    }
    Ok(())
}

pub(crate) fn resolve_target_dir(repo_root: &Path, cargo_target_dir: Option<&OsStr>) -> PathBuf {
    cargo_target_dir.filter(|val| !val.is_empty()).map_or_else(
        || repo_root.join("target"),
        |dir| {
            let path = PathBuf::from(dir);
            if path.is_absolute() {
                path
            } else {
                repo_root.join(path)
            }
        },
    )
}

fn resolve_binaries(repo_root: &Path, cargo_target_dir: Option<&OsStr>) -> ResolvedBinaries {
    let debug_dir = resolve_target_dir(repo_root, cargo_target_dir).join("debug");
    ResolvedBinaries {
        chat: debug_dir.join(format!("kerm-chat{EXE_SUFFIX}")),
        chat_mock: debug_dir.join(format!("kerm-chat-mock{EXE_SUFFIX}")),
        meet: debug_dir.join(format!("kerm-meet{EXE_SUFFIX}")),
        meet_mock: debug_dir.join(format!("kerm-meet-mock{EXE_SUFFIX}")),
    }
}

fn verify_required_binaries(bins: &ResolvedBinaries, reqs: PlanRequirements) -> Result<(), String> {
    let mut required = Vec::new();
    if reqs.needs_chat() {
        required.push(&bins.chat);
        required.push(&bins.chat_mock);
    }
    if reqs.needs_meet() {
        required.push(&bins.meet);
        required.push(&bins.meet_mock);
    }

    for bin in required {
        if !bin.is_file() {
            return Err(format!(
                "expected binary not found at `{}`. Re-run without `--skip-build`.",
                bin.display()
            ));
        }
    }

    Ok(())
}
