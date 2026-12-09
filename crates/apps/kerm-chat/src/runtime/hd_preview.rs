//! Off-thread HD graphics (Kitty / Sixel) encoder and bounded multi-frame GIF cache.

use std::{
    collections::HashMap,
    io::{Write, stdout},
};

use crossterm::execute;
use kerm_tui::{EncodedHdImage, GraphicsProtocol, RgbaFrame, clear_hd_sequence, encode_hd_image};
use ratatui::layout::Rect;
use tokio::sync::mpsc;

use crate::state::{AppState, MediaPreviewContent, Overlay};

/// Result emitted by background `spawn_blocking` HD image encoding tasks.
pub(super) struct EncodedHdResult {
    request_id: u64,
    frame_idx: usize,
    area: Rect,
    encoded: Option<EncodedHdImage>,
}

/// Multi-frame HD image cache that offloads Sixel/Kitty encoding off the main Tokio UI task.
pub(super) struct HdPreviewCache {
    pub(super) was_active: bool,
    request_id: u64,
    area: Rect,
    frames: HashMap<usize, EncodedHdImage>,
    in_flight: Option<(u64, usize, Rect)>,
    tx: mpsc::UnboundedSender<EncodedHdResult>,
    rx: mpsc::UnboundedReceiver<EncodedHdResult>,
}

impl Default for HdPreviewCache {
    fn default() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            was_active: false,
            request_id: 0,
            area: Rect::default(),
            frames: HashMap::new(),
            in_flight: None,
            tx,
            rx,
        }
    }
}

impl HdPreviewCache {
    pub(super) fn clear(&mut self) {
        self.was_active = false;
        self.request_id = 0;
        self.area = Rect::default();
        self.frames.clear();
        self.in_flight = None;
    }

    pub(super) async fn recv_encoded(&mut self) -> Option<EncodedHdResult> {
        self.rx.recv().await
    }

    pub(super) fn apply_encoded(&mut self, res: EncodedHdResult) -> bool {
        if self.in_flight == Some((res.request_id, res.frame_idx, res.area)) {
            self.in_flight = None;
        }
        if res.request_id != self.request_id || res.area != self.area {
            return false;
        }
        if let Some(img) = res.encoded {
            self.frames.insert(res.frame_idx, img);
            return true;
        }
        false
    }

    fn reset_if_target_changed(&mut self, request_id: u64, area: Rect) {
        if self.request_id != request_id || self.area != area {
            self.request_id = request_id;
            self.area = area;
            self.frames.clear();
            self.in_flight = None;
        }
    }

    fn request_encode(&mut self, protocol: GraphicsProtocol, frame_idx: usize, frame: &RgbaFrame) {
        let request_id = self.request_id;
        let area = self.area;
        let key = (request_id, frame_idx, area);
        if self.in_flight == Some(key) {
            return;
        }
        self.in_flight = Some(key);
        let frame_owned = frame.clone();
        let tx = self.tx.clone();
        tokio::task::spawn_blocking(move || {
            let encoded = encode_hd_image(protocol, &frame_owned, area);
            if tx
                .send(EncodedHdResult {
                    request_id,
                    frame_idx,
                    area,
                    encoded,
                })
                .is_err()
            {
                tracing::debug!("HD preview result receiver closed");
            }
        });
    }
}

pub(super) fn is_hd_preview_active(state: &AppState) -> bool {
    state.graphics_protocol.is_hd()
        && matches!(
            &state.overlay,
            Overlay::MediaPreview(p)
                if matches!(p.content, MediaPreviewContent::Image { .. })
        )
}

pub(super) fn clear_closed_hd_preview(
    state: &AppState,
    cache: &mut HdPreviewCache,
    hd_now: bool,
) -> bool {
    if !cache.was_active || hd_now {
        return false;
    }
    cache.clear();
    let seq = clear_hd_sequence(state.graphics_protocol);
    if !seq.is_empty()
        && let Err(err) = write_and_flush(&mut stdout(), seq.as_bytes())
    {
        tracing::warn!(error = %err, "failed to clear closed HD preview graphics");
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

pub(super) fn flush_hd_preview(
    state: &AppState,
    cache: &mut HdPreviewCache,
    out: &mut std::io::Stdout,
) {
    if !state.graphics_protocol.is_hd() {
        return;
    }
    let Overlay::MediaPreview(preview) = &state.overlay else {
        return;
    };
    let MediaPreviewContent::Image {
        frames, frame_idx, ..
    } = &preview.content
    else {
        return;
    };
    let area = state.layout.get().preview_image_area;
    if area.width == 0 || area.height == 0 {
        return;
    }

    cache.reset_if_target_changed(preview.request_id, area);
    if !cache.frames.contains_key(frame_idx)
        && let Some(frame) = frames.get(*frame_idx).or_else(|| frames.first())
    {
        cache.request_encode(state.graphics_protocol, *frame_idx, frame);
    }

    if let Some(img) = cache.frames.get(frame_idx) {
        let clear = clear_hd_sequence(state.graphics_protocol);
        if let Err(err) = write_hd_image(out, clear, img) {
            tracing::warn!(error = %err, "failed to flush HD preview image");
        }
    }
}

#[cfg(test)]
mod tests {
    use kerm_tui::EncodedHdImage;
    use ratatui::layout::Rect;

    use super::{EncodedHdResult, HdPreviewCache};

    fn sample_encoded(payload: &str) -> EncodedHdImage {
        EncodedHdImage {
            col: 2,
            row: 3,
            payload: payload.to_owned(),
        }
    }

    #[test]
    fn caches_multiple_gif_frames_without_thrashing_and_resets_on_resize() {
        let mut cache = HdPreviewCache::default();
        let area = Rect::new(0, 0, 40, 20);
        cache.reset_if_target_changed(7, area);

        assert!(cache.apply_encoded(EncodedHdResult {
            request_id: 7,
            frame_idx: 0,
            area,
            encoded: Some(sample_encoded("frame-0")),
        }));
        assert!(cache.apply_encoded(EncodedHdResult {
            request_id: 7,
            frame_idx: 1,
            area,
            encoded: Some(sample_encoded("frame-1")),
        }));

        // Cycling 0 -> 1 -> 0 retains both frames in cache.
        assert_eq!(
            cache.frames.get(&0).map(|e| e.payload.as_str()),
            Some("frame-0")
        );
        assert_eq!(
            cache.frames.get(&1).map(|e| e.payload.as_str()),
            Some("frame-1")
        );

        // Area resize clears stale cached frames and ignores late stale results.
        let resized = Rect::new(0, 0, 60, 24);
        cache.reset_if_target_changed(7, resized);
        assert!(cache.frames.is_empty());
        assert!(!cache.apply_encoded(EncodedHdResult {
            request_id: 7,
            frame_idx: 0,
            area,
            encoded: Some(sample_encoded("stale")),
        }));
    }
}
