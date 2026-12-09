//! Video stage endpoint resolution, local preview frame lookup, and Colibri constraints.

use kerm_meet_media::{
    DEFAULT_VIDEO_MAX_HEIGHT, HD_VIDEO_MAX_HEIGHT, VideoConstraints, VoiceState,
};
use kerm_tui::RgbaFrame;

use super::{AppState, LOCAL_PREVIEW_ENDPOINT};

/// Decoded RGBA video frame paired with its globally unique monotonic sequence number.
#[derive(Debug, Clone)]
pub(crate) struct SequencedFrame {
    pub(crate) seq: u64,
    pub(crate) frame: RgbaFrame,
}

impl AppState {
    /// Allocates the next non-zero monotonic video frame sequence number.
    const fn alloc_video_frame_seq(&mut self) -> u64 {
        self.next_video_frame_seq = self.next_video_frame_seq.wrapping_add(1);
        if self.next_video_frame_seq == 0 {
            self.next_video_frame_seq = 1;
        }
        self.next_video_frame_seq
    }

    /// Stores a decoded remote video frame for `endpoint_id` with a fresh sequence number.
    pub(crate) fn set_remote_video_frame(&mut self, endpoint_id: String, frame: RgbaFrame) {
        let seq = self.alloc_video_frame_seq();
        self.video_frames
            .insert(endpoint_id, SequencedFrame { seq, frame });
    }

    /// Stores a decoded local webcam preview frame with a fresh sequence number.
    pub(crate) fn set_local_video_frame(&mut self, frame: RgbaFrame) {
        let seq = self.alloc_video_frame_seq();
        self.local_video_frame = Some(SequencedFrame { seq, frame });
    }
    /// Returns remote participants who currently have video enabled or a live decoded frame.
    #[must_use]
    pub(crate) fn remote_video_endpoints(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .participants
            .iter()
            .filter(|p| {
                !p.is_self
                    && (!p.media.video_muted || self.video_frames.contains_key(&p.endpoint_id))
            })
            .map(|p| p.endpoint_id.clone())
            .collect();
        for ep in self.video_frames.keys() {
            if !out.contains(ep) {
                out.push(ep.clone());
            }
        }
        out
    }

    /// Returns all video stage candidates: active remote speakers (when receive is enabled) plus local preview when cam is on.
    #[must_use]
    pub(crate) fn video_stage_endpoints(&self) -> Vec<String> {
        let mut out = if self.video_enabled {
            self.remote_video_endpoints()
        } else {
            Vec::new()
        };
        if !self.local_media.video_muted
            && (self.local_video_frame.is_some()
                || !matches!(self.voice_state, VoiceState::Disconnected))
        {
            out.push(LOCAL_PREVIEW_ENDPOINT.to_owned());
        }
        out
    }

    /// Returns the decoded RGBA frame for `endpoint_id` (remote speaker or local preview).
    #[must_use]
    pub(crate) fn active_video_frame(&self, endpoint_id: &str) -> Option<&RgbaFrame> {
        if endpoint_id == LOCAL_PREVIEW_ENDPOINT {
            self.local_video_frame.as_ref().map(|entry| &entry.frame)
        } else {
            self.video_frames.get(endpoint_id).map(|entry| &entry.frame)
        }
    }

    /// Returns the active stage endpoint, its frame sequence number, and its decoded RGBA frame.
    #[must_use]
    pub(crate) fn active_video_frame_with_seq(&self) -> Option<(String, u64, &RgbaFrame)> {
        let ep = self.active_video_endpoint()?;
        let entry = if ep == LOCAL_PREVIEW_ENDPOINT {
            self.local_video_frame.as_ref()?
        } else {
            self.video_frames.get(&ep)?
        };
        Some((ep, entry.seq, &entry.frame))
    }

    /// Returns the sequence number of the currently active video frame, or `0` when none.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn active_video_frame_seq(&self) -> u64 {
        self.active_video_frame_with_seq()
            .map_or(0, |(_, seq, _)| seq)
    }

    /// Resolves the endpoint currently displayed on the video stage (remote or local preview).
    #[must_use]
    pub(crate) fn active_video_endpoint(&self) -> Option<String> {
        let candidates = self.video_stage_endpoints();
        if candidates.is_empty() {
            return None;
        }
        if let Some(pinned) = &self.pinned_video_endpoint
            && candidates.contains(pinned)
        {
            return Some(pinned.clone());
        }
        if let Some(dom) = &self.dominant_speaker
            && candidates.contains(dom)
        {
            return Some(dom.clone());
        }
        candidates.into_iter().next()
    }

    /// Computes the Colibri [`VideoConstraints`] matching current receive toggle, protocol, and pin.
    #[must_use]
    pub(crate) fn desired_video_constraints(&self) -> VideoConstraints {
        if !self.video_enabled {
            return VideoConstraints::paused();
        }
        let max_height = if self.graphics_protocol.is_hd() {
            HD_VIDEO_MAX_HEIGHT
        } else {
            DEFAULT_VIDEO_MAX_HEIGHT
        };
        let remote_pin = self
            .pinned_video_endpoint
            .as_deref()
            .filter(|ep| *ep != LOCAL_PREVIEW_ENDPOINT)
            .map(str::to_owned);
        VideoConstraints::active(max_height, remote_pin)
    }
}
