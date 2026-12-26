use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
};

use super::{
    RecordOptions, RecordTarget, StudioCommand, parse_args,
    plan::{
        JobKind, StudioPaths, classify_single_tape, collect_validation_tapes, relative_tape_arg,
        resolve_plan, same_directory, summarize_plan,
    },
    process::{TempDirGuard, parse_endpoint_line, read_expected_endpoints},
    runner::resolve_target_dir,
    vhs::SCRUB_ENV_KEYS,
};

fn create_fake_studio_tree() -> Result<TempDirGuard, String> {
    let root = TempDirGuard::create("kerm-studio-test", false)?;
    let tapes = root.path().join("studio").join("tapes");
    let chat = tapes.join("chat");
    let showcase = tapes.join("showcase");

    fs::create_dir_all(&chat).map_err(|err| err.to_string())?;
    fs::create_dir_all(&showcase).map_err(|err| err.to_string())?;

    for file in [
        tapes.join("_base.tape"),
        tapes.join("_remotion.tape"),
        tapes.join("_remotion-split.tape"),
        chat.join("01-navigation.tape"),
        chat.join("02-threads.tape"),
        chat.join("helper.tape"),
        showcase.join("chat.tape"),
        showcase.join("meet-alex.tape"),
        showcase.join("meet-alice.tape"),
    ] {
        fs::write(&file, "# test tape\n").map_err(|err| err.to_string())?;
    }

    Ok(root)
}

#[test]
fn parses_cli_subcommands_and_flags() -> Result<(), String> {
    assert_eq!(parse_args(&["validate"])?, StudioCommand::Validate);
    assert_eq!(parse_args(&["--help"])?, StudioCommand::Help);
    assert_eq!(parse_args(&["-h"])?, StudioCommand::Help);
    assert_eq!(parse_args(&["help"])?, StudioCommand::Help);
    assert_eq!(parse_args(&["docs", "--help"])?, StudioCommand::Help);

    assert_eq!(
        parse_args(&["docs", "--tape", "01-navigation", "--skip-build"])?,
        StudioCommand::Record {
            target: RecordTarget::Docs,
            options: RecordOptions {
                tape: Some("01-navigation".to_owned()),
                skip_build: true,
                keep_config: false,
            },
        }
    );

    assert_eq!(
        parse_args(&["showcase", "--tape=meet-split", "--keep-config"])?,
        StudioCommand::Record {
            target: RecordTarget::Showcase,
            options: RecordOptions {
                tape: Some("meet-split".to_owned()),
                skip_build: false,
                keep_config: true,
            },
        }
    );

    assert_eq!(
        parse_args(&["all", "--skip-build", "--keep-config"])?,
        StudioCommand::Record {
            target: RecordTarget::All,
            options: RecordOptions {
                tape: None,
                skip_build: true,
                keep_config: true,
            },
        }
    );

    Ok(())
}

#[test]
fn rejects_invalid_cli_arguments() {
    assert!(parse_args(&[]).is_err());
    assert!(parse_args(&["unknown"]).is_err());
    assert!(parse_args(&["validate", "--skip-build"]).is_err());
    assert!(parse_args(&["docs", "--unknown-flag"]).is_err());
    assert!(parse_args(&["docs", "--tape"]).is_err());
    assert!(parse_args(&["docs", "--tape", "--skip-build"]).is_err());
    assert!(parse_args(&["docs", "--tape="]).is_err());
}

#[test]
fn resolves_target_plans_for_docs_showcase_and_all() -> Result<(), String> {
    let root = create_fake_studio_tree()?;
    let paths = StudioPaths::from_repo_root(root.path());

    let docs = resolve_plan(&paths, RecordTarget::Docs, None)?;
    assert_eq!(docs.len(), 2);
    assert!(docs.iter().all(|job| job.kind == JobKind::ChatDocs));
    let docs_reqs = summarize_plan(&docs);
    assert!(docs_reqs.needs_chat());
    assert!(!docs_reqs.needs_meet());
    assert!(docs_reqs.has_docs_tapes());
    assert!(!docs_reqs.has_showcase_tapes());

    let showcase = resolve_plan(&paths, RecordTarget::Showcase, None)?;
    assert_eq!(showcase.len(), 2);
    assert_eq!(showcase[0].kind, JobKind::ChatShowcase);
    assert_eq!(showcase[1].kind, JobKind::MeetSplit);
    assert_eq!(showcase[1].files.len(), 2);
    let showcase_reqs = summarize_plan(&showcase);
    assert!(showcase_reqs.needs_chat());
    assert!(showcase_reqs.needs_meet());
    assert!(!showcase_reqs.has_docs_tapes());
    assert!(showcase_reqs.has_showcase_tapes());

    let all = resolve_plan(&paths, RecordTarget::All, None)?;
    assert_eq!(all.len(), 4);
    Ok(())
}

#[test]
fn resolves_filtered_tapes_by_name_alias_and_repo_relative_path() -> Result<(), String> {
    let root = create_fake_studio_tree()?;
    let paths = StudioPaths::from_repo_root(root.path());

    let nav = resolve_plan(&paths, RecordTarget::Docs, Some("01-navigation"))?;
    assert_eq!(nav.len(), 1);
    assert_eq!(nav[0].kind, JobKind::ChatDocs);
    assert_eq!(
        nav[0].files[0].file_name(),
        Some(OsStr::new("01-navigation.tape"))
    );

    let split = resolve_plan(&paths, RecordTarget::Showcase, Some("meet-split"))?;
    assert_eq!(split.len(), 1);
    assert_eq!(split[0].kind, JobKind::MeetSplit);
    assert_eq!(split[0].files.len(), 2);

    let meet_alias = resolve_plan(&paths, RecordTarget::Showcase, Some("meet"))?;
    assert_eq!(meet_alias[0].kind, JobKind::MeetSplit);

    let chat_showcase = resolve_plan(&paths, RecordTarget::Showcase, Some("chat"))?;
    assert_eq!(chat_showcase[0].kind, JobKind::ChatShowcase);

    let meet_single = resolve_plan(&paths, RecordTarget::Showcase, Some("meet-alex"))?;
    assert_eq!(meet_single[0].kind, JobKind::MeetSingle);

    let rel = resolve_plan(
        &paths,
        RecordTarget::Docs,
        Some("studio/tapes/chat/02-threads.tape"),
    )?;
    assert_eq!(rel[0].kind, JobKind::ChatDocs);
    assert_eq!(
        relative_tape_arg(root.path(), &rel[0].files[0])?.replace('\\', "/"),
        "studio/tapes/chat/02-threads.tape"
    );

    assert!(resolve_plan(&paths, RecordTarget::Docs, Some("does-not-exist")).is_err());
    Ok(())
}

#[test]
fn collects_validation_tapes_in_deterministic_order() -> Result<(), String> {
    let root = create_fake_studio_tree()?;
    let paths = StudioPaths::from_repo_root(root.path());
    let tapes = collect_validation_tapes(&paths)?;

    let rel_names: Vec<String> = tapes
        .iter()
        .map(|tape| Ok(relative_tape_arg(root.path(), tape)?.replace('\\', "/")))
        .collect::<Result<Vec<_>, String>>()?;

    assert_eq!(
        rel_names,
        vec![
            "studio/tapes/_base.tape",
            "studio/tapes/_remotion.tape",
            "studio/tapes/_remotion-split.tape",
            "studio/tapes/chat/01-navigation.tape",
            "studio/tapes/chat/02-threads.tape",
            "studio/tapes/chat/helper.tape",
            "studio/tapes/showcase/chat.tape",
            "studio/tapes/showcase/meet-alex.tape",
            "studio/tapes/showcase/meet-alice.tape",
        ]
    );
    Ok(())
}

#[test]
fn resolves_target_dir_relative_and_absolute() {
    let repo_root = Path::new("/workspace");
    assert_eq!(
        resolve_target_dir(repo_root, None),
        PathBuf::from("/workspace/target")
    );
    assert_eq!(
        resolve_target_dir(repo_root, Some(OsStr::new("custom-target"))),
        PathBuf::from("/workspace/custom-target")
    );
    let abs = std::env::temp_dir();
    assert_eq!(resolve_target_dir(repo_root, Some(abs.as_os_str())), abs);
}

#[test]
fn parses_mock_server_endpoint_lines_and_handles_missing_keys() -> Result<(), String> {
    let keys = ["KERM_CHAT_API_URL", "KERM_CHAT_WS_URL", "KERM_API_TOKEN"];

    assert_eq!(
        parse_endpoint_line("KERM_CHAT_API_URL=http://127.0.0.1:41234", &keys),
        Some((
            "KERM_CHAT_API_URL".to_owned(),
            "http://127.0.0.1:41234".to_owned()
        ))
    );
    assert_eq!(parse_endpoint_line("INFO starting server", &keys), None);
    assert_eq!(parse_endpoint_line("UNRELATED=value", &keys), None);
    assert_eq!(parse_endpoint_line("KERM_API_TOKEN=   ", &keys), None);

    let (tx, rx) = mpsc::channel();
    for line in [
        "starting kerm-chat-mock...",
        "KERM_CHAT_API_URL=http://127.0.0.1:1001",
        "listening on loopback",
        "KERM_CHAT_WS_URL=ws://127.0.0.1:1002",
        "KERM_API_TOKEN=demo-token",
    ] {
        tx.send(Some(Ok(line.to_owned())))
            .map_err(|err| err.to_string())?;
    }
    let vars = read_expected_endpoints(&rx, &keys, "kerm-chat-mock")?;
    assert_eq!(
        vars.get("KERM_CHAT_API_URL").map(String::as_str),
        Some("http://127.0.0.1:1001")
    );
    assert_eq!(
        vars.get("KERM_API_TOKEN").map(String::as_str),
        Some("demo-token")
    );

    let (tx_missing, rx_missing) = mpsc::channel();
    tx_missing
        .send(Some(Ok(
            "KERM_CHAT_API_URL=http://127.0.0.1:1001".to_owned()
        )))
        .map_err(|err| err.to_string())?;
    tx_missing.send(None).map_err(|err| err.to_string())?;
    assert!(read_expected_endpoints(&rx_missing, &keys, "kerm-chat-mock").is_err());

    Ok(())
}

#[test]
fn temp_dir_guard_cleans_up_unless_keep_config_is_true() -> Result<(), String> {
    let cleaned_path = {
        let guard = TempDirGuard::create("kerm-studio-cleanup", false)?;
        let path = guard.path().to_path_buf();
        assert!(path.is_dir());
        path
    };
    assert!(!cleaned_path.exists());

    let kept_path = {
        let guard = TempDirGuard::create("kerm-studio-keep", true)?;
        let path = guard.path().to_path_buf();
        assert!(path.is_dir());
        path
    };
    assert!(kept_path.is_dir());
    fs::remove_dir_all(&kept_path).map_err(|err| err.to_string())?;
    assert!(!kept_path.exists());

    Ok(())
}

#[test]
fn classifies_bare_filename_tapes_with_empty_parent_as_current_dir() -> Result<(), String> {
    assert!(same_directory(Path::new(""), Path::new(".")));

    let cwd = std::env::current_dir().map_err(|err| err.to_string())?;
    let mut paths = StudioPaths::from_repo_root(&cwd);
    paths.showcase_tapes_dir = cwd;

    assert_eq!(
        classify_single_tape(&paths, Path::new("chat.tape")),
        JobKind::ChatShowcase
    );
    assert_eq!(
        classify_single_tape(&paths, Path::new("meet-alex.tape")),
        JobKind::MeetSingle
    );
    Ok(())
}

#[test]
fn scrub_env_keys_cover_all_host_tokens_and_accessibility_flags() {
    for key in [
        "KERM_API_TOKEN",
        "KERM_CHAT_API_TOKEN",
        "KERM_MEET_API_TOKEN",
        "IK_API_TOKEN",
        "IK_AGENT_API_TOKEN",
        "KERM_MEET_JWT",
        "NO_COLOR",
        "NO_MOTION",
        "REDUCED_MOTION",
    ] {
        assert!(
            SCRUB_ENV_KEYS.contains(&key),
            "missing `{key}` in SCRUB_ENV_KEYS"
        );
    }
}
