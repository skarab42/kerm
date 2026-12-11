//! Video stage source resolution, local preview frame lookup, and Colibri constraints.

use kerm_meet_media::{
    DEFAULT_VIDEO_MAX_HEIGHT, HD_VIDEO_MAX_HEIGHT, VideoConstraints, VoiceState,
};
use kerm_tui::RgbaFrame;

use super::AppState;

/// Video stage source: either the local webcam preview or a remote participant endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VideoStageSource {
    /// Local webcam preview stream.
    LocalPreview,
    /// Remote participant identified by Jitsi endpoint ID.
    Remote(String),
}

impl VideoStageSource {
    /// Returns the remote participant endpoint ID, or `None` for the local preview.
    #[must_use]
    pub(crate) const fn remote_endpoint(&self) -> Option<&str> {
        match self {
            Self::LocalPreview => None,
            Self::Remote(endpoint_id) => Some(endpoint_id.as_str()),
        }
    }
}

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

    /// Updates local camera mute state and clears the local preview and pin when muted.
    pub(crate) fn apply_local_camera_muted(&mut self, muted: bool) {
        self.local_media.video_muted = muted;
        if muted {
            self.local_video_frame = None;
            if self.pinned_video_source == Some(VideoStageSource::LocalPreview) {
                self.pinned_video_source = None;
            }
        }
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
    pub(crate) fn video_stage_sources(&self) -> Vec<VideoStageSource> {
        let mut out = if self.video_enabled {
            self.remote_video_endpoints()
                .into_iter()
                .map(VideoStageSource::Remote)
                .collect()
        } else {
            Vec::new()
        };
        if !self.local_media.video_muted
            && (self.local_video_frame.is_some()
                || !matches!(self.voice_state, VoiceState::Disconnected))
        {
            out.push(VideoStageSource::LocalPreview);
        }
        out
    }

    /// Looks up the sequenced video frame for `source` (local preview or remote endpoint).
    fn video_frame_entry(&self, source: &VideoStageSource) -> Option<&SequencedFrame> {
        match source {
            VideoStageSource::LocalPreview => self.local_video_frame.as_ref(),
            VideoStageSource::Remote(endpoint_id) => self.video_frames.get(endpoint_id),
        }
    }

    /// Returns the decoded RGBA frame for `source` (remote speaker or local preview).
    #[must_use]
    pub(crate) fn active_video_frame(&self, source: &VideoStageSource) -> Option<&RgbaFrame> {
        self.video_frame_entry(source).map(|entry| &entry.frame)
    }

    /// Returns the active stage source, its frame sequence number, and its decoded RGBA frame.
    #[must_use]
    pub(crate) fn active_video_frame_with_seq(
        &self,
    ) -> Option<(VideoStageSource, u64, &RgbaFrame)> {
        let source = self.active_video_source()?;
        let entry = self.video_frame_entry(&source)?;
        Some((source, entry.seq, &entry.frame))
    }

    /// Returns the sequence number of the currently active video frame, or `0` when none.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn active_video_frame_seq(&self) -> u64 {
        self.active_video_frame_with_seq()
            .map_or(0, |(_, seq, _)| seq)
    }

    /// Resolves the source currently displayed on the video stage (remote or local preview).
    #[must_use]
    pub(crate) fn active_video_source(&self) -> Option<VideoStageSource> {
        let candidates = self.video_stage_sources();
        if candidates.is_empty() {
            return None;
        }
        if let Some(pinned) = &self.pinned_video_source
            && candidates.contains(pinned)
        {
            return Some(pinned.clone());
        }
        if let Some(dom) = &self.dominant_speaker
            && candidates
                .iter()
                .any(|c| c.remote_endpoint() == Some(dom.as_str()))
        {
            return Some(VideoStageSource::Remote(dom.clone()));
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
            .pinned_video_source
            .as_ref()
            .and_then(VideoStageSource::remote_endpoint)
            .map(str::to_owned);
        VideoConstraints::active(max_height, remote_pin)
    }
}
