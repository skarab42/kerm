//! Pure Sans-IO `str0m` `WebRTC` voice peer: Opus RTP encode/decode, SSRC mapping, and VU metering.

mod rtp;
mod video;

use std::{
    collections::HashMap,
    net::SocketAddr,
    time::{Duration, Instant},
};

use kerm_meet_rt::{JingleAnswer, JingleOffer};
use str0m::{
    Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig,
    channel::ChannelId,
    media::{MediaKind, Mid, Pt},
    net::{Protocol, Receive},
    rtp::{ExtensionValues, RtpWrite, SeqNo},
};

use crate::{
    codec::{OpusDecoder, OpusEncoder, decay_vu, rms_vu_level, vu_to_rfc6464_dbov},
    colibri::VideoConstraints,
    error::MeetMediaError,
    jingle_sdp::{jingle_offer_to_sdp, sdp_answer_to_jingle},
    types::{AudioLevelSnapshot, OPUS_FRAME_SAMPLES, VoiceState},
    video::{EncodedVideoFrame, Vp8RtpTrack},
};

const VU_FLOOR: f32 = 0.02;
const OPUS_FRAME_SAMPLES_U32: u32 = 960;

/// Pure Sans-IO `WebRTC` audio session wrapping `str0m::Rtc`, Opus codec, and per-peer VU state.
pub struct VoicePeer {
    rtc: Rtc,
    audio_mid: Option<Mid>,
    video_mid: Option<Mid>,
    opus_pt: Option<Pt>,
    tx_seq_no: u64,
    rtp_timestamp: u32,
    encoder: OpusEncoder,
    decoders: HashMap<u32, OpusDecoder>,
    ssrc_to_endpoint: HashMap<u32, String>,
    video_ssrc_to_endpoint: HashMap<u32, String>,
    video_tracks: HashMap<u32, Vp8RtpTrack>,
    remote_levels: HashMap<String, f32>,
    local_level: f32,
    muted: bool,
    connected: bool,
    relayed: bool,
    relay_addr: Option<SocketAddr>,
    colibri_channel: Option<ChannelId>,
    video_constraints: VideoConstraints,
    last_now: Instant,
}

impl std::fmt::Debug for VoicePeer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoicePeer")
            .field("connected", &self.connected)
            .field("relayed", &self.relayed)
            .field("muted", &self.muted)
            .field("audio_mid", &self.audio_mid)
            .finish_non_exhaustive()
    }
}

/// Output produced by [`VoicePeer::poll_step`].
#[derive(Debug)]
pub enum PeerOutput {
    /// Outbound UDP/TURN packet to send to `destination`.
    Transmit {
        /// Local candidate address this packet originates from.
        source: SocketAddr,
        /// Remote peer destination address.
        destination: SocketAddr,
        /// Raw STUN/DTLS/SRTP bytes.
        contents: Vec<u8>,
    },
    /// Next wall-clock deadline when [`VoicePeer::handle_timeout`] must be called.
    Timeout(Instant),
    /// Decoded mono 48 kHz PCM samples from `ssrc` ready for mixing and playback.
    DecodedAudio {
        /// Remote RTP SSRC (`0` in legacy frame mode).
        ssrc: u32,
        /// Decoded mono 48 kHz `f32` samples.
        pcm: Vec<f32>,
    },
    /// Connection state transitioned.
    StateChanged(VoiceState),
    /// JVB reported a new dominant speaker endpoint ID via Colibri.
    DominantSpeakerChanged(String),
    /// Reassembled remote VP8 video frame ready for off-thread decoding.
    EncodedVideo(EncodedVideoFrame),
}

impl VoicePeer {
    /// Accepts a Jingle `session-initiate` offer and produces the corresponding [`JingleAnswer`].
    ///
    /// # Errors
    /// Returns [`MeetMediaError`] if Opus init, SDP conversion, or `str0m` negotiation fails.
    pub fn from_jingle_offer(
        offer: &JingleOffer,
        local_addr: SocketAddr,
        relay_addr: Option<SocketAddr>,
        initial_muted: bool,
        now: Instant,
    ) -> Result<(Self, JingleAnswer), MeetMediaError> {
        let mut rtc = RtcConfig::new()
            .clear_codecs()
            .enable_opus(true, false)
            .enable_vp8(true)
            .set_rtp_mode(true)
            .build(now);
        let host_cand = Candidate::host(local_addr, "udp")
            .map_err(|err| MeetMediaError::WebRtc(format!("host candidate failed: {err}")))?;
        rtc.add_local_candidate(host_cand);

        if let Some(r_addr) = relay_addr {
            let rel_cand = Candidate::relayed(r_addr, local_addr, "udp")
                .map_err(|err| MeetMediaError::WebRtc(format!("relay candidate failed: {err}")))?;
            rtc.add_local_candidate(rel_cand);
        }

        let sdp_offer = jingle_offer_to_sdp(offer)?;
        let sdp_answer = rtc
            .sdp_api()
            .accept_offer(sdp_offer)
            .map_err(|err| MeetMediaError::WebRtc(format!("accept_offer failed: {err}")))?;
        let jingle_answer = sdp_answer_to_jingle(offer, &sdp_answer, "")?;

        let mut peer = Self::from_rtc(rtc, None, initial_muted)?;
        peer.relay_addr = relay_addr;
        peer.last_now = now;
        peer.register_offer_sources(offer);
        peer.register_offer_video_sources(offer);
        Ok((peer, jingle_answer))
    }

    /// Creates a `VoicePeer` directly from an already-configured [`Rtc`] (for loopback tests).
    ///
    /// # Errors
    /// Returns [`MeetMediaError::Codec`] if Opus encoder initialization fails.
    pub fn from_rtc(
        rtc: Rtc,
        audio_mid: Option<Mid>,
        initial_muted: bool,
    ) -> Result<Self, MeetMediaError> {
        let mut peer = Self {
            rtc,
            audio_mid,
            video_mid: None,
            opus_pt: None,
            tx_seq_no: 0,
            rtp_timestamp: 0,
            encoder: OpusEncoder::new_voip()?,
            decoders: HashMap::new(),
            ssrc_to_endpoint: HashMap::new(),
            video_ssrc_to_endpoint: HashMap::new(),
            video_tracks: HashMap::new(),
            remote_levels: HashMap::new(),
            local_level: 0.0,
            muted: initial_muted,
            connected: false,
            relayed: false,
            relay_addr: None,
            colibri_channel: None,
            video_constraints: VideoConstraints::default(),
            last_now: Instant::now(),
        };
        peer.refresh_audio_track();
        Ok(peer)
    }

    /// Sets local microphone mute state.
    pub const fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if muted {
            self.local_level = 0.0;
        }
    }

    /// Returns `true` once ICE and DTLS-SRTP are connected.
    #[must_use]
    pub const fn is_connected(&self) -> bool {
        self.connected
    }

    /// Feeds an inbound UDP or TURN-relayed datagram into `str0m`.
    pub fn handle_receive(
        &mut self,
        source: SocketAddr,
        destination: SocketAddr,
        data: &[u8],
        now: Instant,
    ) {
        self.last_now = now;
        if let Ok(recv) = Receive::new(Protocol::Udp, source, destination, data) {
            let _ = self.rtc.handle_input(Input::Receive(now, recv));
        }
    }

    /// Advances `str0m` internal timers.
    pub fn handle_timeout(&mut self, now: Instant) {
        self.last_now = now;
        let _ = self.rtc.handle_input(Input::Timeout(now));
    }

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
        let Ok(packet) = self.encoder.encode_frame(pcm) else {
            return;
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

    /// Polls one output step from `str0m` until [`PeerOutput::Timeout`] is reached.
    pub fn poll_step(&mut self) -> Option<PeerOutput> {
        loop {
            match self.rtc.poll_output().ok()? {
                Output::Transmit(tx) => {
                    if self.relay_addr == Some(tx.source) {
                        self.relayed = true;
                    }
                    return Some(PeerOutput::Transmit {
                        source: tx.source,
                        destination: tx.destination,
                        contents: tx.contents.to_vec(),
                    });
                }
                Output::Timeout(at) => return Some(PeerOutput::Timeout(at)),
                Output::Event(ev) => {
                    if let Some(out) = self.handle_rtc_event(ev) {
                        return Some(out);
                    }
                }
            }
        }
    }

    /// Applies gentle decay and returns the current VU-meter snapshot.
    pub fn snapshot_levels_and_decay(&mut self) -> AudioLevelSnapshot {
        self.local_level = decay_vu(self.local_level);
        for val in self.remote_levels.values_mut() {
            *val = decay_vu(*val);
        }
        self.remote_levels.retain(|_, v| *v > 0.0);
        AudioLevelSnapshot {
            local_level: self.local_level,
            remote_levels: self.remote_levels.clone(),
        }
    }

    /// Disconnects `str0m` cleanly.
    pub fn disconnect(&mut self) {
        self.rtc.disconnect();
    }

    fn handle_rtc_event(&mut self, event: Event) -> Option<PeerOutput> {
        match event {
            Event::Connected => {
                self.connected = true;
                self.refresh_audio_track();
                Some(PeerOutput::StateChanged(VoiceState::Connected {
                    relayed: self.relayed,
                }))
            }
            Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                self.connected = false;
                Some(PeerOutput::StateChanged(VoiceState::Disconnected))
            }
            Event::MediaAdded(added) if added.kind == MediaKind::Audio => {
                self.audio_mid = Some(added.mid);
                self.refresh_audio_track();
                None
            }
            Event::MediaAdded(added) if added.kind == MediaKind::Video => {
                self.video_mid = Some(added.mid);
                self.sync_expected_video_rx_streams(added.mid);
                None
            }
            Event::ChannelOpen(cid, label) => {
                self.handle_colibri_open(cid, &label);
                None
            }
            Event::ChannelClose(cid) => {
                self.handle_colibri_close(cid);
                None
            }
            Event::ChannelData(data) => self.handle_colibri_data(data.id, &data.data),
            Event::RtpPacket(packet) => self
                .handle_rtp_packet(&packet)
                .or_else(|| self.handle_video_rtp_packet(&packet)),
            Event::MediaData(data) => self.handle_media_data(&data),
            _ => None,
        }
    }
}

/// Computes a safe sleep duration until `deadline` capped at `max_wait`.
#[must_use]
pub fn bounded_wait(deadline: Instant, now: Instant, max_wait: Duration) -> Duration {
    deadline.saturating_duration_since(now).min(max_wait)
}
