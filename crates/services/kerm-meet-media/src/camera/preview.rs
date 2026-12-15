//! Standalone local webcam preview lifecycle for solo rooms before a `WebRTC` session starts.

use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};
use tracing::debug;

use super::{CameraPipeline, RawVideoFrame};
use crate::{
    session::emit_voice_event,
    types::{CameraDeviceStatus, VoiceEvent},
};

/// Off-thread local webcam preview handle with deterministic OS camera release on [`Self::stop`].
pub struct LocalCameraPreview {
    stop_tx: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for LocalCameraPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalCameraPreview").finish_non_exhaustive()
    }
}

impl LocalCameraPreview {
    /// Opens the preferred (or default) webcam off-thread and emits status/preview events.
    ///
    /// Emits [`VoiceEvent::CameraStatusChanged`] (`Active` or `Unavailable`) and best-effort
    /// [`VoiceEvent::LocalVideoFrame`] updates on `event_tx`.
    #[must_use]
    pub fn start(preferred_device: Option<String>, event_tx: mpsc::Sender<VoiceEvent>) -> Self {
        Self::start_with_opener(
            move || CameraPipeline::open(preferred_device.as_deref()),
            event_tx,
        )
    }

    pub(crate) fn start_with_opener<F>(opener: F, event_tx: mpsc::Sender<VoiceEvent>) -> Self
    where
        F: FnOnce() -> CameraPipeline + Send + 'static,
    {
        let (stop_tx, stop_rx) = oneshot::channel();
        let task = tokio::spawn(run_preview_loop(opener, event_tx, stop_rx));
        Self {
            stop_tx: Some(stop_tx),
            task: Some(task),
        }
    }

    /// Signals capture to stop and awaits deterministic release of the OS camera handle.
    pub async fn stop(mut self) {
        if let Some(stop_tx) = self.stop_tx.take()
            && stop_tx.send(()).is_err()
        {
            debug!("local camera preview already exited before stop signal");
        }
        if let Some(task) = self.task.take()
            && let Err(err) = task.await
        {
            debug!(error = %err, "local camera preview task join error");
        }
    }
}

impl Drop for LocalCameraPreview {
    fn drop(&mut self) {
        if let Some(stop_tx) = self.stop_tx.take()
            && stop_tx.send(()).is_err()
        {
            debug!("local camera preview already exited before drop");
        }
    }
}

enum PreviewStep {
    Frame(RawVideoFrame),
    StreamEnded,
    Stop,
}

async fn run_preview_loop<F>(
    opener: F,
    event_tx: mpsc::Sender<VoiceEvent>,
    mut stop_rx: oneshot::Receiver<()>,
) where
    F: FnOnce() -> CameraPipeline + Send + 'static,
{
    let Some(mut pipeline) = open_camera_cancellable(opener, &event_tx, &mut stop_rx).await else {
        return;
    };

    let status = pipeline.status().clone();
    let is_active = matches!(status, CameraDeviceStatus::Active { .. });
    if send_status_cancellable(&event_tx, status, &mut stop_rx).await && is_active {
        pump_preview_frames(&mut pipeline, &event_tx, &mut stop_rx).await;
    }
    drop_camera_blocking(pipeline).await;
}

async fn open_camera_cancellable<F>(
    opener: F,
    event_tx: &mpsc::Sender<VoiceEvent>,
    stop_rx: &mut oneshot::Receiver<()>,
) -> Option<CameraPipeline>
where
    F: FnOnce() -> CameraPipeline + Send + 'static,
{
    let mut open_task = tokio::task::spawn_blocking(opener);
    let open_result = tokio::select! {
        biased;
        _ = &mut *stop_rx => {
            drain_cancelled_open(open_task).await;
            return None;
        }
        res = &mut open_task => res,
    };
    match open_result {
        Ok(pipeline) => Some(pipeline),
        Err(err) => {
            debug!(error = %err, "camera open task failed");
            report_camera_unavailable(event_tx, "camera open task failed", stop_rx).await;
            None
        }
    }
}

async fn drain_cancelled_open(open_task: JoinHandle<CameraPipeline>) {
    match open_task.await {
        Ok(pipeline) => drop_camera_blocking(pipeline).await,
        Err(err) => debug!(error = %err, "camera open task failed during stop"),
    }
}

async fn pump_preview_frames(
    pipeline: &mut CameraPipeline,
    event_tx: &mpsc::Sender<VoiceEvent>,
    stop_rx: &mut oneshot::Receiver<()>,
) {
    loop {
        let step = tokio::select! {
            biased;
            _ = &mut *stop_rx => PreviewStep::Stop,
            () = event_tx.closed() => PreviewStep::Stop,
            maybe_frame = pipeline.recv() => {
                maybe_frame.map_or(PreviewStep::StreamEnded, PreviewStep::Frame)
            }
        };
        match step {
            PreviewStep::Frame(frame) => {
                if let Ok(permit) = event_tx.try_reserve() {
                    permit.send(VoiceEvent::LocalVideoFrame(frame.into_local_preview()));
                }
            }
            PreviewStep::StreamEnded => {
                report_camera_unavailable(event_tx, "camera stream ended", stop_rx).await;
                break;
            }
            PreviewStep::Stop => break,
        }
    }
}

async fn report_camera_unavailable(
    event_tx: &mpsc::Sender<VoiceEvent>,
    reason: &str,
    stop_rx: &mut oneshot::Receiver<()>,
) {
    let status = CameraDeviceStatus::Unavailable {
        reason: reason.to_owned(),
    };
    let _ = send_status_cancellable(event_tx, status, stop_rx).await;
}

async fn send_status_cancellable(
    event_tx: &mpsc::Sender<VoiceEvent>,
    status: CameraDeviceStatus,
    stop_rx: &mut oneshot::Receiver<()>,
) -> bool {
    let event = VoiceEvent::CameraStatusChanged(status);
    tokio::select! {
        biased;
        _ = stop_rx => false,
        ok = emit_voice_event(event_tx, event) => ok,
    }
}

async fn drop_camera_blocking(pipeline: CameraPipeline) {
    if let Err(err) = tokio::task::spawn_blocking(move || drop(pipeline)).await {
        debug!(error = %err, "camera preview drop task failed");
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };

    use tokio::{sync::mpsc, time::timeout};

    use super::LocalCameraPreview;
    use crate::{
        camera::{CameraPipeline, RawVideoFrame},
        types::{CameraDeviceStatus, VoiceEvent},
    };

    #[tokio::test]
    async fn active_preview_emits_status_and_frames_and_releases_camera_on_stop()
    -> Result<(), Box<dyn std::error::Error>> {
        let released = Arc::new(AtomicBool::new(false));
        let released_bg = Arc::clone(&released);
        let (pipeline, frame_tx) = CameraPipeline::active_with_release_flag_for_test(
            "Preview Cam".to_owned(),
            released_bg,
        );

        let (ev_tx, mut ev_rx) = mpsc::channel(8);
        let preview = LocalCameraPreview::start_with_opener(move || pipeline, ev_tx);

        let first = timeout(Duration::from_secs(2), ev_rx.recv()).await?;
        assert!(matches!(
            first,
            Some(VoiceEvent::CameraStatusChanged(CameraDeviceStatus::Active { ref name }))
                if name == "Preview Cam"
        ));

        frame_tx
            .send(RawVideoFrame {
                width: 4,
                height: 2,
                rgba: vec![42; 4 * 2 * 4],
            })
            .await?;
        let second = timeout(Duration::from_secs(2), ev_rx.recv()).await?;
        assert!(matches!(
            second,
            Some(VoiceEvent::LocalVideoFrame(ref frame))
                if frame.endpoint_id.is_empty() && frame.width == 4 && frame.height == 2
        ));

        assert!(!released.load(Ordering::Acquire));
        preview.stop().await;
        assert!(
            released.load(Ordering::Acquire),
            "stop() must not return until CameraPipeline::drop has released the OS camera"
        );
        Ok(())
    }

    #[tokio::test]
    async fn unavailable_preview_emits_unavailable_and_exits()
    -> Result<(), Box<dyn std::error::Error>> {
        let (ev_tx, mut ev_rx) = mpsc::channel(4);
        let preview = LocalCameraPreview::start_with_opener(
            || CameraPipeline::unavailable_for_test("no webcam".to_owned()),
            ev_tx,
        );

        let event = timeout(Duration::from_secs(2), ev_rx.recv()).await?;
        assert!(matches!(
            event,
            Some(VoiceEvent::CameraStatusChanged(CameraDeviceStatus::Unavailable { ref reason }))
                if reason == "no webcam"
        ));
        preview.stop().await;
        Ok(())
    }

    #[tokio::test]
    async fn stop_during_in_flight_open_waits_for_camera_release()
    -> Result<(), Box<dyn std::error::Error>> {
        let (open_started_tx, open_started_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let (allow_finish_tx, allow_finish_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let released = Arc::new(AtomicBool::new(false));
        let released_bg = Arc::clone(&released);

        let (ev_tx, _ev_rx) = mpsc::channel(4);
        let preview = LocalCameraPreview::start_with_opener(
            move || {
                assert!(open_started_tx.send(()).is_ok());
                assert!(allow_finish_rx.recv().is_ok());
                let (pipeline, _frame_tx) = CameraPipeline::active_with_release_flag_for_test(
                    "Delayed Cam".to_owned(),
                    released_bg,
                );
                pipeline
            },
            ev_tx,
        );

        tokio::task::spawn_blocking(move || open_started_rx.recv()).await??;
        let stop_task = tokio::spawn(preview.stop());
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(
            !stop_task.is_finished(),
            "stop() must wait for in-flight open to release the camera"
        );

        allow_finish_tx.send(())?;
        timeout(Duration::from_secs(2), stop_task).await??;
        assert!(
            released.load(Ordering::Acquire),
            "in-flight opened camera must be dropped before stop() finishes"
        );
        Ok(())
    }

    #[tokio::test]
    async fn stop_does_not_deadlock_when_event_channel_is_full()
    -> Result<(), Box<dyn std::error::Error>> {
        let released = Arc::new(AtomicBool::new(false));
        let released_bg = Arc::clone(&released);
        let (pipeline, frame_tx) = CameraPipeline::active_with_release_flag_for_test(
            "Full Channel Cam".to_owned(),
            released_bg,
        );

        let (ev_tx, _ev_rx) = mpsc::channel(1);
        let preview = LocalCameraPreview::start_with_opener(move || pipeline, ev_tx);

        // Wait until the initial Active status fills the 1-slot channel, then end the stream
        // so the preview task attempts to send `Unavailable` into the full channel.
        tokio::time::sleep(Duration::from_millis(30)).await;
        drop(frame_tx);
        tokio::time::sleep(Duration::from_millis(30)).await;

        timeout(Duration::from_secs(1), preview.stop()).await?;
        assert!(
            released.load(Ordering::Acquire),
            "camera must be released cleanly even when event_tx is full"
        );
        Ok(())
    }
}
