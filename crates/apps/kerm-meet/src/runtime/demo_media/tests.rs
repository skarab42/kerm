use std::{collections::BTreeMap, path::PathBuf, time::Duration};

use kerm_core::KermPaths;
use kerm_meet_media::{AudioDeviceStatus, VoiceEvent, VoiceState};
use kerm_tui::RgbaFrame;
use tokio::{sync::mpsc, time::timeout};

use super::{
    DemoMediaHandle, DemoParticipant,
    audio::{
        SPEAKER_TURN_TICKS, build_audio_levels, select_active_speaker, synthesize_speech_level,
    },
    png::{MAX_DEMO_PNG_BYTES, decode_png_bytes, load_demo_portraits, lookup_portrait},
};
use crate::{
    action::{Action, Effect},
    config::{ConfigStore, MeetConfig},
    runtime::{EndpointOverrides, LaunchOptions, RuntimeContext, dispatch_effects},
};

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1_u32;
    let mut b = 0_u32;
    for &byte in data {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: [u8; 4], payload: &[u8]) {
    let len = u32::try_from(payload.len()).unwrap_or(0);
    out.extend_from_slice(&len.to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(&chunk_type);
    out.extend_from_slice(payload);
    let crc = crc32(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn build_tiny_png(width: u32, height: u32, color_type: u8, raw_scanlines: &[u8]) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, color_type, 0, 0, 0]);
    push_png_chunk(&mut out, *b"IHDR", &ihdr);

    // Uncompressed zlib stream (single stored block).
    let mut zlib = vec![0x78, 0x01, 0x01];
    let len = u16::try_from(raw_scanlines.len()).unwrap_or(0);
    zlib.extend_from_slice(&len.to_le_bytes());
    zlib.extend_from_slice(&(!len).to_le_bytes());
    zlib.extend_from_slice(raw_scanlines);
    zlib.extend_from_slice(&adler32(raw_scanlines).to_be_bytes());
    push_png_chunk(&mut out, *b"IDAT", &zlib);
    push_png_chunk(&mut out, *b"IEND", &[]);
    out
}

fn participant(
    endpoint_id: &str,
    nick: &str,
    is_self: bool,
    audio_muted: bool,
    video_muted: bool,
) -> DemoParticipant {
    DemoParticipant {
        endpoint_id: endpoint_id.to_owned(),
        nick: nick.to_owned(),
        is_self,
        audio_muted,
        video_muted,
    }
}

#[test]
fn decodes_rgb_and_rgba_png_bytes_into_rgba_frames() -> Result<(), String> {
    // 2x1 RGB PNG (filter byte 0 + 2 RGB pixels)
    let opaque_png = build_tiny_png(2, 1, 2, &[0, 10, 20, 30, 40, 50, 60]);
    let opaque_frame = decode_png_bytes(&opaque_png)?;
    assert_eq!(opaque_frame.width, 2);
    assert_eq!(opaque_frame.height, 1);
    assert_eq!(opaque_frame.rgba, vec![10, 20, 30, 255, 40, 50, 60, 255]);

    // 2x1 RGBA PNG (filter byte 0 + 2 RGBA pixels)
    let alpha_png = build_tiny_png(2, 1, 6, &[0, 1, 2, 3, 128, 9, 8, 7, 64]);
    let alpha_frame = decode_png_bytes(&alpha_png)?;
    assert_eq!(alpha_frame.width, 2);
    assert_eq!(alpha_frame.height, 1);
    assert_eq!(alpha_frame.rgba, vec![1, 2, 3, 128, 9, 8, 7, 64]);
    Ok(())
}

#[test]
fn rejects_corrupt_png_and_skips_invalid_files_in_directory()
-> Result<(), Box<dyn std::error::Error>> {
    assert!(decode_png_bytes(b"not a png").is_err());

    let dir = tempfile::tempdir()?;
    let rgb_png = build_tiny_png(1, 1, 2, &[0, 200, 100, 50]);
    std::fs::write(dir.path().join("Alice.PNG"), &rgb_png)?;
    std::fs::write(dir.path().join("broken.png"), b"corrupt-png-bytes")?;
    std::fs::write(dir.path().join("notes.txt"), b"ignored")?;

    let portraits = load_demo_portraits(dir.path());
    assert_eq!(portraits.len(), 1);
    assert!(portraits.contains_key("alice"));

    let missing = load_demo_portraits(&dir.path().join("nonexistent"));
    assert!(missing.is_empty());
    Ok(())
}

#[test]
fn vu_meter_levels_stay_within_bounds_and_active_speaker_alternates() {
    let peers = vec![
        participant("ep-alice", "Alice", true, false, false),
        participant("ep-bob", "Bob", false, false, false),
        participant("ep-charlie", "Charlie", false, true, true),
    ];

    let first = select_active_speaker(&peers, 0).map(|p| p.endpoint_id.as_str());
    let second = select_active_speaker(&peers, SPEAKER_TURN_TICKS).map(|p| p.endpoint_id.as_str());
    let third =
        select_active_speaker(&peers, SPEAKER_TURN_TICKS * 2).map(|p| p.endpoint_id.as_str());
    assert_eq!(first, Some("ep-alice"));
    assert_eq!(second, Some("ep-bob"));
    assert_eq!(third, Some("ep-alice"));

    for tick in 0..200 {
        for seed in [0_u8, 17, 99, 255] {
            let active = synthesize_speech_level(tick, true, seed);
            assert!((0.0..=1.0).contains(&active));
            assert_eq!(synthesize_speech_level(tick, false, seed), 0.0);
        }
    }

    let levels = build_audio_levels(&peers, Some("ep-bob"), 5);
    assert_eq!(levels.local_level, 0.0);
    assert!((0.0..=1.0).contains(&levels.remote_levels["ep-bob"]));
    assert!(levels.remote_levels["ep-bob"] > 0.0);
    assert!(!levels.remote_levels.contains_key("ep-charlie"));
}

#[test]
fn portrait_lookup_matches_case_insensitively_and_falls_back() {
    let mut portraits = BTreeMap::new();
    portraits.insert(
        "alice".to_owned(),
        RgbaFrame {
            width: 1,
            height: 1,
            rgba: vec![1, 2, 3, 255],
        },
    );
    portraits.insert(
        "bob".to_owned(),
        RgbaFrame {
            width: 1,
            height: 1,
            rgba: vec![4, 5, 6, 255],
        },
    );

    assert_eq!(
        lookup_portrait(&portraits, "  BOB ").map(|f| f.rgba.as_slice()),
        Some([4, 5, 6, 255].as_slice())
    );
    assert_eq!(
        lookup_portrait(&portraits, "Unknown").map(|f| f.rgba.as_slice()),
        Some([1, 2, 3, 255].as_slice())
    );
}

#[test]
fn demo_video_dir_is_ignored_without_ws_url_override() -> color_eyre::Result<()> {
    let plain = LaunchOptions {
        demo_video_dir: Some(PathBuf::from("/tmp/portraits")),
        ..LaunchOptions::default()
    };
    assert!(plain.effective_demo_video_dir().is_none());

    let loopback = LaunchOptions {
        endpoints: EndpointOverrides::from_cli(Some("ws://127.0.0.1:8080/xmpp-websocket"))?,
        demo_video_dir: Some(PathBuf::from("/tmp/portraits")),
        ..LaunchOptions::default()
    };
    assert_eq!(
        loopback.effective_demo_video_dir(),
        Some(PathBuf::from("/tmp/portraits").as_path())
    );
    Ok(())
}

#[derive(Default)]
struct ObservedDemoEvents(u8);

impl ObservedDemoEvents {
    const ALL_MASK: u8 = 0b1_1111;

    fn record(&mut self, event: &VoiceEvent) {
        match event {
            VoiceEvent::StateChanged(VoiceState::Connected { relayed: false }) => self.0 |= 1 << 0,
            VoiceEvent::DeviceStatusChanged(AudioDeviceStatus::Ready { .. }) => self.0 |= 1 << 1,
            VoiceEvent::DominantSpeakerChanged(ep) if ep == "demo-bob" => self.0 |= 1 << 2,
            VoiceEvent::LevelsUpdated(snap)
                if snap.remote_levels.get("demo-bob").is_some_and(|&v| v > 0.0) =>
            {
                self.0 |= 1 << 3;
            }
            VoiceEvent::VideoFrame(frame)
                if frame.endpoint_id == "demo-bob" && frame.width == 2 && frame.height == 1 =>
            {
                self.0 |= 1 << 4;
            }
            _ => {}
        }
    }

    const fn all_seen(&self) -> bool {
        self.0 == Self::ALL_MASK
    }
}

#[tokio::test]
async fn demo_media_handle_emits_real_voice_and_video_actions_and_stops_cleanly()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let bob_png = build_tiny_png(2, 1, 2, &[0, 12, 34, 56, 78, 90, 12]);
    std::fs::write(dir.path().join("bob.png"), &bob_png)?;

    let (tx, mut rx) = mpsc::channel(32);
    let handle = DemoMediaHandle::spawn(7, Some(dir.path().to_path_buf()), tx);
    handle.sync_participants(vec![participant("demo-bob", "Bob", false, false, false)]);

    let mut seen = ObservedDemoEvents::default();
    for _ in 0..10 {
        let Some(action) = timeout(Duration::from_secs(2), rx.recv()).await? else {
            break;
        };
        if let Action::Voice { generation, event } = action {
            assert_eq!(generation, 7);
            seen.record(&event);
        }
        if seen.all_seen() {
            break;
        }
    }

    assert!(seen.all_seen(), "expected all demo voice/video events");
    handle.stop().await;
    Ok(())
}

#[test]
fn skips_oversized_png_files_exceeding_cap() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let small_png = build_tiny_png(1, 1, 2, &[0, 10, 20, 30]);
    std::fs::write(dir.path().join("alice.png"), &small_png)?;

    let oversized_path = dir.path().join("oversized.png");
    let oversized_file = std::fs::File::create(&oversized_path)?;
    oversized_file.set_len(MAX_DEMO_PNG_BYTES + 1)?;

    let portraits = load_demo_portraits(dir.path());
    assert!(portraits.contains_key("alice"));
    assert!(!portraits.contains_key("oversized"));
    Ok(())
}

#[tokio::test]
async fn dropping_demo_media_handle_aborts_background_task()
-> Result<(), Box<dyn std::error::Error>> {
    let (tx, mut rx) = mpsc::channel(16);
    let handle = DemoMediaHandle::spawn(11, None, tx);
    // Wait until the task has started and emitted at least one initial event.
    assert!(timeout(Duration::from_secs(2), rx.recv()).await?.is_some());

    drop(handle);

    // Once dropped, the task is aborted and drops its sender so rx closes cleanly.
    timeout(Duration::from_secs(2), async {
        while rx.recv().await.is_some() {}
    })
    .await?;
    Ok(())
}

#[tokio::test]
async fn stop_voice_effect_tears_down_demo_media_task() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let store = ConfigStore::from_paths(KermPaths::from_dir(dir.path().to_path_buf(), false));
    let (tx, mut rx) = mpsc::channel(16);
    let demo = DemoMediaHandle::spawn(13, None, tx.clone());
    assert!(timeout(Duration::from_secs(2), rx.recv()).await?.is_some());

    let mut ctx = RuntimeContext {
        store,
        config: MeetConfig::default(),
        endpoints: EndpointOverrides::default(),
        demo_video_dir: None,
        notify_caps: kerm_tui::NotifyCapabilities::detect_from_env(|_| None),
        tx,
        session_generation: 1,
        voice_generation: 13,
        video_muted: true,
        active_session: None,
        active_voice: None,
        local_preview: None,
        demo_media: Some(demo),
        pending_initial_jwt: None,
        fake_io: true,
        last_connect_jwt: None,
    };

    dispatch_effects(&mut ctx, vec![Effect::StopVoice]).await;
    assert!(ctx.demo_media.is_none());

    // Drop ctx.tx as well so rx closes only if the demo task has exited.
    drop(ctx);
    timeout(Duration::from_secs(2), async {
        while rx.recv().await.is_some() {}
    })
    .await?;
    Ok(())
}
