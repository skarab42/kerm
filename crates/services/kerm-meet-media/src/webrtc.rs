//! Pure Sans-IO `str0m` `WebRTC` voice peer: Opus RTP encode/decode, SSRC mapping, and VU metering.

mod colibri;
mod rtp;
#[cfg(test)]
mod tests;
mod video;

use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

use kerm_meet_rt::{JingleAnswer, JingleOffer};
use str0m::{
    Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig,
    media::{MediaKind, Mid},
    net::{Protocol, Receive},
};

#[cfg(test)]
pub(crate) use self::video::DEFAULT_VIDEO_TS_STEP;
use self::{colibri::ColibriSctpState, rtp::AudioState, video::VideoState};
use crate::{
    colibri::VideoConstraints,
    error::MeetMediaError,
    jingle_sdp::{jingle_offer_to_sdp, sdp_answer_to_jingle},
    types::{AudioLevelSnapshot, VoiceState},
    video::EncodedVideoFrame,
};

/// Pure Sans-IO `WebRTC` audio/video session wrapping `str0m::Rtc`, Opus/VP8 state, and Colibri SCTP.
pub struct VoicePeer {
    rtc: Rtc,
    audio: AudioState,
    video: VideoState,
    colibri: ColibriSctpState,
    connected: bool,
    relayed: bool,
    relay_addr: Option<SocketAddr>,
    last_now: Instant,
}

impl std::fmt::Debug for VoicePeer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoicePeer")
            .field("connected", &self.connected)
            .field("relayed", &self.relayed)
            .field("muted", &self.audio.muted)
            .field("audio_mid", &self.audio.mid)
            .field("video_mid", &self.video.mid)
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
        if offer.has_sctp() {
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
        if offer.has_sctp() {
            peer.colibri.mark_pending_open();
        }
        peer.register_offer_sources(offer);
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
            audio: AudioState::new(audio_mid, initial_muted)?,
            video: VideoState::default(),
            colibri: ColibriSctpState::default(),
            connected: false,
            relayed: false,
            relay_addr: None,
            last_now: Instant::now(),
        };
        peer.refresh_track(MediaKind::Audio);
        Ok(peer)
    }

    /// Sets local microphone mute state.
    pub const fn set_muted(&mut self, muted: bool) {
        self.audio.set_muted(muted);
    }

    /// Sets local webcam mute state (gates outbound VP8 RTP transmission).
    pub const fn set_video_muted(&mut self, muted: bool) {
        self.video.set_muted(muted);
    }

    /// Updates receiver-side Colibri video constraints and sends them immediately if connected.
    pub fn set_video_constraints(&mut self, constraints: VideoConstraints) {
        self.colibri
            .set_video_constraints(&mut self.rtc, constraints);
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
        self.audio.snapshot_levels_and_decay()
    }

    /// Disconnects `str0m` cleanly.
    pub fn disconnect(&mut self) {
        self.rtc.disconnect();
    }

    fn handle_rtc_event(&mut self, event: Event) -> Option<PeerOutput> {
        match event {
            Event::Connected => {
                self.connected = true;
                self.refresh_track(MediaKind::Audio);
                self.refresh_track(MediaKind::Video);
                self.colibri.on_connected(&mut self.rtc);
                Some(PeerOutput::StateChanged(VoiceState::Connected {
                    relayed: self.relayed,
                }))
            }
            Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                self.connected = false;
                Some(PeerOutput::StateChanged(VoiceState::Disconnected))
            }
            Event::MediaAdded(added) => {
                match added.kind {
                    MediaKind::Audio => self.audio.mid = Some(added.mid),
                    MediaKind::Video => self.video.mid = Some(added.mid),
                }
                self.refresh_track(added.kind);
                None
            }
            Event::KeyframeRequest(_) => Some(PeerOutput::KeyframeRequested),
            Event::ChannelOpen(cid, label) => {
                self.colibri.on_open(&mut self.rtc, cid, &label);
                None
            }
            Event::ChannelClose(cid) => {
                self.colibri.on_close(cid);
                None
            }
            Event::ChannelData(data) => self.colibri.on_data(data.id, &data.data),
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
