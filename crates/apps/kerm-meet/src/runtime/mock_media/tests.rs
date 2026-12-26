use std::{collections::BTreeMap, path::PathBuf, time::Duration};

use kerm_core::KermPaths;
use kerm_meet_media::{AudioDeviceStatus, CameraDeviceStatus, VoiceEvent, VoiceState};
use kerm_tui::RgbaFrame;
use tokio::{sync::mpsc, time::timeout};

use super::{
    MockMediaHandle, MockMediaRunner, MockParticipant,
    audio::{
        SPEAKER_TURN_TICKS, build_audio_levels, select_active_speaker, synthesize_speech_level,
    },
    motion::{ANIMATED_HEIGHT, ANIMATED_WIDTH, crop_animated_frame},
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
) -> MockParticipant {
    MockParticipant {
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
fn mock_video_dir_is_ignored_without_ws_url_override() -> color_eyre::Result<()> {
    let plain = LaunchOptions {
        mock_video_dir: Some(PathBuf::from("/tmp/portraits")),
        ..LaunchOptions::default()
    };
    assert!(plain.effective_mock_video_dir().is_none());

    let loopback = LaunchOptions {
        endpoints: EndpointOverrides::from_cli(Some("ws://127.0.0.1:8080/xmpp-websocket"))?,
        mock_video_dir: Some(PathBuf::from("/tmp/portraits")),
        ..LaunchOptions::default()
    };
    assert_eq!(
        loopback.effective_mock_video_dir(),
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
async fn mock_media_handle_emits_real_voice_and_video_actions_and_stops_cleanly()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let bob_png = build_tiny_png(2, 1, 2, &[0, 12, 34, 56, 78, 90, 12]);
    std::fs::write(dir.path().join("bob.png"), &bob_png)?;

    let (tx, mut rx) = mpsc::channel(32);
    let handle = MockMediaHandle::spawn(7, Some(dir.path().to_path_buf()), tx);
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
async fn dropping_mock_media_handle_aborts_background_task()
-> Result<(), Box<dyn std::error::Error>> {
    let (tx, mut rx) = mpsc::channel(16);
    let handle = MockMediaHandle::spawn(11, None, tx);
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
async fn stop_voice_effect_tears_down_mock_media_task() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let store = ConfigStore::from_paths(KermPaths::from_dir(dir.path().to_path_buf(), false));
    let (tx, mut rx) = mpsc::channel(16);
    let demo = MockMediaHandle::spawn(13, None, tx.clone());
    assert!(timeout(Duration::from_secs(2), rx.recv()).await?.is_some());

    let mut ctx = RuntimeContext {
        store,
        config: MeetConfig::default(),
        endpoints: EndpointOverrides::default(),
        mock_video_dir: None,
        notify_caps: kerm_tui::NotifyCapabilities::detect_from_env(|_| None),
        progress: kerm_tui::ProgressTracker::disabled(),
        tx,
        session_generation: 1,
        voice_generation: 13,
        video_muted: true,
        active_session: None,
        active_voice: None,
        local_preview: None,
        mock_media: Some(demo),
        pending_initial_jwt: None,
        fake_io: true,
        last_connect_jwt: None,
    };

    dispatch_effects(&mut ctx, vec![Effect::StopVoice]).await;
    assert!(ctx.mock_media.is_none());

    // Drop ctx.tx as well so rx closes only if the demo task has exited.
    drop(ctx);
    timeout(Duration::from_secs(2), async {
        while rx.recv().await.is_some() {}
    })
    .await?;
    Ok(())
}

fn gradient_frame(width: u32, height: u32, salt: u8) -> RgbaFrame {
    let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);
    for y in 0..height {
        for x in 0..width {
            let r = u8::try_from(x % 256).unwrap_or(0);
            let g = u8::try_from(y % 256).unwrap_or(0);
            let b = r.wrapping_add(g).wrapping_add(salt);
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    RgbaFrame {
        width,
        height,
        rgba,
    }
}

fn drain_voice_events(rx: &mut mpsc::Receiver<Action>) -> Vec<VoiceEvent> {
    let mut events = Vec::new();
    while let Ok(action) = rx.try_recv() {
        if let Action::Voice { event, .. } = action {
            events.push(event);
        }
    }
    events
}

#[test]
fn crop_animated_frame_produces_exact_160x90_and_animates_across_ticks() {
    let source = gradient_frame(192, 108, 7);
    let f0 = crop_animated_frame(&source, 0);
    let f0_repeat = crop_animated_frame(&source, 0);
    let f25 = crop_animated_frame(&source, 25);
    let f50 = crop_animated_frame(&source, 50);

    assert_eq!(f0, f0_repeat);
    for frame in [&f0, &f25, &f50] {
        assert_eq!(frame.width, ANIMATED_WIDTH);
        assert_eq!(frame.height, ANIMATED_HEIGHT);
        assert_eq!(
            frame.rgba.len(),
            (ANIMATED_WIDTH as usize) * (ANIMATED_HEIGHT as usize) * 4
        );
        // Top-left pixel (r=x0, g=y0) must lie inside the 32x18 overscan window.
        assert!(u32::from(frame.rgba[0]) <= 192 - ANIMATED_WIDTH);
        assert!(u32::from(frame.rgba[1]) <= 108 - ANIMATED_HEIGHT);
    }
    assert_ne!(f0.rgba, f25.rgba);
    assert_ne!(f25.rgba, f50.rgba);
}

#[test]
fn crop_animated_frame_passes_smaller_frames_through_unchanged() {
    let small = gradient_frame(120, 80, 3);
    assert_eq!(crop_animated_frame(&small, 42), small);
}

fn test_runner_with_portraits() -> (MockMediaRunner, mpsc::Receiver<Action>) {
    let mut portraits = BTreeMap::new();
    portraits.insert("alex".to_owned(), gradient_frame(192, 108, 1));
    portraits.insert("alice".to_owned(), gradient_frame(192, 108, 99));
    let (tx, rx) = mpsc::channel(64);
    let runner = MockMediaRunner {
        voice_generation: 1,
        portraits,
        ui_tx: tx,
        last_dominant: None,
        local_cam_active: false,
    };
    (runner, rx)
}

#[tokio::test]
async fn remote_video_skips_local_and_muted_peers_then_animates_on_unmute() {
    let (mut runner, mut rx) = test_runner_with_portraits();

    // Local Alex unmuted, remote Alice muted -> never emits remote VideoFrame.
    let muted_remote = vec![
        participant("ep-alex", "Alex", true, false, false),
        participant("ep-alice", "Alice", false, false, true),
    ];
    assert!(runner.step(&muted_remote, 0).await);
    let ev1 = drain_voice_events(&mut rx);
    assert!(!ev1.iter().any(|e| matches!(e, VoiceEvent::VideoFrame(_))));

    // Remote Alice unmutes -> emits animated 160x90 VideoFrames strictly for Alice.
    let unmuted_remote = vec![
        participant("ep-alex", "Alex", true, false, true),
        participant("ep-alice", "Alice", false, false, false),
    ];
    assert!(runner.step(&unmuted_remote, 0).await);
    assert!(runner.step(&unmuted_remote, 25).await);
    let remotes: Vec<_> = drain_voice_events(&mut rx)
        .into_iter()
        .filter_map(|e| match e {
            VoiceEvent::VideoFrame(f) => Some(f),
            _ => None,
        })
        .collect();
    assert_eq!(remotes.len(), 2);
    assert!(remotes.iter().all(|f| f.endpoint_id == "ep-alice"
        && f.width == ANIMATED_WIDTH
        && f.height == ANIMATED_HEIGHT));
    assert_ne!(remotes[0].rgba, remotes[1].rgba);
}

#[tokio::test]
async fn local_camera_toggle_animates_preview_and_stops_when_muted() {
    let (mut runner, mut rx) = test_runner_with_portraits();

    let cam_on = vec![participant("ep-alex", "Alex", true, false, false)];
    assert!(runner.step(&cam_on, 0).await);
    assert!(runner.step(&cam_on, 25).await);
    let ev_on = drain_voice_events(&mut rx);
    let cam_ready_count = ev_on
        .iter()
        .filter(|e| {
            matches!(
                e,
                VoiceEvent::CameraStatusChanged(CameraDeviceStatus::Active { .. })
            )
        })
        .count();
    let locals: Vec<_> = ev_on
        .iter()
        .filter_map(|e| match e {
            VoiceEvent::LocalVideoFrame(f) => Some(f),
            _ => None,
        })
        .collect();
    assert_eq!(cam_ready_count, 1);
    assert_eq!(locals.len(), 2);
    assert!(locals.iter().all(|f| f.endpoint_id == "ep-alex"
        && f.width == ANIMATED_WIDTH
        && f.height == ANIMATED_HEIGHT));
    assert_ne!(locals[0].rgba, locals[1].rgba);

    let cam_off = vec![participant("ep-alex", "Alex", true, false, true)];
    assert!(runner.step(&cam_off, 30).await);
    assert!(!drain_voice_events(&mut rx).iter().any(|e| matches!(
        e,
        VoiceEvent::VideoFrame(_) | VoiceEvent::LocalVideoFrame(_)
    )));
}
