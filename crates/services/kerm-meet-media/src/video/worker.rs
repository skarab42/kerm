//! Off-thread VP8 decode & BT.601 I420→RGBA8 worker decoupled from the 20 ms audio loop.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, mpsc as std_mpsc},
    time::Instant,
};

use tokio::sync::mpsc::{self, error::TrySendError};
use tracing::{debug, info, warn};

use super::{DecodedVideoFrame, EncodedVideoFrame, VideoTrackOutput, Vp8VideoTrack};
use crate::types::VoiceEvent;

/// Bounded queue capacity for pending reassembled VP8 frames (excess frames drop without blocking audio).
const DECODE_QUEUE_CAPACITY: usize = 8;

/// Maximum concurrent per-SSRC VP8 decoder instances retained by the worker.
const MAX_DECODER_TRACKS: usize = 16;

/// Non-blocking handle to the background VP8 decoding task.
pub(crate) struct VideoDecodeWorker {
    cmd_tx: std_mpsc::SyncSender<EncodedVideoFrame>,
    pending_removals: Arc<Mutex<Vec<u32>>>,
    pli_rx: mpsc::UnboundedReceiver<u32>,
}

impl VideoDecodeWorker {
    /// Spawns a blocking VP8 decode worker that emits [`VoiceEvent::VideoFrame`] best-effort.
    pub(crate) fn spawn(event_tx: mpsc::Sender<VoiceEvent>) -> Self {
        let (cmd_tx, cmd_rx) = std_mpsc::sync_channel(DECODE_QUEUE_CAPACITY);
        let pending_removals = Arc::new(Mutex::new(Vec::new()));
        let removals_bg = Arc::clone(&pending_removals);
        let (pli_tx, pli_rx) = mpsc::unbounded_channel();
        tokio::task::spawn_blocking(move || {
            run_worker_loop(&cmd_rx, &removals_bg, &event_tx, &pli_tx);
        });
        Self {
            cmd_tx,
            pending_removals,
            pli_rx,
        }
    }

    /// Submits a reassembled VP8 frame without blocking; drops if the worker queue is full.
    pub(crate) fn submit(&self, frame: EncodedVideoFrame) {
        if let Err(std_mpsc::TrySendError::Disconnected(_)) = self.cmd_tx.try_send(frame) {
            debug!("VP8 decode worker stopped; dropping incoming video frame");
        }
    }

    /// Evicts the decoder state for a removed remote video SSRC.
    ///
    /// Queues into a dedicated removal list so evictions are never lost when the bounded frame
    /// queue is full (preventing decoder slot leaks up to [`MAX_DECODER_TRACKS`]).
    pub(crate) fn remove_ssrc(&self, ssrc: u32) {
        match self.pending_removals.lock() {
            Ok(mut list) => list.push(ssrc),
            Err(poisoned) => {
                warn!("VP8 pending_removals mutex poisoned; recovering to evict SSRC");
                poisoned.into_inner().push(ssrc);
            }
        }
    }

    /// Returns the next SSRC that requested a keyframe (PLI), if any.
    pub(crate) fn try_recv_pli(&mut self) -> Option<u32> {
        self.pli_rx.try_recv().ok()
    }
}

fn drain_removals(
    pending_removals: &Mutex<Vec<u32>>,
    decoders: &mut HashMap<u32, Vp8VideoTrack>,
    logged_first: &mut HashSet<u32>,
) {
    let to_remove = match pending_removals.lock() {
        Ok(mut list) => std::mem::take(&mut *list),
        Err(poisoned) => {
            warn!("VP8 pending_removals mutex poisoned in worker; recovering");
            std::mem::take(&mut *poisoned.into_inner())
        }
    };
    for ssrc in to_remove {
        decoders.remove(&ssrc);
        logged_first.remove(&ssrc);
    }
}

fn run_worker_loop(
    cmd_rx: &std_mpsc::Receiver<EncodedVideoFrame>,
    pending_removals: &Mutex<Vec<u32>>,
    event_tx: &mpsc::Sender<VoiceEvent>,
    pli_tx: &mpsc::UnboundedSender<u32>,
) {
    let mut decoders: HashMap<u32, Vp8VideoTrack> = HashMap::new();
    let mut logged_first: HashSet<u32> = HashSet::new();
    while let Ok(enc) = cmd_rx.recv() {
        if event_tx.is_closed() {
            debug!("voice event receiver closed; stopping VP8 decode worker");
            break;
        }
        drain_removals(pending_removals, &mut decoders, &mut logged_first);
        if !process_encoded_frame(&enc, &mut decoders, &mut logged_first, event_tx, pli_tx) {
            break;
        }
    }
}

fn process_encoded_frame(
    enc: &EncodedVideoFrame,
    decoders: &mut HashMap<u32, Vp8VideoTrack>,
    logged_first: &mut HashSet<u32>,
    event_tx: &mpsc::Sender<VoiceEvent>,
    pli_tx: &mpsc::UnboundedSender<u32>,
) -> bool {
    if !decoders.contains_key(&enc.ssrc) && decoders.len() >= MAX_DECODER_TRACKS {
        return true;
    }
    let track = decoders.entry(enc.ssrc).or_default();
    let emit_allowed = event_tx.capacity() > 0;
    match track.decode_frame_if(&enc.data, Instant::now(), emit_allowed) {
        VideoTrackOutput::Frame {
            width,
            height,
            rgba,
        } => emit_decoded_frame(enc, (width, height, rgba), logged_first, event_tx),
        VideoTrackOutput::RequestKeyframe => {
            warn!(
                ssrc = enc.ssrc,
                endpoint_id = %enc.endpoint_id,
                "VP8 decode error — requesting keyframe (PLI)"
            );
            if let Err(err) = pli_tx.send(enc.ssrc) {
                debug!(ssrc = enc.ssrc, error = %err, "PLI channel closed; stopping VP8 worker");
                return false;
            }
            true
        }
        VideoTrackOutput::None => true,
    }
}

fn emit_decoded_frame(
    enc: &EncodedVideoFrame,
    frame: (u32, u32, Vec<u8>),
    logged_first: &mut HashSet<u32>,
    event_tx: &mpsc::Sender<VoiceEvent>,
) -> bool {
    let (width, height, rgba) = frame;
    if logged_first.insert(enc.ssrc) {
        info!(
            ssrc = enc.ssrc,
            endpoint_id = %enc.endpoint_id,
            width,
            height,
            "decoded first remote VP8 video frame"
        );
    }
    match event_tx.try_send(VoiceEvent::VideoFrame(DecodedVideoFrame {
        endpoint_id: enc.endpoint_id.clone(),
        width,
        height,
        rgba,
    })) {
        Ok(()) => true,
        Err(TrySendError::Full(_)) => {
            debug!("dropped decoded VP8 frame (consumer backlog)");
            true
        }
        Err(TrySendError::Closed(_)) => {
            debug!("voice event receiver closed; stopping VP8 decode worker");
            false
        }
    }
}
