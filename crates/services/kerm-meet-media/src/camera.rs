//! Cross-platform webcam discovery and capture pipeline (`nokhwa`) with graceful headless fallback.

mod discovery;
mod pixel;
mod preview;
#[cfg(test)]
mod tests;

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
        ApiBackend, CameraFormat, FrameFormat, RequestedFormat, RequestedFormatType, Resolution,
    },
};
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use self::{
    discovery::{
        CameraCandidate, format_camera_entries, open_first_working_camera, order_camera_candidates,
    },
    pixel::{decode_buffer_to_rgba, downscale_rgba_even_with},
};
pub use self::{pixel::downscale_rgba_even, preview::LocalCameraPreview};
use crate::{
    types::{CameraDeviceInfo, CameraDeviceStatus},
    video::{DEFAULT_VIDEO_FPS, DecodedVideoFrame},
};

/// Maximum encoded/preview width for local webcam capture (540p 16:9).
pub const TARGET_CAM_MAX_WIDTH: u32 = 960;

/// Maximum encoded/preview height for local webcam capture (540p 16:9).
pub const TARGET_CAM_MAX_HEIGHT: u32 = 540;

pub(crate) const FRAME_PACING: Duration = Duration::from_millis(1_000 / DEFAULT_VIDEO_FPS as u64);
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

impl RawVideoFrame {
    /// Consumes this captured RGBA frame as a local-preview [`DecodedVideoFrame`].
    #[must_use]
    pub fn into_local_preview(self) -> DecodedVideoFrame {
        DecodedVideoFrame {
            endpoint_id: String::new(),
            width: self.width,
            height: self.height,
            rgba: self.rgba,
        }
    }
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
        Ok(infos) => format_camera_entries(infos)
            .into_iter()
            .enumerate()
            .map(|(idx, candidate)| CameraDeviceInfo {
                name: candidate.display_name,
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

        let candidates = order_camera_candidates(format_camera_entries(infos), preferred_name);

        // Validate opening the camera synchronously so callers get immediate status feedback,
        // then move the capture loop onto a dedicated OS thread.
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<String, String>>(1);
        let stop_bg = Arc::clone(&stop);
        let spawned = thread::Builder::new()
            .name("kerm-meet-camera".to_owned())
            .spawn(move || run_capture_thread(&candidates, &stop_bg, &ready_tx, &tx));

        let handle = match spawned {
            Ok(handle) => handle,
            Err(err) => {
                warn!(error = %err, "failed to spawn camera thread");
                return Self::unavailable("failed to spawn camera thread".to_owned(), stop, rx);
            }
        };

        Self::await_startup_ready(&ready_rx, Duration::from_secs(3), stop, handle, rx)
    }

    pub(crate) fn await_startup_ready(
        ready_rx: &std::sync::mpsc::Receiver<Result<String, String>>,
        timeout: Duration,
        stop: Arc<AtomicBool>,
        handle: JoinHandle<()>,
        rx: mpsc::Receiver<RawVideoFrame>,
    ) -> Self {
        match ready_rx.recv_timeout(timeout) {
            Ok(Ok(cam_name)) => {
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
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                warn!("camera open timed out");
                stop.store(true, Ordering::Relaxed);
                Self::unavailable("camera open timed out".to_owned(), stop, rx)
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                warn!("camera worker exited unexpectedly before reporting readiness");
                stop.store(true, Ordering::Relaxed);
                if handle.join().is_err() {
                    warn!("camera thread panicked during startup");
                }
                Self::unavailable("camera worker exited unexpectedly".to_owned(), stop, rx)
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
    pub(crate) fn active_with_release_flag_for_test(
        name: String,
        released: Arc<AtomicBool>,
    ) -> (Self, mpsc::Sender<RawVideoFrame>) {
        let (tx, rx) = mpsc::channel(CAPTURE_QUEUE_CAP);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(5));
            }
            released.store(true, Ordering::Release);
        });
        let pipeline = Self {
            status: CameraDeviceStatus::Active { name },
            stop,
            handle: Some(handle),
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

fn open_nokhwa_camera(index: &nokhwa::utils::CameraIndex) -> Result<Camera, String> {
    let preferred_fmt = RequestedFormat::new::<nokhwa::pixel_format::RgbFormat>(
        RequestedFormatType::Closest(CameraFormat::new(
            Resolution::new(TARGET_CAM_MAX_WIDTH, TARGET_CAM_MAX_HEIGHT),
            FrameFormat::MJPEG,
            DEFAULT_VIDEO_FPS,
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
    candidates: &[CameraCandidate],
    stop: &AtomicBool,
    ready_tx: &std::sync::mpsc::SyncSender<Result<String, String>>,
    frame_tx: &mpsc::Sender<RawVideoFrame>,
) {
    let (cam_name, mut cam) = match open_first_working_camera(candidates, stop, open_nokhwa_camera)
    {
        Ok((name, cam)) => {
            if ready_tx.send(Ok(name.clone())).is_err() {
                debug!("camera open caller dropped before ready signal");
                return;
            }
            (name, cam)
        }
        Err(reason) => {
            warn!(
                candidates = candidates.len(),
                error = %reason,
                "failed to start webcam"
            );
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
