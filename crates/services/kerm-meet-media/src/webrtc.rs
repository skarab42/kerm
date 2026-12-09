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
    channel::ChannelConfig,
    media::{MediaKind, Mid, Pt},
    net::{Protocol, Receive},
};

use self::video::{ColibriChannel, VideoTxState};
use crate::{
    codec::{OpusDecoder, OpusEncoder, decay_vu},
    colibri::VideoConstraints,
    error::MeetMediaError,
    jingle_sdp::{jingle_offer_to_sdp, sdp_answer_to_jingle},
    types::{AudioLevelSnapshot, VoiceState},
    video::{EncodedVideoFrame, Vp8RtpTrack},
};

const VU_FLOOR: f32 = 0.02;

/// Pure Sans-IO `WebRTC` audio session wrapping `str0m::Rtc`, Opus codec, and per-peer VU state.
pub struct VoicePeer {
    rtc: Rtc,
    audio_mid: Option<Mid>,
    video_mid: Option<Mid>,
    opus_pt: Option<Pt>,
    tx_seq_no: u64,
    rtp_timestamp: u32,
    video_tx: VideoTxState,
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
    colibri_channel: ColibriChannel,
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
    /// Remote peer or JVB requested a keyframe (RTCP PLI/FIR) for our local video stream.
    KeyframeRequested,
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
        if offer.contents.iter().any(|c| c.transport.sctpmap.is_some()) {
            // JVB runs as DTLS client (when we answer passive) AND SCTP server, so start SCTP as client.
            rtc.direct_api().start_sctp(true);
        }
        let sdp_answer = rtc
            .sdp_api()
            .accept_offer(sdp_offer)
            .map_err(|err| MeetMediaError::WebRtc(format!("accept_offer failed: {err}")))?;
        let jingle_answer = sdp_answer_to_jingle(offer, &sdp_answer, "")?;

        let mut peer = Self::from_rtc(rtc, None, initial_muted)?;
        peer.relay_addr = relay_addr;
        peer.last_now = now;
        if offer.contents.iter().any(|c| c.transport.sctpmap.is_some()) {
            peer.colibri_channel = ColibriChannel::PendingOpen;
        }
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
            video_tx: VideoTxState::default(),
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
            colibri_channel: ColibriChannel::Disabled,
            video_constraints: VideoConstraints::default(),
            last_now: Instant::now(),
        };
        peer.refresh_audio_track();
        Ok(peer)
    }

    /// Marks SCTP as offered so `VoicePeer` opens `"JVB data channel"` on connect (used in tests).
    pub const fn enable_client_colibri_channel(&mut self) {
        self.colibri_channel = ColibriChannel::PendingOpen;
    }

    /// Sets local microphone mute state.
    pub const fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if muted {
            self.local_level = 0.0;
        }
    }

    /// Sets local webcam mute state (gates outbound VP8 RTP transmission).
    pub const fn set_video_muted(&mut self, muted: bool) {
        self.video_tx.muted = muted;
        if muted {
            self.video_tx.last_tx_at = None;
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
        match Receive::new(Protocol::Udp, source, destination, data) {
            Ok(recv) => {
                if let Err(err) = self.rtc.handle_input(Input::Receive(now, recv)) {
                    tracing::warn!(error = %err, "str0m handle_input(Receive) failed");
                }
            }
            Err(err) => {
                tracing::debug!(error = %err, "ignoring malformed UDP packet for str0m");
            }
        }
    }

    /// Advances `str0m` internal timers.
    pub fn handle_timeout(&mut self, now: Instant) {
        self.last_now = now;
        if let Err(err) = self.rtc.handle_input(Input::Timeout(now)) {
            tracing::warn!(error = %err, "str0m handle_input(Timeout) failed");
        }
    }

    /// Polls one output step from `str0m` until [`PeerOutput::Timeout`] is reached.
    pub fn poll_step(&mut self) -> Option<PeerOutput> {
        loop {
            let output = match self.rtc.poll_output() {
                Ok(out) => out,
                Err(err) => {
                    tracing::warn!(error = %err, "str0m poll_output failed");
                    return None;
                }
            };
            match output {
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
                self.refresh_video_track();
                if self.colibri_channel == ColibriChannel::PendingOpen {
                    let cfg = ChannelConfig {
                        label: "JVB data channel".to_owned(),
                        protocol: "http://jitsi.org/protocols/colibri".to_owned(),
                        ..Default::default()
                    };
                    let _ = self.rtc.direct_api().create_data_channel(cfg);
                }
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
                self.refresh_video_track();
                None
            }
            Event::KeyframeRequest(_) => Some(PeerOutput::KeyframeRequested),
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
