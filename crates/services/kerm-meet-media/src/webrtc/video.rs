//! Inbound VP8 RTP demuxing, video SSRC lifecycle, and RTCP PLI dispatch for [`VoicePeer`].

use std::time::Instant;

use kerm_meet_rt::{JingleOffer, JingleSource, JingleSourceUpdate};
use str0m::{
    channel::ChannelId,
    format::Codec,
    media::{KeyframeRequestKind, Mid, Pt},
    rtp::{RtpPacket, RtpWrite, SeqNo},
};
use tracing::{debug, info, warn};

use super::{PeerOutput, VoicePeer};
use crate::{
    colibri::{
        ColibriEvent, VideoConstraints, encode_receiver_video_constraints, parse_colibri_message,
    },
    video::{
        EncodedVideoFrame, MAX_VP8_RTP_PAYLOAD, RtpTrackOutput, RtpVideoPacket, packetize_vp8_frame,
    },
};

const MAX_VIDEO_TRACKS: usize = 16;
const VIDEO_RTP_CLOCK_HZ: u64 = 90_000;
const DEFAULT_VIDEO_TS_STEP: u32 = 6_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ColibriChannel {
    Disabled,
    PendingOpen,
    Open(ChannelId),
}

#[derive(Debug)]
pub(super) struct VideoTxState {
    pub(super) vp8_pt: Option<Pt>,
    pub(super) seq_no: u64,
    pub(super) rtp_timestamp: u32,
    pub(super) last_tx_at: Option<Instant>,
    pub(super) muted: bool,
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

impl VoicePeer {
    /// Updates receiver-side Colibri video constraints and sends them immediately if connected.
    pub fn set_video_constraints(&mut self, constraints: VideoConstraints) {
        self.video_constraints = constraints;
        self.send_colibri_constraints();
    }

    pub(super) fn handle_colibri_open(&mut self, cid: ChannelId, label: &str) {
        if label.is_empty()
            || label.eq_ignore_ascii_case("colibri")
            || label.eq_ignore_ascii_case("jvb data channel")
        {
            info!(label, "Colibri SCTP DataChannel opened");
            self.colibri_channel = ColibriChannel::Open(cid);
            self.send_colibri_constraints();
        }
    }

    pub(super) fn handle_colibri_close(&mut self, cid: ChannelId) {
        if self.colibri_channel == ColibriChannel::Open(cid) {
            warn!(?cid, "Colibri SCTP DataChannel closed");
            self.colibri_channel = ColibriChannel::Disabled;
        }
    }

    pub(super) fn handle_colibri_data(&self, cid: ChannelId, data: &[u8]) -> Option<PeerOutput> {
        if self.colibri_channel == ColibriChannel::Open(cid) {
            debug!(
                msg = %String::from_utf8_lossy(data),
                "received Colibri SCTP message"
            );
            if let Some(ColibriEvent::DominantSpeakerChanged { endpoint_id, .. }) =
                parse_colibri_message(data)
            {
                return Some(PeerOutput::DominantSpeakerChanged(endpoint_id));
            }
        }
        None
    }

    fn send_colibri_constraints(&mut self) {
        let ColibriChannel::Open(cid) = self.colibri_channel else {
            return;
        };
        let payload = encode_receiver_video_constraints(&self.video_constraints);
        if let Some(mut channel) = self.rtc.channel(cid) {
            debug!(payload = %payload, "sending Colibri ReceiverVideoConstraints over SCTP");
            if let Err(err) = channel.write(false, payload.as_bytes()) {
                warn!(error = %err, "Colibri SCTP write failed");
            }
        }
    }
    /// Packetizes and sends one raw RFC 6386 VP8 frame over the negotiated video RTP track.
    ///
    /// Returns `true` if at least one RTP packet was handed to `str0m`.
    pub fn send_vp8_frame(&mut self, vp8_data: &[u8], now: Instant) -> bool {
        if self.video_tx.muted || !self.connected || vp8_data.is_empty() {
            return false;
        }
        let (Some(mid), Some(pt)) = (self.video_mid, self.video_tx.vp8_pt) else {
            return false;
        };
        let packets = packetize_vp8_frame(vp8_data, MAX_VP8_RTP_PAYLOAD);
        if packets.is_empty() {
            return false;
        }
        let rtp_ts = self.advance_video_rtp_timestamp(now);
        let mut direct = self.rtc.direct_api();
        let Some(stream) = direct.stream_tx_by_mid(mid, None) else {
            return false;
        };
        for pkt in packets {
            let seq_no = SeqNo::from(self.video_tx.seq_no);
            self.video_tx.seq_no = self.video_tx.seq_no.wrapping_add(1);
            let write = RtpWrite::new(pt, seq_no, rtp_ts, now, pkt.payload).marker(pkt.marker);
            stream.write_rtp(write);
        }
        true
    }

    pub(super) fn refresh_video_track(&mut self) {
        let Some(mid) = self.video_mid else {
            return;
        };
        if let Some(media) = self.rtc.media(mid) {
            let remote_pts = media.remote_pts();
            self.video_tx.vp8_pt = self
                .rtc
                .codec_config()
                .params()
                .iter()
                .find(|p| remote_pts.contains(&p.pt()) && p.spec().codec == Codec::Vp8)
                .map(str0m::format::PayloadParams::pt);
            self.sync_expected_video_rx_streams(mid);
        }
    }

    fn advance_video_rtp_timestamp(&mut self, now: Instant) -> u32 {
        let step = self
            .video_tx
            .last_tx_at
            .map_or(DEFAULT_VIDEO_TS_STEP, |prev| {
                let elapsed_ms = u64::try_from(now.saturating_duration_since(prev).as_millis())
                    .unwrap_or(u64::MAX);
                let ticks = elapsed_ms.saturating_mul(VIDEO_RTP_CLOCK_HZ) / 1000;
                u32::try_from(ticks.clamp(1, VIDEO_RTP_CLOCK_HZ)).unwrap_or(DEFAULT_VIDEO_TS_STEP)
            });
        self.video_tx.last_tx_at = Some(now);
        self.video_tx.rtp_timestamp = self.video_tx.rtp_timestamp.wrapping_add(step);
        self.video_tx.rtp_timestamp
    }

    /// Requests a rate-limited RTCP PLI keyframe for `ssrc` (e.g., on off-thread decode error).
    pub fn request_video_keyframe(&mut self, ssrc: u32, now: Instant) {
        if let Some(track) = self.video_tracks.get_mut(&ssrc)
            && track.allow_pli(now)
            && let Some(stream) = self.rtc.direct_api().stream_rx(&ssrc.into())
        {
            stream.request_keyframe(KeyframeRequestKind::Pli);
        }
    }

    pub(super) fn apply_video_sources_added(&mut self, update: &JingleSourceUpdate) {
        for src in update.video_sources() {
            self.register_video_source(src);
        }
    }

    pub(super) fn apply_video_sources_removed(&mut self, update: &JingleSourceUpdate) {
        for src in update.video_sources() {
            self.video_ssrc_to_endpoint.remove(&src.ssrc);
            self.video_tracks.remove(&src.ssrc);
            self.rtc.direct_api().remove_stream_rx(src.ssrc.into());
        }
    }

    pub(super) fn register_offer_video_sources(&mut self, offer: &JingleOffer) {
        for content in &offer.contents {
            if content.media == "video" || content.name == "video" {
                for src in &content.sources {
                    self.register_video_source(src);
                }
            }
        }
    }

    pub(super) fn sync_expected_video_rx_streams(&mut self, mid: Mid) {
        let ssrcs: Vec<u32> = self.video_ssrc_to_endpoint.keys().copied().collect();
        let mut direct = self.rtc.direct_api();
        for ssrc in ssrcs {
            direct.expect_stream_rx(ssrc.into(), None, mid, None);
        }
    }

    pub(super) fn handle_video_rtp_packet(&mut self, packet: &RtpPacket) -> Option<PeerOutput> {
        if packet.payload.is_empty() {
            return None;
        }
        let ssrc: u32 = *packet.header.ssrc;
        let endpoint_id = self.video_ssrc_to_endpoint.get(&ssrc).cloned()?;
        if !self.is_vp8_pt(packet.header.payload_type) {
            debug!(
                ssrc,
                pt = *packet.header.payload_type,
                endpoint_id = %endpoint_id,
                "dropping non-VP8 video RTP packet"
            );
            return None;
        }
        let is_new_track = !self.video_tracks.contains_key(&ssrc);
        if is_new_track && self.video_tracks.len() >= MAX_VIDEO_TRACKS {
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

        let track = self.video_tracks.entry(ssrc).or_default();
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

    fn is_vp8_pt(&self, pt: Pt) -> bool {
        self.rtc
            .codec_config()
            .params()
            .iter()
            .any(|p| p.pt() == pt && p.spec().codec == Codec::Vp8)
    }

    fn register_video_source(&mut self, src: &JingleSource) {
        let ep = src
            .endpoint_id
            .clone()
            .or_else(|| src.msid.as_deref().and_then(endpoint_from_msid));
        if let Some(endpoint) = ep {
            debug!(ssrc = src.ssrc, endpoint = %endpoint, "registered remote video SSRC");
            self.video_ssrc_to_endpoint.insert(src.ssrc, endpoint);
            if let Some(mid) = self.video_mid
                && self.rtc.media(mid).is_some()
            {
                self.rtc
                    .direct_api()
                    .expect_stream_rx(src.ssrc.into(), None, mid, None);
            }
        }
    }
}

/// Extracts the Jitsi MUC endpoint ID from a `msid` attribute (e.g. `"c4f6b7e3-video-0-1 ..."` -> `"c4f6b7e3"`).
pub(super) fn endpoint_from_msid(msid: &str) -> Option<String> {
    let stream_id = msid.split_whitespace().next()?;
    let ep = stream_id
        .split_once("-video")
        .or_else(|| stream_id.split_once("-audio"))
        .map_or(stream_id, |(prefix, _)| prefix);
    (!ep.is_empty()).then(|| ep.to_owned())
}
