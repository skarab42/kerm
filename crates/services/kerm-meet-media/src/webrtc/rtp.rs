//! Inbound RTP/Opus demuxing, track payload resolution, and Jingle SSRC lifecycle for [`VoicePeer`].

use std::time::Instant;

use kerm_meet_rt::{JingleOffer, JingleSource, JingleSourceUpdate};
use str0m::{
    format::Codec,
    media::{MediaData, Mid, Pt},
    rtp::{ExtensionValues, RtpPacket, RtpWrite, SeqNo},
};
use tracing::{debug, warn};

use super::{PeerOutput, VU_FLOOR, VoicePeer};
use crate::{
    codec::{OpusDecoder, rfc6464_level_to_vu, rms_vu_level, vu_to_rfc6464_dbov},
    types::OPUS_FRAME_SAMPLES,
};

const OPUS_FRAME_SAMPLES_U32: u32 = 960;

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
        if let Some(media) = self.rtc.media(mid) {
            let remote_pts = media.remote_pts();
            self.opus_pt = self
                .rtc
                .codec_config()
                .params()
                .iter()
                .find(|p| remote_pts.contains(&p.pt()) && p.spec().codec == Codec::Opus)
                .map(str0m::format::PayloadParams::pt);
            self.sync_expected_rx_streams(mid);
        }
    }

    pub(super) fn handle_rtp_packet(&mut self, packet: &RtpPacket) -> Option<PeerOutput> {
        if packet.payload.is_empty() || !self.is_opus_pt(packet.header.payload_type) {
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
            if content.media == "audio" || content.name == "audio" {
                for src in &content.sources {
                    self.register_source(src);
                }
            }
        }
    }

    fn sync_expected_rx_streams(&mut self, mid: Mid) {
        let ssrcs: Vec<u32> = self.ssrc_to_endpoint.keys().copied().collect();
        let mut direct = self.rtc.direct_api();
        for ssrc in ssrcs {
            direct.expect_stream_rx(ssrc.into(), None, mid, None);
        }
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

    fn is_opus_pt(&self, pt: Pt) -> bool {
        self.rtc
            .codec_config()
            .params()
            .iter()
            .any(|p| p.pt() == pt && p.spec().codec == Codec::Opus)
    }

    fn resolve_ssrc_sender_key(&self, ssrc: u32) -> String {
        self.ssrc_to_endpoint
            .get(&ssrc)
            .cloned()
            .unwrap_or_else(|| format!("ssrc:{ssrc}"))
    }

    fn register_source(&mut self, src: &JingleSource) {
        let ep = src.endpoint_id.clone().or_else(|| {
            src.msid
                .as_deref()
                .and_then(super::video::endpoint_from_msid)
        });
        if let Some(endpoint) = ep {
            self.ssrc_to_endpoint.insert(src.ssrc, endpoint);
            if let Some(mid) = self.audio_mid
                && self.rtc.media(mid).is_some()
            {
                self.rtc
                    .direct_api()
                    .expect_stream_rx(src.ssrc.into(), None, mid, None);
            }
        }
    }
}
