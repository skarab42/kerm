//! Local webcam capture and off-thread VP8 encode lifecycle for [`crate::session`].

use std::future::pending;

use tokio::sync::{mpsc, oneshot};
use tracing::debug;

use crate::{
    camera::{CameraPipeline, RawVideoFrame},
    types::{CameraDeviceStatus, VoiceEvent},
    video::{DecodedVideoFrame, encode_worker::VideoEncodeWorker},
};

struct PendingCameraOpen {
    generation: u64,
    rx: oneshot::Receiver<CameraPipeline>,
}

/// Owns the optional live [`CameraPipeline`] and [`VideoEncodeWorker`] for outbound video.
pub(super) struct CameraTxState {
    preferred_device: Option<String>,
    muted: bool,
    open_generation: u64,
    pending_open: Option<PendingCameraOpen>,
    camera: Option<CameraPipeline>,
    encoder: Option<VideoEncodeWorker>,
}

/// Event emitted by [`CameraTxState::next_event`].
pub(super) enum CameraTxEvent {
    OpenCompleted(CameraDeviceStatus),
    RawFrame(Option<RawVideoFrame>),
    EncodedVp8(Option<Vec<u8>>),
}

enum SelectOutcome {
    OpenFinished(u64, Result<CameraPipeline, oneshot::error::RecvError>),
    EncodedVp8(Option<Vec<u8>>),
    RawFrame(Option<RawVideoFrame>),
}

impl CameraTxState {
    /// Creates an idle camera TX controller initialized from session config.
    pub(super) const fn new(preferred_device: Option<String>) -> Self {
        Self {
            preferred_device,
            muted: true,
            open_generation: 0,
            pending_open: None,
            camera: None,
            encoder: None,
        }
    }

    /// Starts or stops local webcam capture off-thread; returns `Some(Idle)` immediately on mute.
    pub(super) fn set_muted(&mut self, muted: bool) -> Option<CameraDeviceStatus> {
        self.muted = muted;
        if muted {
            self.stop();
            return Some(CameraDeviceStatus::Idle);
        }
        self.spawn_camera_open();
        None
    }

    /// Updates preferred camera device name; restarts capture asynchronously if currently unmuted.
    pub(super) fn select_camera(&mut self, device: Option<String>) {
        self.preferred_device = device;
        if !self.muted {
            self.spawn_camera_open();
        }
    }

    /// Returns `true` when capture and VP8 encoding are actively running.
    pub(super) const fn is_active(&self) -> bool {
        self.camera.is_some() && self.encoder.is_some()
    }

    /// Signals the VP8 encode worker to emit a keyframe on the next frame (RTCP PLI/FIR).
    pub(super) fn request_keyframe(&self) {
        if let Some(enc) = self.encoder.as_ref() {
            enc.request_keyframe();
        }
    }

    #[cfg(test)]
    pub(super) const fn active_for_test(
        camera: CameraPipeline,
        encoder: VideoEncodeWorker,
    ) -> Self {
        Self {
            preferred_device: None,
            muted: false,
            open_generation: 1,
            pending_open: None,
            camera: Some(camera),
            encoder: Some(encoder),
        }
    }

    #[cfg(test)]
    pub(super) fn is_keyframe_requested_for_test(&self) -> bool {
        self.encoder
            .as_ref()
            .is_some_and(VideoEncodeWorker::is_keyframe_requested)
    }

    /// Stops any active or pending capture/encode pipeline without blocking the Tokio runtime.
    pub(super) fn stop(&mut self) {
        self.open_generation = self.open_generation.wrapping_add(1);
        self.pending_open = None;
        drop_pipeline_async(self.camera.take(), self.encoder.take());
    }

    /// Awaits the next camera open completion, encoded VP8 payload, or captured RGBA frame.
    pub(super) async fn next_event(&mut self) -> CameraTxEvent {
        loop {
            let outcome = self.poll_sources().await;
            if let Some(event) = self.apply_outcome(outcome) {
                return event;
            }
        }
    }

    /// Forwards a captured RGBA frame to local preview (best-effort) and the off-thread encoder.
    pub(super) fn handle_raw_frame(
        &self,
        frame: RawVideoFrame,
        event_tx: &mpsc::Sender<VoiceEvent>,
    ) {
        // UI preview is best-effort; reserve first so we avoid cloning `frame.rgba` when full/closed.
        if let Ok(permit) = event_tx.try_reserve() {
            permit.send(VoiceEvent::LocalVideoFrame(DecodedVideoFrame {
                endpoint_id: String::new(),
                width: frame.width,
                height: frame.height,
                rgba: frame.rgba.clone(),
            }));
        }
        if let Some(enc) = self.encoder.as_ref() {
            enc.submit(frame);
        }
    }

    fn spawn_camera_open(&mut self) {
        self.stop();
        let generation = self.open_generation;
        let preferred = self.preferred_device.clone();
        let (tx, rx) = oneshot::channel();
        drop(tokio::task::spawn_blocking(move || {
            let pipeline = CameraPipeline::open(preferred.as_deref());
            if tx.send(pipeline).is_err() {
                // Superseded open: `pipeline` is returned in `Err` and dropped on this blocking thread.
                debug!(generation, "discarding superseded camera open result");
            }
        }));
        self.pending_open = Some(PendingCameraOpen { generation, rx });
    }

    async fn poll_sources(&mut self) -> SelectOutcome {
        let open = &mut self.pending_open;
        let enc = &mut self.encoder;
        let cam = &mut self.camera;
        tokio::select! {
            biased;
            res = async {
                match open.as_mut() {
                    Some(pending_open) => (&mut pending_open.rx).await,
                    None => pending().await,
                }
            } => {
                let generation = open.take().map_or(0, |pending_open| pending_open.generation);
                SelectOutcome::OpenFinished(generation, res)
            }
            vp8 = async {
                match enc.as_mut() {
                    Some(worker) => worker.recv().await,
                    None => pending().await,
                }
            } => SelectOutcome::EncodedVp8(vp8),
            raw = async {
                match cam.as_mut() {
                    Some(pipeline) => pipeline.recv().await,
                    None => pending().await,
                }
            } => SelectOutcome::RawFrame(raw),
        }
    }

    fn apply_outcome(&mut self, outcome: SelectOutcome) -> Option<CameraTxEvent> {
        match outcome {
            SelectOutcome::OpenFinished(generation, Ok(pipeline)) => self
                .complete_open(generation, pipeline)
                .map(CameraTxEvent::OpenCompleted),
            SelectOutcome::OpenFinished(generation, Err(_)) => {
                if self.muted || generation != self.open_generation {
                    return None;
                }
                self.muted = true;
                Some(CameraTxEvent::OpenCompleted(
                    CameraDeviceStatus::Unavailable {
                        reason: "camera open task failed".to_owned(),
                    },
                ))
            }
            SelectOutcome::EncodedVp8(vp8) => {
                if vp8.is_none() {
                    self.muted = true;
                    self.stop();
                }
                Some(CameraTxEvent::EncodedVp8(vp8))
            }
            SelectOutcome::RawFrame(raw) => {
                if raw.is_none() {
                    self.muted = true;
                    self.stop();
                }
                Some(CameraTxEvent::RawFrame(raw))
            }
        }
    }

    fn complete_open(
        &mut self,
        generation: u64,
        pipeline: CameraPipeline,
    ) -> Option<CameraDeviceStatus> {
        if self.muted || generation != self.open_generation {
            drop_pipeline_async(Some(pipeline), None);
            return None;
        }
        let status = pipeline.status().clone();
        if !matches!(status, CameraDeviceStatus::Active { .. }) {
            drop_pipeline_async(Some(pipeline), None);
            self.muted = true;
            return Some(status);
        }
        match VideoEncodeWorker::spawn() {
            Ok(encoder) => {
                self.camera = Some(pipeline);
                self.encoder = Some(encoder);
                Some(status)
            }
            Err(reason) => {
                drop_pipeline_async(Some(pipeline), None);
                self.muted = true;
                Some(CameraDeviceStatus::Unavailable { reason })
            }
        }
    }
}

impl Drop for CameraTxState {
    fn drop(&mut self) {
        let camera = self.camera.take();
        let encoder = self.encoder.take();
        drop_pipeline_async(camera, encoder);
    }
}

fn drop_pipeline_async(camera: Option<CameraPipeline>, encoder: Option<VideoEncodeWorker>) {
    if (camera.is_some() || encoder.is_some())
        && let Ok(handle) = tokio::runtime::Handle::try_current()
    {
        drop(handle.spawn_blocking(move || {
            drop(camera);
            drop(encoder);
        }));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::oneshot;

    use super::{CameraTxEvent, CameraTxState, PendingCameraOpen};
    use crate::{
        camera::CameraPipeline, types::CameraDeviceStatus, video::encode_worker::VideoEncodeWorker,
    };

    #[tokio::test]
    async fn closed_encoder_channel_clears_encoder_and_does_not_spin() {
        let mut camera_tx = CameraTxState {
            preferred_device: None,
            muted: false,
            open_generation: 1,
            pending_open: None,
            camera: None,
            encoder: Some(VideoEncodeWorker::with_closed_output_for_test()),
        };

        let first = tokio::time::timeout(Duration::from_millis(50), camera_tx.next_event()).await;
        assert!(
            matches!(first, Ok(CameraTxEvent::EncodedVp8(None))),
            "first poll must surface EncodedVp8(None)"
        );
        assert!(camera_tx.encoder.is_none(), "encoder must be cleared");
        assert!(
            camera_tx.camera.is_none(),
            "camera pipeline must be cleared"
        );
        assert!(camera_tx.muted, "camera_tx must transition to muted");
        assert!(!camera_tx.is_active(), "camera_tx must no longer be active");

        let second = tokio::time::timeout(Duration::from_millis(50), camera_tx.next_event()).await;
        assert!(
            second.is_err(),
            "next_event must remain pending instead of re-firing EncodedVp8(None)"
        );
    }

    #[tokio::test]
    async fn superseded_camera_open_is_discarded_when_muted_before_completion() {
        let (tx, rx) = oneshot::channel();
        let mut camera_tx = CameraTxState {
            preferred_device: None,
            muted: false,
            open_generation: 1,
            pending_open: Some(PendingCameraOpen { generation: 1, rx }),
            camera: None,
            encoder: None,
        };

        let status = camera_tx.set_muted(true);
        assert_eq!(status, Some(CameraDeviceStatus::Idle));
        assert_eq!(camera_tx.open_generation, 2);
        assert!(camera_tx.pending_open.is_none());

        let (pipeline, _frame_tx) = CameraPipeline::active_for_test("Cam A".to_owned());
        assert!(
            tx.send(pipeline).is_err(),
            "superseded oneshot receiver must already be dropped"
        );
        assert!(!camera_tx.is_active());
    }

    #[tokio::test]
    async fn stale_generation_open_in_next_event_is_ignored() {
        let (tx, rx) = oneshot::channel();
        let mut camera_tx = CameraTxState {
            preferred_device: None,
            muted: false,
            open_generation: 2,
            pending_open: Some(PendingCameraOpen { generation: 1, rx }),
            camera: None,
            encoder: None,
        };

        let (pipeline, _frame_tx) = CameraPipeline::active_for_test("Stale Cam".to_owned());
        assert!(tx.send(pipeline).is_ok());

        let res = tokio::time::timeout(Duration::from_millis(50), camera_tx.next_event()).await;
        assert!(
            res.is_err(),
            "stale open result must be discarded without emitting OpenCompleted"
        );
        assert!(!camera_tx.is_active());
        assert!(camera_tx.camera.is_none());
        assert!(camera_tx.encoder.is_none());
    }

    #[tokio::test]
    async fn matching_generation_active_open_activates_pipeline() {
        let (tx, rx) = oneshot::channel();
        let mut camera_tx = CameraTxState {
            preferred_device: None,
            muted: false,
            open_generation: 1,
            pending_open: Some(PendingCameraOpen { generation: 1, rx }),
            camera: None,
            encoder: None,
        };

        let (pipeline, _frame_tx) = CameraPipeline::active_for_test("Live Cam".to_owned());
        assert!(tx.send(pipeline).is_ok());

        let res = tokio::time::timeout(Duration::from_secs(2), camera_tx.next_event()).await;
        assert!(matches!(
            res,
            Ok(CameraTxEvent::OpenCompleted(CameraDeviceStatus::Active { ref name }))
                if name == "Live Cam"
        ));
        assert!(camera_tx.is_active());
        camera_tx.stop();
        assert!(!camera_tx.is_active());
    }

    #[tokio::test]
    async fn matching_generation_unavailable_open_mutes_and_reports_unavailable() {
        let (tx, rx) = oneshot::channel();
        let mut camera_tx = CameraTxState {
            preferred_device: None,
            muted: false,
            open_generation: 1,
            pending_open: Some(PendingCameraOpen { generation: 1, rx }),
            camera: None,
            encoder: None,
        };

        let pipeline = CameraPipeline::unavailable_for_test("no camera".to_owned());
        assert!(tx.send(pipeline).is_ok());

        let res = tokio::time::timeout(Duration::from_millis(50), camera_tx.next_event()).await;
        assert!(matches!(
            res,
            Ok(CameraTxEvent::OpenCompleted(CameraDeviceStatus::Unavailable { ref reason }))
                if reason == "no camera"
        ));
        assert!(camera_tx.muted);
        assert!(!camera_tx.is_active());
    }

    #[tokio::test]
    async fn request_keyframe_propagates_to_active_encoder()
    -> Result<(), Box<dyn std::error::Error>> {
        let (pipeline, _frame_tx) = CameraPipeline::active_for_test("Cam KF".to_owned());
        let encoder = VideoEncodeWorker::spawn()?;
        let mut camera_tx = CameraTxState::active_for_test(pipeline, encoder);
        let (event_tx, _event_rx) = tokio::sync::mpsc::channel(4);
        let frame = crate::camera::RawVideoFrame {
            width: 32,
            height: 32,
            rgba: [64_u8, 128, 192, 255].repeat(32 * 32),
        };

        // Frame 1: initial keyframe.
        camera_tx.handle_raw_frame(frame.clone(), &event_tx);
        let CameraTxEvent::EncodedVp8(Some(first)) =
            tokio::time::timeout(Duration::from_secs(2), camera_tx.next_event()).await?
        else {
            return Err("expected first encoded VP8 frame".into());
        };
        assert_eq!(first[0] & 0x01, 0, "first frame must be keyframe");

        // Frame 2: interframe.
        camera_tx.handle_raw_frame(frame.clone(), &event_tx);
        let CameraTxEvent::EncodedVp8(Some(second)) =
            tokio::time::timeout(Duration::from_secs(2), camera_tx.next_event()).await?
        else {
            return Err("expected second encoded VP8 frame".into());
        };
        assert_eq!(second[0] & 0x01, 1, "second frame must be interframe");

        // Request keyframe via CameraTxState and verify frame 3 is a keyframe.
        camera_tx.request_keyframe();
        camera_tx.handle_raw_frame(frame, &event_tx);
        let CameraTxEvent::EncodedVp8(Some(third)) =
            tokio::time::timeout(Duration::from_secs(2), camera_tx.next_event()).await?
        else {
            return Err("expected third encoded VP8 frame".into());
        };
        assert_eq!(third[0] & 0x01, 0, "requested frame must be keyframe");

        camera_tx.stop();
        Ok(())
    }
}
