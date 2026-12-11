//! Inbound/outbound VP8 RTP demuxing, video track state, and RTCP PLI dispatch for [`VoicePeer`].

use std::{collections::HashMap, time::Instant};

use str0m::{
    format::Codec,
    media::{KeyframeRequestKind, Mid, Pt},
    rtp::{RtpPacket, RtpWrite, SeqNo},
};
use tracing::{debug, info, warn};

use super::{PeerOutput, VoicePeer};
use crate::video::{
    DEFAULT_VIDEO_FPS, EncodedVideoFrame, MAX_VIDEO_TRACKS, MAX_VP8_RTP_PAYLOAD, RtpTrackOutput,
    RtpVideoPacket, VIDEO_RTP_CLOCK_HZ, Vp8RtpTrack, packetize_vp8_frame,
};

pub(crate) const DEFAULT_VIDEO_TS_STEP: u32 = VIDEO_RTP_CLOCK_HZ / DEFAULT_VIDEO_FPS;

#[derive(Debug)]
pub(super) struct VideoTxState {
    pub(super) vp8_pt: Option<Pt>,
    seq_no: u64,
    rtp_timestamp: u32,
    last_tx_at: Option<Instant>,
    muted: bool,
}

impl Default for VideoTxState {
    fn default() -> Self {
        Self {
            vp8_pt: None,
            seq_no: 0,
            rtp_timestamp: 0,
            last_tx_at: None,
            muted: true,
        }
    }
}

#[derive(Default)]
pub(super) struct VideoState {
    pub(super) mid: Option<Mid>,
    pub(super) tx: VideoTxState,
    pub(super) ssrc_to_endpoint: HashMap<u32, String>,
    pub(super) tracks: HashMap<u32, Vp8RtpTrack>,
}

impl VideoState {
    pub(super) const fn set_muted(&mut self, muted: bool) {
        self.tx.muted = muted;
        if muted {
            self.tx.last_tx_at = None;
        }
    }

    pub(super) fn remove_ssrc(&mut self, ssrc: u32) -> bool {
        let removed = self.ssrc_to_endpoint.remove(&ssrc).is_some();
        if removed {
            self.tracks.remove(&ssrc);
        }
        removed
    }

    fn advance_rtp_timestamp(&mut self, now: Instant) -> u32 {
        let step = self.tx.last_tx_at.map_or(DEFAULT_VIDEO_TS_STEP, |prev| {
            let elapsed_ms =
                u64::try_from(now.saturating_duration_since(prev).as_millis()).unwrap_or(u64::MAX);
            let clock_hz = u64::from(VIDEO_RTP_CLOCK_HZ);
            let ticks = elapsed_ms.saturating_mul(clock_hz) / 1000;
            u32::try_from(ticks.clamp(1, clock_hz)).unwrap_or(DEFAULT_VIDEO_TS_STEP)
        });
        self.tx.last_tx_at = Some(now);
        self.tx.rtp_timestamp = self.tx.rtp_timestamp.wrapping_add(step);
        self.tx.rtp_timestamp
    }
}

impl VoicePeer {
    /// Packetizes and sends one raw RFC 6386 VP8 frame over the negotiated video RTP track.
    ///
    /// Returns `true` if at least one RTP packet was handed to `str0m`.
    pub fn send_vp8_frame(&mut self, vp8_data: &[u8], now: Instant) -> bool {
        if self.video.tx.muted || !self.connected || vp8_data.is_empty() {
            return false;
        }
        let (Some(mid), Some(pt)) = (self.video.mid, self.video.tx.vp8_pt) else {
            return false;
        };
        let packets = packetize_vp8_frame(vp8_data, MAX_VP8_RTP_PAYLOAD);
        if packets.is_empty() {
            return false;
        }
        let rtp_ts = self.video.advance_rtp_timestamp(now);
        let mut direct = self.rtc.direct_api();
        let Some(stream) = direct.stream_tx_by_mid(mid, None) else {
            return false;
        };
        for pkt in packets {
            let seq_no = SeqNo::from(self.video.tx.seq_no);
            self.video.tx.seq_no = self.video.tx.seq_no.wrapping_add(1);
            let write = RtpWrite::new(pt, seq_no, rtp_ts, now, pkt.payload).marker(pkt.marker);
            stream.write_rtp(write);
        }
        true
    }

    /// Requests a rate-limited RTCP PLI keyframe for `ssrc` (e.g., on off-thread decode error).
    pub fn request_video_keyframe(&mut self, ssrc: u32, now: Instant) {
        if let Some(track) = self.video.tracks.get_mut(&ssrc)
            && track.allow_pli(now)
            && let Some(stream) = self.rtc.direct_api().stream_rx(&ssrc.into())
        {
            warn!(ssrc, "VP8 decode error — sending RTCP PLI keyframe request");
            stream.request_keyframe(KeyframeRequestKind::Pli);
        }
    }

    pub(super) fn handle_video_rtp_packet(&mut self, packet: &RtpPacket) -> Option<PeerOutput> {
        if packet.payload.is_empty() {
            return None;
        }
        let ssrc: u32 = *packet.header.ssrc;
        let endpoint_id = self.video.ssrc_to_endpoint.get(&ssrc).cloned()?;
        if !self.is_codec_pt(packet.header.payload_type, Codec::Vp8) {
            debug!(
                ssrc,
                pt = *packet.header.payload_type,
                endpoint_id = %endpoint_id,
                "dropping non-VP8 video RTP packet"
            );
            return None;
        }
        let is_new_track = !self.video.tracks.contains_key(&ssrc);
        if is_new_track && self.video.tracks.len() >= MAX_VIDEO_TRACKS {
            warn!(
                ssrc,
                max = MAX_VIDEO_TRACKS,
                "video track cap reached; dropping SSRC"
            );
            return None;
        }
        if is_new_track {
            info!(ssrc, endpoint_id = %endpoint_id, "receiving first VP8 RTP packet for video track");
        }
        let pkt = RtpVideoPacket {
            seq: packet.header.sequence_number,
            timestamp: packet.header.timestamp,
            marker: packet.header.marker,
            payload: &packet.payload,
        };
        let now = self.last_now;

        let track = self.video.tracks.entry(ssrc).or_default();
        match track.push_rtp(pkt, now) {
            RtpTrackOutput::None => None,
            RtpTrackOutput::RequestKeyframe => {
                debug!(ssrc, "sending RTCP PLI keyframe request");
                if let Some(stream) = self.rtc.direct_api().stream_rx(&ssrc.into()) {
                    stream.request_keyframe(KeyframeRequestKind::Pli);
                }
                None
            }
            RtpTrackOutput::Frame(data) => Some(PeerOutput::EncodedVideo(EncodedVideoFrame {
                ssrc,
                endpoint_id,
                data,
            })),
        }
    }
}
