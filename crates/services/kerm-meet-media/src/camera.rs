//! Cross-platform webcam discovery and capture pipeline (`nokhwa`) with graceful headless fallback.

mod pixel;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use fast_image_resize::Resizer;
use nokhwa::{
    Camera,
    utils::{
        ApiBackend, CameraFormat, CameraInfo, FrameFormat, RequestedFormat, RequestedFormatType,
        Resolution,
    },
};
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

pub use self::pixel::downscale_rgba_even;
use self::pixel::{decode_buffer_to_rgba, downscale_rgba_even_with};
use crate::types::{CameraDeviceInfo, CameraDeviceStatus};

/// Maximum encoded/preview width for local webcam capture (540p 16:9).
pub const TARGET_CAM_MAX_WIDTH: u32 = 960;

/// Maximum encoded/preview height for local webcam capture (540p 16:9).
pub const TARGET_CAM_MAX_HEIGHT: u32 = 540;

/// Target local webcam capture frame rate (20 FPS).
pub const TARGET_CAM_FPS: u32 = 20;

const FRAME_PACING: Duration = Duration::from_millis(50);
const CAPTURE_QUEUE_CAP: usize = 2;

/// One captured local RGBA8 camera frame ready for preview and VP8 encoding.
#[derive(Clone, PartialEq, Eq)]
pub struct RawVideoFrame {
    /// Even frame width in pixels.
    pub width: u32,
    /// Even frame height in pixels.
    pub height: u32,
    /// Packed row-major RGBA8 bytes (`width * height * 4`).
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for RawVideoFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RawVideoFrame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("rgba_bytes", &self.rgba.len())
            .finish()
    }
}

/// Enumerates locally attached webcams without failing on headless or permission-restricted hosts.
#[must_use]
pub fn list_camera_devices() -> Vec<CameraDeviceInfo> {
    match nokhwa::query(ApiBackend::Auto) {
        Ok(infos) => infos
            .into_iter()
            .enumerate()
            .map(|(idx, info)| CameraDeviceInfo {
                name: info.human_name(),
                is_default: idx == 0,
            })
            .collect(),
        Err(err) => {
            debug!(error = %err, "camera enumeration unavailable");
            Vec::new()
        }
    }
}

/// Live OS webcam capture pipeline running on a dedicated thread; drops cleanly on stop/mute.
pub struct CameraPipeline {
    status: CameraDeviceStatus,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    rx: mpsc::Receiver<RawVideoFrame>,
}

impl std::fmt::Debug for CameraPipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CameraPipeline")
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

impl CameraPipeline {
    /// Opens the preferred (or default) webcam and starts capturing frames off-thread.
    ///
    /// Never fails fatally: returns `CameraDeviceStatus::Unavailable` if no camera can be opened.
    #[must_use]
    pub fn open(preferred_name: Option<&str>) -> Self {
        let (tx, rx) = mpsc::channel(CAPTURE_QUEUE_CAP);
        let stop = Arc::new(AtomicBool::new(false));

        let infos = match nokhwa::query(ApiBackend::Auto) {
            Ok(infos) if !infos.is_empty() => infos,
            Ok(_) => {
                return Self::unavailable("no camera device detected".to_owned(), stop, rx);
            }
            Err(err) => {
                warn!(error = %err, "camera query failed");
                return Self::unavailable(err.to_string(), stop, rx);
            }
        };

        let selected = select_camera_info(&infos, preferred_name);
        let cam_name = selected.human_name();
        let index = selected.index().clone();

        // Validate opening the camera synchronously so callers get immediate status feedback,
        // then move the capture loop onto a dedicated OS thread.
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
        let stop_bg = Arc::clone(&stop);
        let name_bg = cam_name.clone();
        let spawned = thread::Builder::new()
            .name("kerm-meet-camera".to_owned())
            .spawn(move || run_capture_thread(&index, &name_bg, &stop_bg, &ready_tx, &tx));

        let Ok(handle) = spawned else {
            return Self::unavailable("failed to spawn camera thread".to_owned(), stop, rx);
        };

        match ready_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(())) => {
                info!(camera = %cam_name, "local webcam capture started");
                Self {
                    status: CameraDeviceStatus::Active { name: cam_name },
                    stop,
                    handle: Some(handle),
                    rx,
                }
            }
            Ok(Err(reason)) => {
                stop.store(true, Ordering::Relaxed);
                if handle.join().is_err() {
                    warn!("camera thread panicked during startup failure");
                }
                Self::unavailable(reason, stop, rx)
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                Self::unavailable("camera open timed out".to_owned(), stop, rx)
            }
        }
    }

    /// Returns current webcam hardware availability status.
    #[must_use]
    pub const fn status(&self) -> &CameraDeviceStatus {
        &self.status
    }

    /// Receives the next captured RGBA frame asynchronously.
    pub async fn recv(&mut self) -> Option<RawVideoFrame> {
        self.rx.recv().await
    }

    const fn unavailable(
        reason: String,
        stop: Arc<AtomicBool>,
        rx: mpsc::Receiver<RawVideoFrame>,
    ) -> Self {
        Self {
            status: CameraDeviceStatus::Unavailable { reason },
            stop,
            handle: None,
            rx,
        }
    }

    #[cfg(test)]
    pub(crate) fn active_for_test(name: String) -> (Self, mpsc::Sender<RawVideoFrame>) {
        let (tx, rx) = mpsc::channel(CAPTURE_QUEUE_CAP);
        let pipeline = Self {
            status: CameraDeviceStatus::Active { name },
            stop: Arc::new(AtomicBool::new(false)),
            handle: None,
            rx,
        };
        (pipeline, tx)
    }

    #[cfg(test)]
    pub(crate) fn unavailable_for_test(reason: String) -> Self {
        let (_tx, rx) = mpsc::channel(CAPTURE_QUEUE_CAP);
        Self::unavailable(reason, Arc::new(AtomicBool::new(false)), rx)
    }
}

impl Drop for CameraPipeline {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take()
            && handle.join().is_err()
        {
            warn!("camera capture thread panicked on shutdown");
        }
    }
}

fn select_camera_info<'a>(infos: &'a [CameraInfo], preferred: Option<&str>) -> &'a CameraInfo {
    if let Some(name) = preferred
        && let Some(found) = infos.iter().find(|c| c.human_name() == name)
    {
        return found;
    }
    &infos[0]
}

fn open_nokhwa_camera(index: &nokhwa::utils::CameraIndex) -> Result<Camera, String> {
    let preferred_fmt = RequestedFormat::new::<nokhwa::pixel_format::RgbFormat>(
        RequestedFormatType::Closest(CameraFormat::new(
            Resolution::new(TARGET_CAM_MAX_WIDTH, TARGET_CAM_MAX_HEIGHT),
            FrameFormat::MJPEG,
            TARGET_CAM_FPS,
        )),
    );
    let mut cam = Camera::new(index.clone(), preferred_fmt)
        .or_else(|_| {
            let fallback = RequestedFormat::new::<nokhwa::pixel_format::RgbFormat>(
                RequestedFormatType::AbsoluteHighestFrameRate,
            );
            Camera::new(index.clone(), fallback)
        })
        .map_err(|err| format!("camera open failed: {err}"))?;
    cam.open_stream()
        .map_err(|err| format!("camera stream failed: {err}"))?;
    Ok(cam)
}

fn run_capture_thread(
    index: &nokhwa::utils::CameraIndex,
    cam_name: &str,
    stop: &AtomicBool,
    ready_tx: &std::sync::mpsc::SyncSender<Result<(), String>>,
    frame_tx: &mpsc::Sender<RawVideoFrame>,
) {
    let mut cam = match open_nokhwa_camera(index) {
        Ok(cam) => {
            if ready_tx.send(Ok(())).is_err() {
                debug!("camera open caller dropped before ready signal");
                return;
            }
            cam
        }
        Err(reason) => {
            warn!(camera = %cam_name, error = %reason, "failed to start webcam");
            if ready_tx.send(Err(reason)).is_err() {
                debug!("camera open caller dropped before error signal");
            }
            return;
        }
    };

    capture_loop(&mut cam, stop, frame_tx);
    if let Err(err) = cam.stop_stream() {
        debug!(camera = %cam_name, error = %err, "camera stop_stream error");
    }
    info!(camera = %cam_name, "local webcam capture stopped");
}

fn capture_loop(cam: &mut Camera, stop: &AtomicBool, frame_tx: &mpsc::Sender<RawVideoFrame>) {
    let mut resizer = Resizer::new();
    let mut last_emit = Instant::now()
        .checked_sub(FRAME_PACING)
        .unwrap_or_else(Instant::now);
    while !stop.load(Ordering::Relaxed) && !frame_tx.is_closed() {
        let now = Instant::now();
        if let Some(remaining) = FRAME_PACING.checked_sub(now.saturating_duration_since(last_emit))
        {
            thread::sleep(remaining.min(Duration::from_millis(15)));
            continue;
        }
        if let Some(frame) = capture_one_frame(cam, &mut resizer) {
            last_emit = Instant::now();
            if frame_tx.try_send(frame).is_err() {
                // Drop frame if consumer is busy; never block capture thread.
            }
        } else {
            thread::sleep(Duration::from_millis(15));
        }
    }
}

fn capture_one_frame(cam: &mut Camera, resizer: &mut Resizer) -> Option<RawVideoFrame> {
    let buffer = match cam.frame() {
        Ok(buf) => buf,
        Err(err) => {
            debug!(error = %err, "camera frame read failed");
            return None;
        }
    };
    let res = buffer.resolution();
    let (w, h, rgba) = decode_buffer_to_rgba(
        buffer.buffer(),
        res.width(),
        res.height(),
        buffer.source_frame_format(),
    )?;
    let (out_w, out_h, scaled) = downscale_rgba_even_with(
        resizer,
        &rgba,
        (w, h),
        (TARGET_CAM_MAX_WIDTH, TARGET_CAM_MAX_HEIGHT),
    )?;
    Some(RawVideoFrame {
        width: out_w,
        height: out_h,
        rgba: scaled,
    })
}
