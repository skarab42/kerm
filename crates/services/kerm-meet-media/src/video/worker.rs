//! Off-thread VP8 decode & BT.601 I420→RGBA8 worker decoupled from the 20 ms audio loop.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, mpsc as std_mpsc},
    time::Instant,
};

use tokio::sync::mpsc::{self, error::TrySendError};
use tracing::{debug, info, warn};

use super::{
    DecodedVideoFrame, EncodedVideoFrame, MAX_VIDEO_TRACKS, VideoTrackOutput, Vp8VideoTrack,
};
use crate::types::VoiceEvent;

/// Bounded queue capacity for pending reassembled VP8 frames (excess frames drop without blocking audio).
const DECODE_QUEUE_CAPACITY: usize = 8;

/// Non-blocking handle to the background VP8 decoding task.
pub(crate) struct VideoDecodeWorker {
    cmd_tx: std_mpsc::SyncSender<EncodedVideoFrame>,
    pending_removals: Arc<Mutex<Vec<u32>>>,
    pending_plis: Arc<Mutex<HashSet<u32>>>,
}

impl VideoDecodeWorker {
    /// Spawns a blocking VP8 decode worker that emits [`VoiceEvent::VideoFrame`] best-effort.
    pub(crate) fn spawn(event_tx: mpsc::Sender<VoiceEvent>) -> Self {
        let (cmd_tx, cmd_rx) = std_mpsc::sync_channel(DECODE_QUEUE_CAPACITY);
        let pending_removals = Arc::new(Mutex::new(Vec::new()));
        let removals_bg = Arc::clone(&pending_removals);
        let pending_plis = Arc::new(Mutex::new(HashSet::new()));
        let plis_bg = Arc::clone(&pending_plis);
        tokio::task::spawn_blocking(move || {
            run_worker_loop(&cmd_rx, &removals_bg, &plis_bg, &event_tx);
        });
        Self {
            cmd_tx,
            pending_removals,
            pending_plis,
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
    /// queue is full (preventing decoder slot leaks up to [`MAX_VIDEO_TRACKS`]).
    pub(crate) fn remove_ssrc(&self, ssrc: u32) {
        lock_or_recover(&self.pending_removals, "pending_removals").push(ssrc);
    }

    /// Drains all distinct SSRCs that requested a keyframe (PLI) since the last call.
    pub(crate) fn drain_plis(&self) -> Vec<u32> {
        let mut set = lock_or_recover(&self.pending_plis, "pending_plis");
        if set.is_empty() {
            return Vec::new();
        }
        set.drain().collect()
    }
}

fn lock_or_recover<'a, T>(mutex: &'a Mutex<T>, name: &str) -> MutexGuard<'a, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => {
            warn!(mutex = name, "VP8 worker mutex poisoned; recovering");
            poisoned.into_inner()
        }
    }
}

fn record_pli(pending_plis: &Mutex<HashSet<u32>>, ssrc: u32) {
    let mut set = lock_or_recover(pending_plis, "pending_plis");
    if set.len() < MAX_VIDEO_TRACKS {
        set.insert(ssrc);
    }
}

fn drain_removals(
    pending_removals: &Mutex<Vec<u32>>,
    pending_plis: &Mutex<HashSet<u32>>,
    decoders: &mut HashMap<u32, Vp8VideoTrack>,
    logged_first: &mut HashSet<u32>,
) {
    let to_remove = std::mem::take(&mut *lock_or_recover(pending_removals, "pending_removals"));
    if to_remove.is_empty() {
        return;
    }
    let mut plis = lock_or_recover(pending_plis, "pending_plis");
    for ssrc in to_remove {
        decoders.remove(&ssrc);
        logged_first.remove(&ssrc);
        plis.remove(&ssrc);
    }
}

fn run_worker_loop(
    cmd_rx: &std_mpsc::Receiver<EncodedVideoFrame>,
    pending_removals: &Mutex<Vec<u32>>,
    pending_plis: &Mutex<HashSet<u32>>,
    event_tx: &mpsc::Sender<VoiceEvent>,
) {
    let mut decoders: HashMap<u32, Vp8VideoTrack> = HashMap::new();
    let mut logged_first: HashSet<u32> = HashSet::new();
    while let Ok(enc) = cmd_rx.recv() {
        if event_tx.is_closed() {
            debug!("voice event receiver closed; stopping VP8 decode worker");
            break;
        }
        drain_removals(
            pending_removals,
            pending_plis,
            &mut decoders,
            &mut logged_first,
        );
        if !process_encoded_frame(
            &enc,
            &mut decoders,
            &mut logged_first,
            event_tx,
            pending_plis,
        ) {
            break;
        }
    }
}

fn process_encoded_frame(
    enc: &EncodedVideoFrame,
    decoders: &mut HashMap<u32, Vp8VideoTrack>,
    logged_first: &mut HashSet<u32>,
    event_tx: &mpsc::Sender<VoiceEvent>,
    pending_plis: &Mutex<HashSet<u32>>,
) -> bool {
    if !decoders.contains_key(&enc.ssrc) && decoders.len() >= MAX_VIDEO_TRACKS {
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
            debug!(
                ssrc = enc.ssrc,
                endpoint_id = %enc.endpoint_id,
                "VP8 decode error — queuing keyframe request (PLI)"
            );
            record_pli(pending_plis, enc.ssrc);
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

#[cfg(test)]
mod tests {
    use std::{
        collections::{HashMap, HashSet},
        sync::Mutex,
    };

    use super::{MAX_VIDEO_TRACKS, drain_removals, record_pli};

    #[test]
    fn coalesces_duplicate_plis_and_bounds_by_max_video_tracks() {
        let pending_plis = Mutex::new(HashSet::new());

        for _ in 0..100 {
            record_pli(&pending_plis, 42);
        }
        assert_eq!(pending_plis.lock().map(|s| s.len()).ok(), Some(1));

        for ssrc in 0..u32::try_from(MAX_VIDEO_TRACKS + 10).unwrap_or(u32::MAX) {
            record_pli(&pending_plis, ssrc + 100);
        }
        assert_eq!(
            pending_plis.lock().map(|s| s.len()).ok(),
            Some(MAX_VIDEO_TRACKS)
        );
    }

    #[test]
    fn drain_removals_clears_pending_pli_for_evicted_ssrc() {
        let pending_removals = Mutex::new(vec![42]);
        let pending_plis = Mutex::new(HashSet::from([42, 99]));
        let mut decoders = HashMap::new();
        let mut logged_first = HashSet::from([42]);

        drain_removals(
            &pending_removals,
            &pending_plis,
            &mut decoders,
            &mut logged_first,
        );

        assert!(!logged_first.contains(&42));
        assert_eq!(
            pending_plis.lock().map(|s| s.clone()).ok(),
            Some(HashSet::from([99]))
        );
    }
}
