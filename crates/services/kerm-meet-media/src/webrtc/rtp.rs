//! Inbound RTP/Opus demuxing, track payload resolution, and Jingle SSRC lifecycle for [`VoicePeer`].

use std::time::Instant;

use kerm_meet_rt::{JingleOffer, JingleSource, JingleSourceUpdate};
use str0m::{
    format::Codec,
    media::{MediaData, Mid, Pt},
    rtp::{ExtensionValues, RtpPacket, RtpWrite, SeqNo},
};
use tracing::{debug, warn};

use super::{PeerOutput, VoicePeer};
use crate::{
    codec::{OpusDecoder, VU_FLOOR, rfc6464_level_to_vu, rms_vu_level, vu_to_rfc6464_dbov},
    types::{OPUS_FRAME_SAMPLES, OPUS_FRAME_SAMPLES_U32},
};

impl VoicePeer {
    /// Encodes and writes one 20 ms mono 48 kHz frame to the negotiated Opus audio track.
    pub fn send_pcm_frame(&mut self, pcm: &[f32], now: Instant) {
        if self.muted || !self.connected || pcm.len() != OPUS_FRAME_SAMPLES {
            if self.muted {
                self.local_level = 0.0;
            }
            return;
        }
        let level = rms_vu_level(pcm);
        self.local_level = level;

        let (Some(mid), Some(pt)) = (self.audio_mid, self.opus_pt) else {
            return;
        };
        let packet = match self.encoder.encode_frame(pcm) {
            Ok(packet) => packet,
            Err(err) => {
                debug!(error = %err, "Opus frame encode failed");
                return;
            }
        };
        let seq_no = SeqNo::from(self.tx_seq_no);
        self.tx_seq_no = self.tx_seq_no.wrapping_add(1);
        let rtp_ts = self.rtp_timestamp;
        self.rtp_timestamp = self.rtp_timestamp.wrapping_add(OPUS_FRAME_SAMPLES_U32);

        if let Some(stream) = self.rtc.direct_api().stream_tx_by_mid(mid, None) {
            let dbov = vu_to_rfc6464_dbov(level);
            let ext_vals = ExtensionValues {
                audio_level: Some(-dbov),
                voice_activity: Some(level > VU_FLOOR),
                ..Default::default()
            };
            let write = RtpWrite::new(pt, seq_no, rtp_ts, now, packet).ext_vals(ext_vals);
            stream.write_rtp(write);
        }
    }
    /// Registers newly announced remote audio and video SSRCs (`source-add`).
    pub fn apply_sources_added(&mut self, update: &JingleSourceUpdate) {
        for src in update.audio_sources() {
            self.register_source(src);
        }
        self.apply_video_sources_added(update);
    }

    /// Removes departed remote audio and video SSRCs (`source-remove`).
    pub fn apply_sources_removed(&mut self, update: &JingleSourceUpdate) {
        for src in update.audio_sources() {
            if let Some(ep) = self.ssrc_to_endpoint.remove(&src.ssrc) {
                self.rtc.direct_api().remove_stream_rx(src.ssrc.into());
                self.decoders.remove(&src.ssrc);
                if !self.ssrc_to_endpoint.values().any(|other| other == &ep) {
                    self.remote_levels.remove(&ep);
                }
            }
        }
        self.apply_video_sources_removed(update);
    }

    pub(super) fn refresh_audio_track(&mut self) {
        let Some(mid) = self.audio_mid else {
            return;
        };
        if self.rtc.media(mid).is_none() {
            return;
        }
        self.opus_pt = self.find_remote_pt(mid, Codec::Opus);
        let ssrcs: Vec<u32> = self.ssrc_to_endpoint.keys().copied().collect();
        self.expect_rx_ssrcs(Some(mid), ssrcs);
    }

    pub(super) fn handle_rtp_packet(&mut self, packet: &RtpPacket) -> Option<PeerOutput> {
        if packet.payload.is_empty() || !self.is_codec_pt(packet.header.payload_type, Codec::Opus) {
            return None;
        }
        let ssrc: u32 = *packet.header.ssrc;
        let key = self.resolve_ssrc_sender_key(ssrc);
        self.decode_audio_packet(
            ssrc,
            key,
            &packet.payload,
            packet.header.ext_vals.audio_level,
        )
    }

    pub(super) fn handle_media_data(&mut self, data: &MediaData) -> Option<PeerOutput> {
        if data.params.spec().codec != Codec::Opus || data.data.is_empty() {
            return None;
        }
        let key = data.mid.to_string();
        self.decode_audio_packet(0, key, &data.data, data.ext_vals.audio_level)
    }

    pub(super) fn register_offer_sources(&mut self, offer: &JingleOffer) {
        for content in &offer.contents {
            if content.is_media("audio") {
                for src in &content.sources {
                    self.register_source(src);
                }
            }
        }
    }

    pub(super) fn find_remote_pt(&self, mid: Mid, codec: Codec) -> Option<Pt> {
        let remote_pts = self.rtc.media(mid)?.remote_pts();
        self.rtc
            .codec_config()
            .params()
            .iter()
            .find(|p| remote_pts.contains(&p.pt()) && p.spec().codec == codec)
            .map(str0m::format::PayloadParams::pt)
    }

    pub(super) fn is_codec_pt(&self, pt: Pt, codec: Codec) -> bool {
        self.rtc
            .codec_config()
            .params()
            .iter()
            .any(|p| p.pt() == pt && p.spec().codec == codec)
    }

    pub(super) fn expect_rx_ssrcs(
        &mut self,
        mid: Option<Mid>,
        ssrcs: impl IntoIterator<Item = u32>,
    ) {
        let Some(mid) = mid else {
            return;
        };
        if self.rtc.media(mid).is_none() {
            return;
        }
        let mut direct = self.rtc.direct_api();
        for ssrc in ssrcs {
            direct.expect_stream_rx(ssrc.into(), None, mid, None);
        }
    }

    pub(super) fn resolve_source_endpoint(src: &JingleSource) -> Option<String> {
        src.endpoint_id
            .clone()
            .or_else(|| src.msid.as_deref().and_then(endpoint_from_msid))
    }

    fn decode_audio_packet(
        &mut self,
        ssrc: u32,
        key: String,
        payload: &[u8],
        ext_audio_level: Option<i8>,
    ) -> Option<PeerOutput> {
        let decoder = match self.decoders.entry(ssrc) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => match OpusDecoder::new_mono() {
                Ok(dec) => v.insert(dec),
                Err(err) => {
                    warn!(ssrc, error = %err, "failed to initialize Opus decoder");
                    return None;
                }
            },
        };
        let pcm = match decoder.decode_packet(payload) {
            Ok(pcm) => pcm,
            Err(err) => {
                debug!(ssrc, error = %err, "Opus packet decode failed");
                return None;
            }
        };
        let level = ext_audio_level.map_or_else(|| rms_vu_level(&pcm), rfc6464_level_to_vu);
        if level > VU_FLOOR {
            self.remote_levels.insert(key, level);
        }
        Some(PeerOutput::DecodedAudio { ssrc, pcm })
    }

    fn resolve_ssrc_sender_key(&self, ssrc: u32) -> String {
        self.ssrc_to_endpoint
            .get(&ssrc)
            .cloned()
            .unwrap_or_else(|| format!("ssrc:{ssrc}"))
    }

    fn register_source(&mut self, src: &JingleSource) {
        if let Some(endpoint) = Self::resolve_source_endpoint(src) {
            self.ssrc_to_endpoint.insert(src.ssrc, endpoint);
            self.expect_rx_ssrcs(self.audio_mid, [src.ssrc]);
        }
    }
}

/// Extracts the Jitsi MUC endpoint ID from a `msid` attribute (e.g. `"c4f6b7e3-video-0-1 ..."` -> `"c4f6b7e3"`).
fn endpoint_from_msid(msid: &str) -> Option<String> {
    let stream_id = msid.split_whitespace().next()?;
    let ep = stream_id
        .split_once("-video")
        .or_else(|| stream_id.split_once("-audio"))
        .map_or(stream_id, |(prefix, _)| prefix);
    (!ep.is_empty()).then(|| ep.to_owned())
}
