use std::{
    io::{Cursor, Write},
    path::Path,
};

use super::{
    InstallOrigin, PendingChangelog, ReleaseInfo, ReleasePayload, UpdateCheckResult, UpdateError,
    UpdateState,
    archive::sha256_hex,
    detect_install_origin_with,
    download::{collect_response_bytes, download_url_bytes_with, next_redirect_url},
    expected_asset_name, extract_binary_from_tar_xz, extract_binary_from_zip,
    github::fetch_latest_release_from_url,
    load_update_state,
    origin::crates2_contains_package,
    parse_latest_release_json, parse_sha256_sum, save_update_state, trim_cargo_dist_release_notes,
    validate_download_url, verify_and_extract_binary, verify_sha256,
    workflow::install_payload_and_stage,
};
use crate::UpdateCheckFrequency;

fn build_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, zip::result::ZipError> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in entries {
            writer.start_file(*name, options)?;
            writer.write_all(data)?;
        }
        writer.finish()?;
    }
    Ok(cursor.into_inner())
}

fn build_tar_xz(entries: &[(&str, &[u8], tar::EntryType)]) -> Result<Vec<u8>, std::io::Error> {
    let mut tar_bytes = Vec::new();
    {
        let mut builder = tar::Builder::new(&mut tar_bytes);
        for (name, data, entry_type) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(*entry_type);
            header.set_mode(0o755);
            if *entry_type == tar::EntryType::Symlink {
                header.set_size(0);
                builder.append_link(&mut header, *name, "/bin/sh")?;
            } else {
                header.set_size(u64::try_from(data.len()).unwrap_or(0));
                builder.append_data(&mut header, *name, &data[..])?;
            }
        }
        builder.finish()?;
    }
    let mut xz_out = Vec::new();
    {
        let mut encoder = lzma_rust2::XzWriter::new(&mut xz_out, lzma_rust2::XzOptions::default())?;
        encoder.write_all(&tar_bytes)?;
        encoder.finish()?;
    }
    Ok(xz_out)
}

#[test]
fn detects_managed_package_and_dev_install_origins() {
    let nix = detect_install_origin_with(
        Path::new("/nix/store/abc123-kerm-chat-0.1.5/bin/kerm-chat"),
        true,
        true,
    );
    assert_eq!(nix, InstallOrigin::Nix);
    assert!(!nix.can_self_update());

    let brew_arm = detect_install_origin_with(
        Path::new("/opt/homebrew/Cellar/kerm/0.1.5/bin/kerm-chat"),
        false,
        false,
    );
    assert_eq!(brew_arm, InstallOrigin::Homebrew);
    assert!(!brew_arm.can_self_update());

    let brew_linux = detect_install_origin_with(
        Path::new("/home/linuxbrew/.linuxbrew/homebrew/bin/kerm-chat"),
        false,
        false,
    );
    assert_eq!(brew_linux, InstallOrigin::Homebrew);

    let dev_win = detect_install_origin_with(
        Path::new(r"C:\Users\dev\kirck\target\debug\kerm-chat.exe"),
        true,
        true,
    );
    assert_eq!(dev_win, InstallOrigin::DevBuild);
    assert!(!dev_win.can_self_update());

    let dev_rel = detect_install_origin_with(
        Path::new("/home/dev/kirck/target/release/kerm-chat"),
        false,
        false,
    );
    assert_eq!(dev_rel, InstallOrigin::DevBuild);
}

#[test]
fn detects_cargo_dist_cargo_install_and_standalone_origins() {
    // cargo-dist often installs into ~/.cargo/bin with a receipt: receipt takes precedence over crates2.json
    let dist_in_cargo_bin =
        detect_install_origin_with(Path::new("/home/user/.cargo/bin/kerm-chat"), true, true);
    assert_eq!(dist_in_cargo_bin, InstallOrigin::CargoDist);
    assert!(dist_in_cargo_bin.can_self_update());

    let cargo_install = detect_install_origin_with(
        Path::new(r"C:\Users\user\.cargo\bin\kerm-chat.exe"),
        false,
        true,
    );
    assert_eq!(cargo_install, InstallOrigin::CargoInstall);
    assert!(!cargo_install.can_self_update());

    let standalone =
        detect_install_origin_with(Path::new("/usr/local/bin/kerm-chat"), false, false);
    assert_eq!(standalone, InstallOrigin::Standalone);
    assert!(standalone.can_self_update());
}

#[test]
fn crates2_json_package_matching() {
    let json = r#"{
        "installs": {
            "kerm-chat 0.1.5 (registry+https://github.com/rust-lang/crates.io-index)": {},
            "ripgrep 14.1.0 (registry+https://github.com/rust-lang/crates.io-index)": {}
        }
    }"#;
    assert!(crates2_contains_package(json, "kerm-chat"));
    assert!(!crates2_contains_package(json, "kerm-meet"));
    assert!(!crates2_contains_package("not valid json", "kerm-chat"));
}

#[test]
fn validates_github_https_download_urls() {
    for valid in [
        "https://api.github.com/repos/skarab42/kerm/releases/latest",
        "https://github.com/skarab42/kerm/releases/download/v0.2.0/kerm-chat-x86_64-pc-windows-msvc.zip",
        "https://objects.githubusercontent.com/github-production-release-asset/123",
        "https://release-assets.githubusercontent.com/asset.tar.xz",
        "https://github-releases.githubusercontent.com/asset.zip",
    ] {
        assert!(validate_download_url(valid).is_ok(), "should allow {valid}");
    }

    for invalid in [
        "http://github.com/skarab42/kerm/releases/download/v0.2.0/a.zip",
        "https://evil.example.com/kerm-chat.zip",
        "https://github.com.evil.example/kerm-chat.zip",
        "https://user:pass@github.com/skarab42/kerm/a.zip",
        "not-a-url",
    ] {
        assert!(
            matches!(
                validate_download_url(invalid),
                Err(UpdateError::InvalidUrl { .. })
            ),
            "should reject {invalid}"
        );
    }
}

const SAMPLE_RELEASE_JSON: &str = r####"{
    "tag_name": "v0.2.0",
    "html_url": "https://github.com/skarab42/kerm/releases/tag/v0.2.0",
    "body": "### Highlights\n- Self-update support",
    "prerelease": false,
    "draft": false,
    "assets": [
        {
            "name": "kerm-chat-x86_64-pc-windows-msvc.zip",
            "browser_download_url": "https://github.com/skarab42/kerm/releases/download/v0.2.0/kerm-chat-x86_64-pc-windows-msvc.zip"
        },
        {
            "name": "kerm-chat-x86_64-pc-windows-msvc.zip.sha256",
            "browser_download_url": "https://github.com/skarab42/kerm/releases/download/v0.2.0/kerm-chat-x86_64-pc-windows-msvc.zip.sha256"
        },
        {
            "name": "kerm-chat-x86_64-unknown-linux-gnu.tar.xz",
            "browser_download_url": "https://github.com/skarab42/kerm/releases/download/v0.2.0/kerm-chat-x86_64-unknown-linux-gnu.tar.xz"
        },
        {
            "name": "sha256.sum",
            "browser_download_url": "https://github.com/skarab42/kerm/releases/download/v0.2.0/sha256.sum"
        }
    ]
}"####;

#[test]
fn parses_latest_release_json_when_update_available() -> Result<(), UpdateError> {
    assert_eq!(
        expected_asset_name("kerm-chat", "x86_64-pc-windows-msvc"),
        "kerm-chat-x86_64-pc-windows-msvc.zip"
    );
    assert_eq!(
        expected_asset_name("kerm-meet", "aarch64-apple-darwin"),
        "kerm-meet-aarch64-apple-darwin.tar.xz"
    );

    // Newer version available on Windows (prefers .sha256 over sha256.sum)
    let available = parse_latest_release_json(
        SAMPLE_RELEASE_JSON,
        "kerm-chat",
        "0.1.5",
        "x86_64-pc-windows-msvc",
    )?;
    let UpdateCheckResult::Available { current, release } = available else {
        return Err(UpdateError::Archive("expected Available".to_owned()));
    };
    assert_eq!(current, "0.1.5");
    assert_eq!(release.version, "0.2.0");
    assert_eq!(release.tag_name, "v0.2.0");
    assert!(release.checksum_url.ends_with(".zip.sha256"));

    // Falls back to sha256.sum on Linux when per-asset .sha256 is absent
    let linux = parse_latest_release_json(
        SAMPLE_RELEASE_JSON,
        "kerm-chat",
        "0.1.5",
        "x86_64-unknown-linux-gnu",
    )?;
    let UpdateCheckResult::Available {
        release: lin_rel, ..
    } = linux
    else {
        return Err(UpdateError::Archive(
            "expected Available for linux".to_owned(),
        ));
    };
    assert!(lin_rel.checksum_url.ends_with("/sha256.sum"));
    Ok(())
}

#[test]
fn parses_latest_release_json_up_to_date_missing_asset_and_prerelease() -> Result<(), UpdateError> {
    assert_eq!(
        parse_latest_release_json(
            SAMPLE_RELEASE_JSON,
            "kerm-chat",
            "0.2.0",
            "x86_64-pc-windows-msvc"
        )?,
        UpdateCheckResult::UpToDate {
            current: "0.2.0".to_owned()
        }
    );

    assert!(matches!(
        parse_latest_release_json(
            SAMPLE_RELEASE_JSON,
            "kerm-meet",
            "0.1.5",
            "x86_64-pc-windows-msvc"
        ),
        Err(UpdateError::AssetNotFound { .. })
    ));

    let pre_payload = r#"{
        "tag_name": "v0.3.0-rc.1",
        "html_url": "https://github.com/skarab42/kerm/releases/tag/v0.3.0-rc.1",
        "body": "RC",
        "prerelease": true,
        "draft": false,
        "assets": []
    }"#;
    assert_eq!(
        parse_latest_release_json(pre_payload, "kerm-chat", "0.2.0", "x86_64-pc-windows-msvc")?,
        UpdateCheckResult::UpToDate {
            current: "0.2.0".to_owned()
        }
    );
    Ok(())
}

#[test]
fn parses_and_verifies_sha256_checksums() -> Result<(), UpdateError> {
    let data = b"hello kerm binary payload";
    let digest = sha256_hex(data);

    let single_named = format!("{digest}  kerm-chat-x86_64-pc-windows-msvc.zip\n");
    assert_eq!(
        parse_sha256_sum(&single_named, "kerm-chat-x86_64-pc-windows-msvc.zip"),
        Some(digest.clone())
    );

    let single_bare = format!("{}\n", digest.to_ascii_uppercase());
    assert_eq!(
        parse_sha256_sum(&single_bare, "kerm-chat-x86_64-pc-windows-msvc.zip"),
        Some(digest.clone())
    );

    let multi = format!(
        "0000000000000000000000000000000000000000000000000000000000000000  other.tar.xz\n\
         {digest} *./kerm-chat-x86_64-unknown-linux-gnu.tar.xz\n"
    );
    assert_eq!(
        parse_sha256_sum(&multi, "kerm-chat-x86_64-unknown-linux-gnu.tar.xz"),
        Some(digest.clone())
    );
    assert_eq!(parse_sha256_sum(&multi, "missing.zip"), None);

    verify_sha256(data, &digest)?;
    assert!(matches!(
        verify_sha256(b"tampered", &digest),
        Err(UpdateError::ChecksumMismatch { .. })
    ));
    Ok(())
}

#[test]
fn zip_roundtrip_extraction_and_security_guards() -> Result<(), Box<dyn std::error::Error>> {
    let payload = b"MZ-fake-windows-binary-bytes";
    let zip_bytes = build_zip(&[
        ("kerm-chat-x86_64-pc-windows-msvc/README.md", b"docs"),
        ("kerm-chat-x86_64-pc-windows-msvc/kerm-chat.exe", payload),
    ])?;

    let extracted = extract_binary_from_zip(&zip_bytes, "kerm-chat.exe")?;
    assert_eq!(extracted, payload);

    // Full verify_and_extract_binary pipeline
    let asset = "kerm-chat-x86_64-pc-windows-msvc.zip";
    let checksum = format!("{}  {asset}\n", sha256_hex(&zip_bytes));
    let verified = verify_and_extract_binary(&zip_bytes, asset, &checksum, "kerm-chat")?;
    assert_eq!(verified, payload);

    // Missing binary
    assert!(matches!(
        extract_binary_from_zip(&zip_bytes, "kerm-meet.exe"),
        Err(UpdateError::BinaryNotFound { .. })
    ));

    // Path traversal rejected
    let evil_zip = build_zip(&[("../kerm-chat.exe", b"evil")])?;
    assert!(matches!(
        extract_binary_from_zip(&evil_zip, "kerm-chat.exe"),
        Err(UpdateError::Archive(_))
    ));
    Ok(())
}

#[test]
fn tar_xz_roundtrip_extraction_and_security_guards() -> Result<(), Box<dyn std::error::Error>> {
    let payload = b"\x7fELF-fake-unix-binary-bytes";
    let tar_xz = build_tar_xz(&[
        (
            "kerm-chat-x86_64-unknown-linux-gnu/README.md",
            b"docs",
            tar::EntryType::Regular,
        ),
        (
            "kerm-chat-x86_64-unknown-linux-gnu/kerm-chat",
            payload,
            tar::EntryType::Regular,
        ),
    ])?;

    let extracted = extract_binary_from_tar_xz(&tar_xz, "kerm-chat")?;
    assert_eq!(extracted, payload);

    let asset = "kerm-chat-x86_64-unknown-linux-gnu.tar.xz";
    let checksum = format!("{}  {asset}\n", sha256_hex(&tar_xz));
    let verified = verify_and_extract_binary(&tar_xz, asset, &checksum, "kerm-chat")?;
    assert_eq!(verified, payload);

    // Missing binary
    assert!(matches!(
        extract_binary_from_tar_xz(&tar_xz, "kerm-meet"),
        Err(UpdateError::BinaryNotFound { .. })
    ));

    // Symlink entry for target binary rejected
    let symlink_tar_xz = build_tar_xz(&[("kerm-chat", b"", tar::EntryType::Symlink)])?;
    assert!(matches!(
        extract_binary_from_tar_xz(&symlink_tar_xz, "kerm-chat"),
        Err(UpdateError::Archive(_))
    ));
    Ok(())
}

#[test]
fn update_state_persistence_cadence_and_pending_changelog() -> Result<(), crate::CoreError> {
    assert_eq!(UpdateCheckFrequency::ALL.len(), 4);
    assert_eq!(
        UpdateCheckFrequency::parse_name("  DAILY "),
        Some(UpdateCheckFrequency::Daily)
    );
    assert_eq!(UpdateCheckFrequency::parse_name("invalid"), None);
    assert_eq!(UpdateCheckFrequency::Off.as_str(), "off");

    let mut state = UpdateState::default();
    assert!(!state.should_check_now(UpdateCheckFrequency::Off, 10_000));
    assert!(state.should_check_now(UpdateCheckFrequency::Startup, 10_000));
    assert!(state.should_check_now(UpdateCheckFrequency::Daily, 10_000));
    assert!(state.should_check_now(UpdateCheckFrequency::Weekly, 10_000));

    state.last_checked_epoch_secs = Some(10_000);
    assert!(state.should_check_now(UpdateCheckFrequency::Startup, 10_000));
    assert!(!state.should_check_now(UpdateCheckFrequency::Daily, 10_000 + 86_399));
    assert!(state.should_check_now(UpdateCheckFrequency::Daily, 10_000 + 86_400));
    assert!(!state.should_check_now(UpdateCheckFrequency::Weekly, 10_000 + 604_799));
    assert!(state.should_check_now(UpdateCheckFrequency::Weekly, 10_000 + 604_800));

    state.latest_known_version = Some("0.2.0".to_owned());
    state.pending_changelog = Some(PendingChangelog {
        version: "v0.2.0".to_owned(),
        body: "New features!".to_owned(),
    });

    // Wrong version does not consume pending changelog
    assert_eq!(state.take_pending_changelog_for("0.1.5"), None);
    assert!(state.pending_changelog.is_some());

    // Persistence round-trip
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("nested").join("update-state.json");
    assert_eq!(load_update_state(&path), UpdateState::default());

    save_update_state(&path, &state)?;
    let mut reloaded = load_update_state(&path);
    assert_eq!(reloaded, state);

    // Matching version consumes pending changelog once and clears it
    let consumed = reloaded.take_pending_changelog_for("0.2.0");
    assert_eq!(consumed, state.pending_changelog);
    assert_eq!(reloaded.take_pending_changelog_for("0.2.0"), None);

    // Malformed JSON falls back to default
    std::fs::write(&path, "{not-json")?;
    assert_eq!(load_update_state(&path), UpdateState::default());

    Ok(())
}

#[tokio::test]
async fn stages_pending_changelog_only_after_install_succeeds()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let state_path = tmp.path().join("update-state.json");
    let release = ReleaseInfo {
        tag_name: "v0.2.0".to_owned(),
        version: "0.2.0".to_owned(),
        body: "### Highlights\n- Atomic replacement".to_owned(),
        html_url: "https://github.com/skarab42/kerm/releases/tag/v0.2.0".to_owned(),
        asset_name: "kerm-chat-x86_64-pc-windows-msvc.zip".to_owned(),
        asset_url: "https://github.com/skarab42/kerm/releases/download/v0.2.0/kerm-chat.zip"
            .to_owned(),
        checksum_url:
            "https://github.com/skarab42/kerm/releases/download/v0.2.0/kerm-chat.zip.sha256"
                .to_owned(),
    };
    let payload = ReleasePayload {
        archive_bytes: b"payload".to_vec(),
        asset_name: release.asset_name.clone(),
        checksum_text: String::new(),
    };

    // Failing install must NOT stage pending_changelog.
    let err = install_payload_and_stage(payload.clone(), &release, &state_path, |_| async {
        Err(UpdateError::ChecksumMismatch {
            expected: "aaa".to_owned(),
            actual: "bbb".to_owned(),
        })
    })
    .await;
    assert!(matches!(err, Err(UpdateError::ChecksumMismatch { .. })));
    assert!(!state_path.exists());
    assert_eq!(load_update_state(&state_path).pending_changelog, None);

    // Succeeding install MUST stage pending_changelog.
    install_payload_and_stage(payload, &release, &state_path, |_| async { Ok(()) }).await?;
    assert_eq!(
        load_update_state(&state_path).pending_changelog,
        Some(PendingChangelog {
            version: "0.2.0".to_owned(),
            body: release.body.clone(),
        })
    );

    Ok(())
}

const CARGO_DIST_RELEASE_BODY: &str = "\
## Release Notes

### Features
- Interactive `/update` modal and What's New dialog
- Pure-Rust self-update engine

# kerm-chat 0.1.5

## Install kerm-chat 0.1.5

### Install prebuilt binaries via shell script

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/skarab42/kerm/releases/download/v0.1.5/kerm-chat-installer.sh | sh
```

## Download kerm-chat 0.1.5

| File | Platform | Checksum |
|------|----------|----------|
| kerm-chat.tar.xz | x86_64 Linux | checksum |

# kerm-meet 0.1.5

## Install kerm-meet 0.1.5
";

const EXPECTED_TRIMMED_NOTES: &str = "## Release Notes\n\n### Features\n- Interactive `/update` modal and What's New dialog\n- Pure-Rust self-update engine";

#[test]
fn trims_cargo_dist_installer_boilerplate_and_preserves_plain_release_notes()
-> Result<(), UpdateError> {
    assert_eq!(
        trim_cargo_dist_release_notes(CARGO_DIST_RELEASE_BODY),
        EXPECTED_TRIMMED_NOTES
    );

    // Also verify parse_latest_release_json applies trimming to ReleaseInfo.body
    let payload = serde_json::json!({
        "tag_name": "v0.1.5",
        "html_url": "https://github.com/skarab42/kerm/releases/tag/v0.1.5",
        "body": CARGO_DIST_RELEASE_BODY,
        "prerelease": false,
        "draft": false,
        "assets": [
            {
                "name": "kerm-chat-x86_64-pc-windows-msvc.zip",
                "browser_download_url": "https://github.com/skarab42/kerm/releases/download/v0.1.5/kerm-chat-x86_64-pc-windows-msvc.zip"
            },
            {
                "name": "kerm-chat-x86_64-pc-windows-msvc.zip.sha256",
                "browser_download_url": "https://github.com/skarab42/kerm/releases/download/v0.1.5/kerm-chat-x86_64-pc-windows-msvc.zip.sha256"
            }
        ]
    })
    .to_string();
    let result =
        parse_latest_release_json(&payload, "kerm-chat", "0.1.4", "x86_64-pc-windows-msvc")?;
    let UpdateCheckResult::Available { release, .. } = result else {
        return Err(UpdateError::Archive("expected Available".to_owned()));
    };
    assert_eq!(release.body, EXPECTED_TRIMMED_NOTES);

    // Non-cargo-dist release notes are preserved intact
    let plain = "### Highlights\n- Fixed a crash on startup\n";
    assert_eq!(
        trim_cargo_dist_release_notes(plain),
        "### Highlights\n- Fixed a crash on startup"
    );

    // Body containing only cargo-dist boilerplate falls back to full trimmed body
    let boilerplate_only = "# kerm-chat 0.1.5\n\n## Download kerm-chat 0.1.5\n";
    assert_eq!(
        trim_cargo_dist_release_notes(boilerplate_only),
        "# kerm-chat 0.1.5\n\n## Download kerm-chat 0.1.5"
    );
    Ok(())
}

#[test]
fn next_redirect_url_resolves_relative_and_absolute_locations() -> Result<(), UpdateError> {
    use reqwest::header::{HeaderMap, HeaderValue, LOCATION};

    let base = "https://github.com/skarab42/kerm/releases/latest";
    let mut headers = HeaderMap::new();
    headers.insert(
        LOCATION,
        HeaderValue::from_static("/skarab42/kerm/releases/download/v0.2.0/kerm.zip"),
    );
    assert_eq!(
        next_redirect_url(base, &headers)?,
        "https://github.com/skarab42/kerm/releases/download/v0.2.0/kerm.zip"
    );

    headers.insert(
        LOCATION,
        HeaderValue::from_static("https://objects.githubusercontent.com/asset.zip"),
    );
    assert_eq!(
        next_redirect_url(base, &headers)?,
        "https://objects.githubusercontent.com/asset.zip"
    );
    Ok(())
}

#[test]
fn next_redirect_url_rejects_missing_or_malformed_inputs() {
    use reqwest::header::{HeaderMap, HeaderValue, LOCATION};

    let base = "https://github.com/skarab42/kerm/releases/latest";
    assert!(matches!(
        next_redirect_url(base, &HeaderMap::new()),
        Err(UpdateError::InvalidUrl {
            reason: "redirect missing valid Location header",
            ..
        })
    ));

    if let Ok(bad_val) = HeaderValue::from_bytes(b"\xff") {
        let mut bad_headers = HeaderMap::new();
        bad_headers.insert(LOCATION, bad_val);
        assert!(matches!(
            next_redirect_url(base, &bad_headers),
            Err(UpdateError::InvalidUrl {
                reason: "redirect missing valid Location header",
                ..
            })
        ));
    }

    let mut headers = HeaderMap::new();
    headers.insert(LOCATION, HeaderValue::from_static("/ok"));
    assert!(matches!(
        next_redirect_url("not-a-valid-base", &headers),
        Err(UpdateError::InvalidUrl {
            reason: "malformed base URL",
            ..
        })
    ));

    headers.insert(LOCATION, HeaderValue::from_static("http://[::1"));
    assert!(matches!(
        next_redirect_url(base, &headers),
        Err(UpdateError::InvalidUrl {
            reason: "malformed redirect Location URL",
            ..
        })
    ));
}

async fn spawn_loopback_http_server(
    handler: fn(&str) -> Vec<u8>,
) -> std::io::Result<(u16, tokio::task::JoinHandle<()>)> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let handle = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 2048];
            let Ok(n) = stream.read(&mut buf).await else {
                continue;
            };
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/");
            let resp = handler(path);
            if stream.write_all(&resp).await.is_ok() {
                drop(stream.shutdown().await);
            }
        }
    });
    Ok((port, handle))
}

fn redirect_test_handler(path: &str) -> Vec<u8> {
    match path {
        "/ok-redirect" => {
            b"HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_vec()
        }
        "/final" => {
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello".to_vec()
        }
        "/evil-redirect" => {
            b"HTTP/1.1 302 Found\r\nLocation: https://evil.example.com/payload.zip\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_vec()
        }
        "/not-found" => {
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
        }
        p if p.starts_with("/loop-") => {
            let next: usize = p
                .strip_prefix("/loop-")
                .and_then(|s| s.parse().ok())
                .map_or(1, |n: usize| n.saturating_add(1));
            format!(
                "HTTP/1.1 302 Found\r\nLocation: /loop-{next}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .into_bytes()
        }
        _ => b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_vec(),
    }
}

#[tokio::test]
async fn download_url_bytes_enforces_redirect_allowlist_limit_and_http_status()
-> Result<(), Box<dyn std::error::Error>> {
    let (port, server) = spawn_loopback_http_server(redirect_test_handler).await?;
    let prefix = format!("http://127.0.0.1:{port}/");
    let validate = |url: &str| {
        if url.starts_with(&prefix) {
            Ok(())
        } else {
            validate_download_url(url)
        }
    };
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let fetch = |path: &str| {
        let url = format!("{prefix}{path}");
        let client = &client;
        async move { download_url_bytes_with(client, &url, "kerm-test/0.1", 64, validate).await }
    };

    assert_eq!(fetch("ok-redirect").await?, b"hello");
    assert!(matches!(
        fetch("evil-redirect").await,
        Err(UpdateError::InvalidUrl { .. })
    ));
    assert!(matches!(
        fetch("loop-0").await,
        Err(UpdateError::InvalidUrl {
            reason: "too many redirects",
            ..
        })
    ));
    assert!(matches!(
        fetch("not-found").await,
        Err(UpdateError::HttpStatus { status: 404, .. })
    ));

    server.abort();
    Ok(())
}

fn bounded_body_test_handler(path: &str) -> Vec<u8> {
    match path {
        "/oversized-len" => {
            let mut resp =
                b"HTTP/1.1 200 OK\r\nContent-Length: 32\r\nConnection: close\r\n\r\n".to_vec();
            resp.extend_from_slice(&[b'x'; 32]);
            resp
        }
        "/oversized-chunked" => concat!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
            "a\r\n0123456789\r\n",
            "a\r\nabcdefghij\r\n",
            "0\r\n\r\n"
        )
        .as_bytes()
        .to_vec(),
        "/exact-chunked" => concat!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
            "8\r\n01234567\r\n",
            "8\r\n89abcdef\r\n",
            "0\r\n\r\n"
        )
        .as_bytes()
        .to_vec(),
        _ => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
    }
}

#[tokio::test]
async fn collect_response_bytes_rejects_oversized_content_length_and_chunked_bodies()
-> Result<(), Box<dyn std::error::Error>> {
    let (port, server) = spawn_loopback_http_server(bounded_body_test_handler).await?;
    let base = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;

    let mut resp_len = client.get(format!("{base}/oversized-len")).send().await?;
    assert!(matches!(
        collect_response_bytes(&mut resp_len, 16).await,
        Err(UpdateError::ArchiveTooLarge { max_bytes: 16 })
    ));

    let mut resp_chunked = client
        .get(format!("{base}/oversized-chunked"))
        .send()
        .await?;
    assert!(matches!(
        collect_response_bytes(&mut resp_chunked, 16).await,
        Err(UpdateError::ArchiveTooLarge { max_bytes: 16 })
    ));

    let mut resp_exact = client.get(format!("{base}/exact-chunked")).send().await?;
    let exact = collect_response_bytes(&mut resp_exact, 16).await?;
    assert_eq!(exact, b"0123456789abcdef");

    let release_res = fetch_latest_release_from_url(
        &client,
        &format!("{base}/oversized-chunked"),
        "kerm-chat",
        "0.1.0",
        16,
    )
    .await;
    assert!(matches!(
        release_res,
        Err(UpdateError::ArchiveTooLarge { max_bytes: 16 })
    ));

    server.abort();
    Ok(())
}
