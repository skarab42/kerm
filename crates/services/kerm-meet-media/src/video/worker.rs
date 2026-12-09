//! Off-thread VP8 decode & BT.601 I420→RGBA8 worker decoupled from the 20 ms audio loop.

use std::{collections::HashMap, sync::mpsc as std_mpsc, time::Instant};

use tokio::sync::mpsc;
use tracing::{info, warn};

use super::{DecodedVideoFrame, EncodedVideoFrame, VideoTrackOutput, Vp8VideoTrack};
use crate::types::VoiceEvent;

/// Bounded queue capacity for pending reassembled VP8 frames (excess frames drop without blocking audio).
const DECODE_QUEUE_CAPACITY: usize = 8;

/// Maximum concurrent per-SSRC VP8 decoder instances retained by the worker.
const MAX_DECODER_TRACKS: usize = 16;

enum WorkerCmd {
    Decode(EncodedVideoFrame),
    RemoveSsrc(u32),
}

/// Non-blocking handle to the background VP8 decoding task.
pub(crate) struct VideoDecodeWorker {
    cmd_tx: std_mpsc::SyncSender<WorkerCmd>,
    pli_rx: mpsc::UnboundedReceiver<u32>,
}

impl VideoDecodeWorker {
    /// Spawns a blocking VP8 decode worker that emits [`VoiceEvent::VideoFrame`] best-effort.
    pub(crate) fn spawn(event_tx: mpsc::Sender<VoiceEvent>) -> Self {
        let (cmd_tx, cmd_rx) = std_mpsc::sync_channel(DECODE_QUEUE_CAPACITY);
        let (pli_tx, pli_rx) = mpsc::unbounded_channel();
        tokio::task::spawn_blocking(move || run_worker_loop(&cmd_rx, &event_tx, &pli_tx));
        Self { cmd_tx, pli_rx }
    }

    /// Submits a reassembled VP8 frame without blocking; drops if the worker queue is full.
    pub(crate) fn submit(&self, frame: EncodedVideoFrame) {
        let _ = self.cmd_tx.try_send(WorkerCmd::Decode(frame));
    }

    /// Evicts the decoder state for a removed remote video SSRC.
    pub(crate) fn remove_ssrc(&self, ssrc: u32) {
        let _ = self.cmd_tx.try_send(WorkerCmd::RemoveSsrc(ssrc));
    }

    /// Returns the next SSRC that requested a keyframe (PLI), if any.
    pub(crate) fn try_recv_pli(&mut self) -> Option<u32> {
        self.pli_rx.try_recv().ok()
    }
}

fn run_worker_loop(
    cmd_rx: &std_mpsc::Receiver<WorkerCmd>,
    event_tx: &mpsc::Sender<VoiceEvent>,
    pli_tx: &mpsc::UnboundedSender<u32>,
) {
    let mut decoders: HashMap<u32, Vp8VideoTrack> = HashMap::new();
    let mut logged_first: std::collections::HashSet<u32> = std::collections::HashSet::new();
    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            WorkerCmd::RemoveSsrc(ssrc) => {
                decoders.remove(&ssrc);
                logged_first.remove(&ssrc);
            }
            WorkerCmd::Decode(enc) => {
                if !decoders.contains_key(&enc.ssrc) && decoders.len() >= MAX_DECODER_TRACKS {
                    continue;
                }
                let track = decoders.entry(enc.ssrc).or_default();
                let emit_allowed = event_tx.capacity() > 0;
                match track.decode_frame_if(&enc.data, Instant::now(), emit_allowed) {
                    VideoTrackOutput::Frame {
                        width,
                        height,
                        rgba,
                    } => {
                        if logged_first.insert(enc.ssrc) {
                            info!(
                                ssrc = enc.ssrc,
                                endpoint_id = %enc.endpoint_id,
                                width,
                                height,
                                "decoded first remote VP8 video frame"
                            );
                        }
                        let _ = event_tx.try_send(VoiceEvent::VideoFrame(DecodedVideoFrame {
                            endpoint_id: enc.endpoint_id,
                            width,
                            height,
                            rgba,
                        }));
                    }
                    VideoTrackOutput::RequestKeyframe => {
                        warn!(
                            ssrc = enc.ssrc,
                            endpoint_id = %enc.endpoint_id,
                            "VP8 decode error — requesting keyframe (PLI)"
                        );
                        let _ = pli_tx.send(enc.ssrc);
                    }
                    VideoTrackOutput::None => {}
                }
            }
        }
    }
}
