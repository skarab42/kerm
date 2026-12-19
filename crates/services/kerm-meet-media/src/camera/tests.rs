use std::sync::atomic::{AtomicBool, Ordering};

use nokhwa::utils::{CameraIndex, CameraInfo};

use super::discovery::{format_camera_entries, open_first_working_camera, order_camera_candidates};

fn linux_cam_info(name: &str, dev_path: &str, index: u32) -> CameraInfo {
    CameraInfo::new(
        name,
        &format!("Video4Linux Device @ {dev_path}"),
        "",
        CameraIndex::Index(index),
    )
}

#[test]
fn linux_metadata_node_before_capture_node_sorts_disambiguates_and_opens_capture() {
    // Linux `nokhwa-bindings-linux` sets `description = "Video4Linux Device @ /dev/videoN"` and
    // `misc = ""`, and can return `/dev/video1` (metadata node) before `/dev/video0` (capture).
    let infos = vec![
        linux_cam_info("HD Pro Webcam C920", "/dev/video1", 1),
        linux_cam_info("HD Pro Webcam C920", "/dev/video0", 0),
    ];

    let candidates = format_camera_entries(infos);
    assert_eq!(candidates.len(), 2);
    assert_eq!(candidates[0].info.index(), &CameraIndex::Index(0));
    assert_eq!(
        candidates[0].display_name,
        "HD Pro Webcam C920 (/dev/video0)"
    );
    assert_eq!(candidates[1].info.index(), &CameraIndex::Index(1));
    assert_eq!(
        candidates[1].display_name,
        "HD Pro Webcam C920 (/dev/video1)"
    );

    let ordered = order_camera_candidates(candidates, None);
    let stop = AtomicBool::new(false);
    let mut attempted = Vec::new();
    let opened = open_first_working_camera(&ordered, &stop, |idx| {
        attempted.push(idx.clone());
        if idx == &CameraIndex::Index(0) {
            Ok("stream-video0")
        } else {
            Err("camera stream failed: not a capture node".to_owned())
        }
    });

    assert_eq!(
        opened,
        Ok((
            "HD Pro Webcam C920 (/dev/video0)".to_owned(),
            "stream-video0"
        ))
    );
    assert_eq!(attempted, vec![CameraIndex::Index(0)]);
}

#[test]
fn fallback_skips_failing_metadata_node_and_reports_opened_camera_name() {
    let infos = vec![
        linux_cam_info("HD Pro Webcam C920", "/dev/video1", 1),
        linux_cam_info("HD Pro Webcam C920", "/dev/video0", 0),
    ];

    let candidates = format_camera_entries(infos);
    let ordered = order_camera_candidates(candidates, Some("HD Pro Webcam C920 (/dev/video1)"));
    assert_eq!(ordered[0].info.index(), &CameraIndex::Index(1));
    assert_eq!(ordered[1].info.index(), &CameraIndex::Index(0));

    let stop = AtomicBool::new(false);
    let mut attempted = Vec::new();
    let opened = open_first_working_camera(&ordered, &stop, |idx| {
        attempted.push(idx.clone());
        match idx {
            CameraIndex::Index(1) => Err("camera open failed: metadata node".to_owned()),
            CameraIndex::Index(0) => Ok("stream-video0"),
            _ => Err("unexpected index".to_owned()),
        }
    });

    assert_eq!(
        opened,
        Ok((
            "HD Pro Webcam C920 (/dev/video0)".to_owned(),
            "stream-video0"
        ))
    );
    assert_eq!(
        attempted,
        vec![CameraIndex::Index(1), CameraIndex::Index(0)]
    );
}

#[test]
fn format_camera_entries_keeps_unique_names_and_ignores_windows_symlink_misc() {
    // Windows `nokhwa-bindings-windows` populates `misc` with a long device interface symlink
    // (`\\?\usb#vid_...#{guid}\global`); disambiguation must fall back to short index labels.
    let infos = vec![
        CameraInfo::new(
            "USB Cam",
            "MediaFoundation Camera",
            r"\\?\usb#vid_046d&pid_082d&mi_00#7&12345678&0&0000#{e5323777-f976-4f5b-9b55-b94699c46e44}\global",
            CameraIndex::Index(1),
        ),
        CameraInfo::new(
            "Built-in Camera",
            "MediaFoundation Camera",
            r"\\?\usb#vid_1234&pid_5678#global",
            CameraIndex::Index(4),
        ),
        CameraInfo::new(
            "USB Cam",
            "MediaFoundation Camera",
            r"\\?\usb#vid_046d&pid_082d&mi_00#7&87654321&0&0000#{e5323777-f976-4f5b-9b55-b94699c46e44}\global",
            CameraIndex::Index(0),
        ),
        CameraInfo::new(
            "USB Cam",
            "AVFoundation Camera",
            "",
            CameraIndex::String("usb-b".to_owned()),
        ),
        CameraInfo::new(
            "USB Cam",
            "AVFoundation Camera",
            "",
            CameraIndex::String("usb-a".to_owned()),
        ),
    ];

    let candidates = format_camera_entries(infos);
    let names: Vec<&str> = candidates.iter().map(|c| c.display_name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "USB Cam (#0)",
            "USB Cam (#1)",
            "Built-in Camera",
            "USB Cam (usb-a)",
            "USB Cam (usb-b)",
        ]
    );
}

#[test]
fn order_camera_candidates_prioritizes_saved_raw_human_name_nodes_before_other_cameras() {
    let infos = vec![
        linux_cam_info("Built-in Camera", "/dev/video0", 0),
        linux_cam_info("HD Pro Webcam C920", "/dev/video3", 3),
        linux_cam_info("HD Pro Webcam C920", "/dev/video2", 2),
    ];

    let candidates = format_camera_entries(infos);
    let ordered = order_camera_candidates(candidates, Some("HD Pro Webcam C920"));
    let names: Vec<&str> = ordered.iter().map(|c| c.display_name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "HD Pro Webcam C920 (/dev/video2)",
            "HD Pro Webcam C920 (/dev/video3)",
            "Built-in Camera",
        ]
    );
}

#[test]
fn open_first_working_camera_returns_last_error_when_all_candidates_fail() {
    let infos = vec![
        linux_cam_info("HD Pro Webcam C920", "/dev/video0", 0),
        linux_cam_info("HD Pro Webcam C920", "/dev/video1", 1),
    ];
    let candidates = format_camera_entries(infos);
    let stop = AtomicBool::new(false);

    let err = open_first_working_camera::<(), _>(&candidates, &stop, |idx| {
        Err(format!("failed on {idx:?}"))
    });
    assert_eq!(err, Err("failed on Index(1)".to_owned()));

    let empty_err = open_first_working_camera::<(), _>(&[], &stop, |_| Ok(()));
    assert_eq!(empty_err, Err("no camera device detected".to_owned()));
}

#[test]
fn open_first_working_camera_stops_probing_when_cancelled() {
    let infos = vec![
        linux_cam_info("HD Pro Webcam C920", "/dev/video0", 0),
        linux_cam_info("HD Pro Webcam C920", "/dev/video1", 1),
        linux_cam_info("HD Pro Webcam C920", "/dev/video2", 2),
    ];
    let candidates = format_camera_entries(infos);

    // Cancel after the first candidate fails (simulating timeout/drop during probe).
    let stop = AtomicBool::new(false);
    let mut attempted = Vec::new();
    let err = open_first_working_camera::<(), _>(&candidates, &stop, |idx| {
        attempted.push(idx.clone());
        stop.store(true, Ordering::Relaxed);
        Err(format!("slow failure on {idx:?}"))
    });
    assert_eq!(err, Err("camera open cancelled".to_owned()));
    assert_eq!(attempted, vec![CameraIndex::Index(0)]);

    // Already cancelled before probing starts: zero devices opened.
    let mut attempted_when_precancelled = Vec::new();
    let err2 = open_first_working_camera::<(), _>(&candidates, &stop, |idx| {
        attempted_when_precancelled.push(idx.clone());
        Ok(())
    });
    assert_eq!(err2, Err("camera open cancelled".to_owned()));
    assert_eq!(attempted_when_precancelled, Vec::<CameraIndex>::new());
}

#[test]
fn await_startup_ready_distinguishes_disconnect_from_timeout() {
    use std::{sync::Arc, time::Duration};

    use super::CameraPipeline;
    use crate::types::CameraDeviceStatus;

    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<String, String>>(1);
    drop(ready_tx);
    let (_tx, rx) = tokio::sync::mpsc::channel(2);
    let stop = Arc::new(AtomicBool::new(false));
    let handle = std::thread::spawn(|| {});

    let pipeline = CameraPipeline::await_startup_ready(
        &ready_rx,
        Duration::from_secs(1),
        Arc::clone(&stop),
        handle,
        rx,
    );
    assert_eq!(
        pipeline.status(),
        &CameraDeviceStatus::Unavailable {
            reason: "camera worker exited unexpectedly".to_owned(),
        }
    );
    assert!(stop.load(Ordering::Relaxed));

    let (_held_tx, timeout_rx) = std::sync::mpsc::sync_channel::<Result<String, String>>(1);
    let (_tx2, rx2) = tokio::sync::mpsc::channel(2);
    let stop2 = Arc::new(AtomicBool::new(false));
    let handle2 = std::thread::spawn(|| {});
    let timed_out = CameraPipeline::await_startup_ready(
        &timeout_rx,
        Duration::from_millis(5),
        Arc::clone(&stop2),
        handle2,
        rx2,
    );
    assert_eq!(
        timed_out.status(),
        &CameraDeviceStatus::Unavailable {
            reason: "camera open timed out".to_owned(),
        }
    );
    assert!(stop2.load(Ordering::Relaxed));
}
