//! Off-thread VP8 encode worker so outbound video encoding never stalls the 20 ms audio loop.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self as std_mpsc, SyncSender},
    },
    thread::{self, JoinHandle},
};

use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::encode::Vp8VideoEncoder;
use crate::camera::RawVideoFrame;

const ENCODE_INPUT_CAP: usize = 2;
const ENCODE_OUTPUT_CAP: usize = 4;

/// Dedicated OS-thread VP8 encoder fed best-effort RGBA frames and emitting raw VP8 payloads.
pub(crate) struct VideoEncodeWorker {
    input_tx: Option<SyncSender<RawVideoFrame>>,
    output_rx: mpsc::Receiver<Vec<u8>>,
    keyframe_requested: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl VideoEncodeWorker {
    /// Spawns a background VP8 encode thread.
    pub(crate) fn spawn() -> Result<Self, String> {
        let (input_tx, input_rx) = std_mpsc::sync_channel::<RawVideoFrame>(ENCODE_INPUT_CAP);
        let (output_tx, output_rx) = mpsc::channel::<Vec<u8>>(ENCODE_OUTPUT_CAP);
        let keyframe_requested = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let kf_bg = Arc::clone(&keyframe_requested);
        let stop_bg = Arc::clone(&stop);

        let handle = thread::Builder::new()
            .name("kerm-meet-vp8-enc".to_owned())
            .spawn(move || encode_loop(&input_rx, &output_tx, &kf_bg, &stop_bg))
            .map_err(|err| {
                warn!(error = %err, "failed to spawn VP8 encode worker thread");
                format!("failed to spawn VP8 encode worker: {err}")
            })?;

        Ok(Self {
            input_tx: Some(input_tx),
            output_rx,
            keyframe_requested,
            stop,
            handle: Some(handle),
        })
    }

    #[cfg(test)]
    pub(crate) fn with_closed_output_for_test() -> Self {
        let (_output_tx, output_rx) = mpsc::channel::<Vec<u8>>(1);
        Self {
            input_tx: None,
            output_rx,
            keyframe_requested: Arc::new(AtomicBool::new(false)),
            stop: Arc::new(AtomicBool::new(false)),
            handle: None,
        }
    }

    /// Submits one raw RGBA frame best-effort (drops if the worker is busy).
    pub(crate) fn submit(&self, frame: RawVideoFrame) {
        if let Some(tx) = &self.input_tx
            && tx.try_send(frame).is_err()
        {
            // Backpressure: drop frame rather than stalling capture or audio.
        }
    }

    #[cfg(test)]
    pub(crate) fn is_keyframe_requested(&self) -> bool {
        self.keyframe_requested.load(Ordering::Relaxed)
    }

    /// Signals the encoder to emit a VP8 keyframe on the next frame (RTCP PLI/FIR).
    pub(crate) fn request_keyframe(&self) {
        self.keyframe_requested.store(true, Ordering::Relaxed);
    }

    /// Receives the next encoded VP8 frame asynchronously.
    pub(crate) async fn recv(&mut self) -> Option<Vec<u8>> {
        self.output_rx.recv().await
    }
}

impl Drop for VideoEncodeWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        drop(self.input_tx.take());
        if let Some(handle) = self.handle.take()
            && handle.join().is_err()
        {
            warn!("VP8 encode worker thread panicked on shutdown");
        }
    }
}

fn encode_loop(
    input_rx: &std_mpsc::Receiver<RawVideoFrame>,
    output_tx: &mpsc::Sender<Vec<u8>>,
    keyframe_requested: &AtomicBool,
    stop: &AtomicBool,
) {
    let mut encoder = Vp8VideoEncoder::default();
    while !stop.load(Ordering::Acquire) {
        let Ok(frame) = input_rx.recv() else {
            break;
        };
        if stop.load(Ordering::Acquire) {
            break;
        }
        let force_kf = keyframe_requested.swap(false, Ordering::Relaxed);
        let result = encoder.encode_rgba(&frame.rgba, frame.width, frame.height, force_kf);
        handle_encode_result(result, force_kf, output_tx, keyframe_requested);
    }
}

fn handle_encode_result(
    result: Result<Option<Vec<u8>>, crate::error::MeetMediaError>,
    force_kf: bool,
    output_tx: &mpsc::Sender<Vec<u8>>,
    keyframe_requested: &AtomicBool,
) {
    match result {
        Ok(Some(vp8)) => {
            if output_tx.try_send(vp8).is_err() {
                // Drop frame if RTP loop is behind; request keyframe to keep decoder in sync.
                keyframe_requested.store(true, Ordering::Relaxed);
            }
        }
        Ok(None) => {
            if force_kf {
                keyframe_requested.store(true, Ordering::Relaxed);
            }
        }
        Err(err) => {
            if force_kf {
                keyframe_requested.store(true, Ordering::Relaxed);
            }
            debug!(error = %err, "off-thread VP8 encode failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            mpsc as std_mpsc,
        },
        time::Duration,
    };

    use tokio::sync::mpsc;

    use super::{VideoEncodeWorker, encode_loop, handle_encode_result};
    use crate::camera::RawVideoFrame;

    fn sample_frame() -> RawVideoFrame {
        RawVideoFrame {
            width: 32,
            height: 32,
            rgba: [64_u8, 128, 192, 255].repeat(32 * 32),
        }
    }

    #[tokio::test]
    async fn encodes_frames_off_thread_and_honors_keyframe_requests()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut worker = VideoEncodeWorker::spawn()?;
        let frame = sample_frame();

        worker.submit(frame.clone());
        let first = tokio::time::timeout(Duration::from_secs(2), worker.recv())
            .await?
            .ok_or("expected first encoded VP8 frame")?;
        assert_eq!(first[0] & 0x01, 0, "first frame must be keyframe");

        worker.request_keyframe();
        worker.submit(frame);
        let second = tokio::time::timeout(Duration::from_secs(2), worker.recv())
            .await?
            .ok_or("expected second encoded VP8 frame")?;
        assert_eq!(second[0] & 0x01, 0, "requested frame must be keyframe");
        Ok(())
    }

    #[test]
    fn encode_loop_skips_queued_frames_when_stop_is_set() {
        let (input_tx, input_rx) = std_mpsc::sync_channel(2);
        let (output_tx, mut output_rx) = mpsc::channel(4);
        let kf = AtomicBool::new(true);
        let stop = AtomicBool::new(true);

        assert!(input_tx.try_send(sample_frame()).is_ok());
        assert!(input_tx.try_send(sample_frame()).is_ok());

        encode_loop(&input_rx, &output_tx, &kf, &stop);

        assert!(
            output_rx.try_recv().is_err(),
            "queued frames must be skipped once stop flag is set"
        );
    }

    #[test]
    fn encode_loop_restores_keyframe_request_after_failed_encode()
    -> Result<(), Box<dyn std::error::Error>> {
        let valid = sample_frame();
        let invalid = RawVideoFrame {
            width: 3,
            height: 3,
            rgba: vec![0_u8; 3 * 3 * 4],
        };

        let mut worker = VideoEncodeWorker::spawn()?;
        worker.submit(valid.clone());
        let f1 = worker
            .output_rx
            .blocking_recv()
            .ok_or("expected worker frame 1")?;
        assert_eq!(f1[0] & 0x01, 0, "worker frame 1 must be keyframe");

        worker.submit(valid.clone());
        let f2 = worker
            .output_rx
            .blocking_recv()
            .ok_or("expected worker frame 2")?;
        assert_eq!(f2[0] & 0x01, 1, "worker frame 2 must be interframe");

        worker.request_keyframe();
        worker.submit(invalid);
        worker.submit(valid);
        let f3 = worker
            .output_rx
            .blocking_recv()
            .ok_or("expected worker frame 3 after invalid frame")?;
        assert_eq!(
            f3[0] & 0x01,
            0,
            "forced keyframe must be preserved across a failed encode"
        );
        Ok(())
    }

    #[test]
    fn handle_encode_result_restores_keyframe_request_on_skipped_or_failed_frame() {
        let (output_tx, _output_rx) = mpsc::channel(2);
        let kf = AtomicBool::new(false);

        handle_encode_result(Ok(None), false, &output_tx, &kf);
        assert!(
            !kf.load(Ordering::Relaxed),
            "unforced skipped frame must not set keyframe_requested"
        );

        handle_encode_result(Ok(None), true, &output_tx, &kf);
        assert!(
            kf.load(Ordering::Relaxed),
            "forced skipped frame (Ok(None)) must restore keyframe_requested"
        );

        kf.store(false, Ordering::Relaxed);
        handle_encode_result(
            Err(crate::error::MeetMediaError::Codec("boom".to_owned())),
            true,
            &output_tx,
            &kf,
        );
        assert!(
            kf.load(Ordering::Relaxed),
            "forced failed frame (Err) must restore keyframe_requested"
        );
    }
}
