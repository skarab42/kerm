//! Off-thread HD graphics (Kitty / Sixel) encoder for live remote video frames (latest-frame-wins).

use std::io::{Write, stdout};

use crossterm::execute;
use kerm_tui::{EncodedHdImage, GraphicsProtocol, RgbaFrame, clear_hd_sequence, encode_hd_image};
use ratatui::layout::Rect;
use tokio::sync::mpsc;

use crate::state::{AppState, Overlay, Screen};

/// Result emitted by background `spawn_blocking` HD video encoding tasks.
pub(super) struct EncodedVideoResult {
    generation: u64,
    seq: u64,
    area: Rect,
    encoded: Option<EncodedHdImage>,
}

/// Latest-frame-wins HD video cache that offloads Sixel/Kitty encoding off the main Tokio UI task.
pub(super) struct HdVideoRenderer {
    pub(super) was_active: bool,
    generation: u64,
    endpoint: String,
    area: Rect,
    encoded_seq: u64,
    latest: Option<EncodedHdImage>,
    dirty: bool,
    in_flight: Option<(u64, u64)>,
    tx: mpsc::UnboundedSender<EncodedVideoResult>,
    rx: mpsc::UnboundedReceiver<EncodedVideoResult>,
}

impl Default for HdVideoRenderer {
    fn default() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            was_active: false,
            generation: 0,
            endpoint: String::new(),
            area: Rect::default(),
            encoded_seq: 0,
            latest: None,
            dirty: false,
            in_flight: None,
            tx,
            rx,
        }
    }
}

impl HdVideoRenderer {
    /// Clears all cached HD video state (called when leaving room, opening overlay, or pausing video).
    pub(super) fn clear(&mut self) {
        self.was_active = false;
        self.generation = self.generation.wrapping_add(1);
        self.endpoint.clear();
        self.area = Rect::default();
        self.encoded_seq = 0;
        self.latest = None;
        self.dirty = false;
        self.in_flight = None;
    }

    /// Awaits the next completed background HD encode result.
    pub(super) async fn recv_encoded(&mut self) -> Option<EncodedVideoResult> {
        self.rx.recv().await
    }

    /// Applies a completed HD encode if it matches the current target generation, area, and order.
    pub(super) fn apply_encoded(&mut self, res: EncodedVideoResult) -> bool {
        if self.in_flight == Some((res.generation, res.seq)) {
            self.in_flight = None;
        }
        if res.generation != self.generation || res.area != self.area {
            return false;
        }
        if res.seq < self.encoded_seq {
            return false;
        }
        if let Some(img) = res.encoded {
            self.encoded_seq = res.seq;
            self.latest = Some(img);
            self.dirty = true;
            return true;
        }
        false
    }

    fn reset_if_target_changed(&mut self, endpoint: &str, area: Rect) {
        if self.endpoint != endpoint || self.area != area {
            self.generation = self.generation.wrapping_add(1);
            endpoint.clone_into(&mut self.endpoint);
            self.area = area;
            self.encoded_seq = 0;
            self.latest = None;
            self.dirty = false;
            self.in_flight = None;
        }
    }

    fn request_encode(&mut self, protocol: GraphicsProtocol, seq: u64, frame: &RgbaFrame) {
        if self.in_flight.is_some() {
            return;
        }
        let generation = self.generation;
        let area = self.area;
        self.in_flight = Some((generation, seq));
        let frame_owned = frame.clone();
        let tx = self.tx.clone();
        tokio::task::spawn_blocking(move || {
            let encoded = encode_hd_image(protocol, &frame_owned, area);
            if tx
                .send(EncodedVideoResult {
                    generation,
                    seq,
                    area,
                    encoded,
                })
                .is_err()
            {
                tracing::debug!("HD video result receiver closed");
            }
        });
    }
}

/// Returns `true` when HD video should currently be drawn over the video stage canvas.
pub(super) fn is_hd_video_active(state: &AppState) -> bool {
    state.graphics_protocol.is_hd()
        && state.screen == Screen::Room
        && state.overlay == Overlay::None
        && state
            .active_video_endpoint()
            .is_some_and(|ep| state.video_frames.contains_key(&ep))
}

/// Clears terminal HD graphics when transitioning from active HD video to inactive.
pub(super) fn clear_inactive_hd_video(
    state: &AppState,
    renderer: &mut HdVideoRenderer,
    hd_now: bool,
) -> bool {
    if !renderer.was_active || hd_now {
        return false;
    }
    renderer.clear();
    let seq = clear_hd_sequence(state.graphics_protocol);
    if !seq.is_empty()
        && let Err(err) = write_and_flush(&mut stdout(), seq.as_bytes())
    {
        tracing::warn!(error = %err, "failed to clear inactive HD video graphics");
    }
    true
}

fn write_and_flush(out: &mut std::io::Stdout, bytes: &[u8]) -> std::io::Result<()> {
    out.write_all(bytes)?;
    out.flush()
}

fn write_hd_image(
    out: &mut std::io::Stdout,
    clear: &str,
    img: &EncodedHdImage,
) -> std::io::Result<()> {
    if !clear.is_empty() {
        out.write_all(clear.as_bytes())?;
    }
    execute!(out, crossterm::cursor::MoveTo(img.col, img.row))?;
    out.write_all(img.payload.as_bytes())?;
    out.flush()
}

/// Flushes the latest encoded HD video frame to `out` and kicks off background encoding if stale.
pub(super) fn flush_hd_video(
    state: &AppState,
    renderer: &mut HdVideoRenderer,
    out: &mut std::io::Stdout,
    full_repaint: bool,
) {
    if !is_hd_video_active(state) {
        return;
    }
    let Some(ep) = state.active_video_endpoint() else {
        return;
    };
    let Some(frame) = state.video_frames.get(&ep) else {
        return;
    };
    let area = state.layout.get().video_stage_area;
    if area.width == 0 || area.height == 0 {
        clear_inactive_hd_video(state, renderer, false);
        return;
    }

    renderer.was_active = true;
    renderer.reset_if_target_changed(&ep, area);
    if renderer.encoded_seq != state.video_frame_seq {
        renderer.request_encode(state.graphics_protocol, state.video_frame_seq, frame);
    }

    if (renderer.dirty || full_repaint)
        && let Some(img) = &renderer.latest
    {
        let clear = clear_hd_sequence(state.graphics_protocol);
        if let Err(err) = write_hd_image(out, clear, img) {
            tracing::warn!(error = %err, "failed to flush HD video frame");
        }
        renderer.dirty = false;
    }
}

#[cfg(test)]
mod tests {
    use kerm_tui::EncodedHdImage;
    use ratatui::layout::Rect;

    use super::{EncodedVideoResult, HdVideoRenderer};

    fn sample_encoded(payload: &str) -> EncodedHdImage {
        EncodedHdImage {
            col: 30,
            row: 3,
            payload: payload.to_owned(),
        }
    }

    #[test]
    fn accepts_newer_frames_rejects_stale_seq_and_resets_on_resize() {
        let mut renderer = HdVideoRenderer::default();
        let area = Rect::new(30, 3, 50, 12);
        renderer.reset_if_target_changed("ep-bob", area);
        let bob_gen = renderer.generation;

        assert!(renderer.apply_encoded(EncodedVideoResult {
            generation: bob_gen,
            seq: 2,
            area,
            encoded: Some(sample_encoded("frame-2")),
        }));
        assert!(renderer.dirty);
        assert_eq!(
            renderer.latest.as_ref().map(|e| e.payload.as_str()),
            Some("frame-2")
        );

        // Stale sequence is ignored
        assert!(!renderer.apply_encoded(EncodedVideoResult {
            generation: bob_gen,
            seq: 1,
            area,
            encoded: Some(sample_encoded("frame-1")),
        }));

        // Switching speaker at the exact same area rejects late result from previous speaker
        renderer.reset_if_target_changed("ep-carol", area);
        assert!(renderer.latest.is_none());
        assert!(!renderer.dirty);
        assert!(!renderer.apply_encoded(EncodedVideoResult {
            generation: bob_gen,
            seq: 3,
            area,
            encoded: Some(sample_encoded("late-bob")),
        }));
        assert!(renderer.latest.is_none());

        // Resize clears cache and rejects late result for old area
        let carol_gen = renderer.generation;
        let resized = Rect::new(30, 3, 70, 16);
        renderer.reset_if_target_changed("ep-carol", resized);
        assert!(renderer.latest.is_none());
        assert!(!renderer.apply_encoded(EncodedVideoResult {
            generation: carol_gen,
            seq: 4,
            area,
            encoded: Some(sample_encoded("stale-area")),
        }));
    }
}
