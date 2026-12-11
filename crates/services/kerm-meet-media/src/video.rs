//! Pure-Rust VP8 RTP receive track (`vp8-decoder`), BT.601 I420→RGBA8 conversion, and PLI throttling.

mod depacketizer;
mod encode;
pub(crate) mod encode_worker;
mod packetizer;
pub(crate) mod worker;

use std::time::{Duration, Instant};

use vp8_decoder::{DecodeError, Decoder, Picture};

use self::depacketizer::{AssemblerOutput, Vp8RtpAssembler};
pub use self::{
    encode::{DEFAULT_ENCODE_BITRATE_BPS, Vp8VideoEncoder, rgba_to_i420},
    packetizer::{MAX_VP8_RTP_PAYLOAD, Vp8RtpPacket, packetize_vp8_frame},
};

/// Default video frame rate (20 FPS) shared across capture, encoding, receive pacing, and RTP timestamps.
pub const DEFAULT_VIDEO_FPS: u32 = 20;

/// Standard RTP video clock rate in Hz (90 kHz, RFC 7741).
pub(crate) const VIDEO_RTP_CLOCK_HZ: u32 = 90_000;

/// Maximum decoded video width accepted by `kerm-meet-media`.
pub const MAX_VIDEO_WIDTH: u32 = 1280;

/// Maximum decoded video height accepted by `kerm-meet-media`.
pub const MAX_VIDEO_HEIGHT: u32 = 720;

/// Maximum concurrent remote video tracks (RTP depacketizers and VP8 decoders).
pub(crate) const MAX_VIDEO_TRACKS: usize = 16;

/// Minimum interval between emitted RGBA frames per track (derived from [`DEFAULT_VIDEO_FPS`]).
const MIN_FRAME_INTERVAL: Duration = Duration::from_millis(1_000 / DEFAULT_VIDEO_FPS as u64);

/// Minimum interval between RTCP PLI keyframe requests per track (1 second).
const PLI_MIN_INTERVAL: Duration = Duration::from_millis(1000);

/// Decoded remote RGBA8 video frame ready for terminal rendering.
#[derive(Clone, PartialEq, Eq)]
pub struct DecodedVideoFrame {
    /// Originating remote participant MUC endpoint ID.
    pub endpoint_id: String,
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Packed row-major RGBA8 bytes (`width * height * 4`).
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for DecodedVideoFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecodedVideoFrame")
            .field("endpoint_id", &self.endpoint_id)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("rgba_bytes", &self.rgba.len())
            .finish()
    }
}

/// Inbound RTP packet metadata and payload passed into [`Vp8RtpTrack::push_rtp`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct RtpVideoPacket<'a> {
    pub(crate) seq: u16,
    pub(crate) timestamp: u32,
    pub(crate) marker: bool,
    pub(crate) payload: &'a [u8],
}

/// Reassembled raw RFC 6386 VP8 frame ready for off-thread decoding.
#[derive(Clone, PartialEq, Eq)]
pub struct EncodedVideoFrame {
    /// Remote RTP SSRC that carried this frame.
    pub ssrc: u32,
    /// Originating remote participant MUC endpoint ID.
    pub endpoint_id: String,
    /// Raw RFC 6386 VP8 frame bytes starting at the 3-byte frame tag.
    pub data: Vec<u8>,
}

impl std::fmt::Debug for EncodedVideoFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EncodedVideoFrame")
            .field("ssrc", &self.ssrc)
            .field("endpoint_id", &self.endpoint_id)
            .field("bytes", &self.data.len())
            .finish()
    }
}

/// Output of feeding an RTP packet into [`Vp8RtpTrack`].
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RtpTrackOutput {
    /// Packet buffered or PLI suppressed by rate limit.
    None,
    /// Complete VP8 frame reassembled and ready for off-thread decode.
    Frame(Vec<u8>),
    /// Packet loss or malformed payload; send rate-limited RTCP PLI.
    RequestKeyframe,
}

/// Rate limiter for RTCP PLI keyframe requests (at most once per [`PLI_MIN_INTERVAL`]).
#[derive(Debug, Default)]
struct PliThrottle {
    last_pli_at: Option<Instant>,
}

impl PliThrottle {
    fn allow(&mut self, now: Instant) -> bool {
        let allowed = self
            .last_pli_at
            .is_none_or(|prev| now.saturating_duration_since(prev) >= PLI_MIN_INTERVAL);
        if allowed {
            self.last_pli_at = Some(now);
        }
        allowed
    }
}

/// Lightweight per-SSRC VP8 RTP depacketizer + PLI rate-limiter (zero decode CPU on `WebRTC` loop).
#[derive(Debug, Default)]
pub(crate) struct Vp8RtpTrack {
    assembler: Vp8RtpAssembler,
    pli_throttle: PliThrottle,
}

impl Vp8RtpTrack {
    /// Feeds one VP8 RTP packet and returns a reassembled frame or rate-limited PLI request.
    pub(crate) fn push_rtp(&mut self, pkt: RtpVideoPacket<'_>, now: Instant) -> RtpTrackOutput {
        match self
            .assembler
            .push_packet(pkt.seq, pkt.timestamp, pkt.marker, pkt.payload)
        {
            AssemblerOutput::Incomplete => RtpTrackOutput::None,
            AssemblerOutput::Corrupt => {
                if self.allow_pli(now) {
                    RtpTrackOutput::RequestKeyframe
                } else {
                    RtpTrackOutput::None
                }
            }
            AssemblerOutput::Frame { data, .. } => RtpTrackOutput::Frame(data),
        }
    }

    /// Returns `true` and updates the throttle timestamp if a PLI request is allowed at `now`.
    pub(crate) fn allow_pli(&mut self, now: Instant) -> bool {
        self.pli_throttle.allow(now)
    }
}

/// Output of decoding a reassembled VP8 frame in [`Vp8VideoTrack`].
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum VideoTrackOutput {
    /// Frame throttled by 20 FPS cap or hidden reference frame.
    None,
    /// Fresh RGBA8 frame ready for display.
    Frame {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    /// Decoder needs a keyframe (rate-limited by [`Vp8RtpTrack`] before sending RTCP PLI).
    RequestKeyframe,
}

/// Per-SSRC RFC 6386 VP8 decoder with 20 FPS emission cap.
pub(crate) struct Vp8VideoTrack {
    decoder: Decoder,
    last_emit_at: Option<Instant>,
}

impl std::fmt::Debug for Vp8VideoTrack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vp8VideoTrack")
            .field("last_emit_at", &self.last_emit_at)
            .finish_non_exhaustive()
    }
}

impl Default for Vp8VideoTrack {
    fn default() -> Self {
        Self::new()
    }
}

impl Vp8VideoTrack {
    /// Creates a fresh VP8 receive track bounded to [`MAX_VIDEO_WIDTH`] × [`MAX_VIDEO_HEIGHT`].
    #[must_use]
    pub(crate) fn new() -> Self {
        let max_pixels = u64::from(MAX_VIDEO_WIDTH) * u64::from(MAX_VIDEO_HEIGHT);
        let mut decoder = Decoder::new();
        decoder.set_max_pixels(max_pixels);
        Self {
            decoder,
            last_emit_at: None,
        }
    }

    /// Decodes a reassembled VP8 frame; skips I420→RGBA conversion when `emit_allowed` is `false`.
    pub(crate) fn decode_frame_if(
        &mut self,
        data: &[u8],
        now: Instant,
        emit_allowed: bool,
    ) -> VideoTrackOutput {
        let emit = emit_allowed && self.should_emit(now);
        match self.decoder.decode(data) {
            Ok(Some(pic)) => {
                if !emit {
                    return VideoTrackOutput::None;
                }
                let Some(rgba) = i420_to_rgba(&pic) else {
                    return VideoTrackOutput::None;
                };
                let (width, height) = (pic.width, pic.height);
                self.last_emit_at = Some(now);
                VideoTrackOutput::Frame {
                    width,
                    height,
                    rgba,
                }
            }
            Ok(None) => VideoTrackOutput::None,
            Err(DecodeError::NeedKeyframe | _) => VideoTrackOutput::RequestKeyframe,
        }
    }

    fn should_emit(&self, now: Instant) -> bool {
        self.last_emit_at
            .is_none_or(|prev| now.saturating_duration_since(prev) >= MIN_FRAME_INTERVAL)
    }
}

/// Converts a planar BT.601 studio-swing I420 [`Picture`] into packed RGBA8 bytes.
#[must_use]
pub fn i420_to_rgba(pic: &Picture<'_>) -> Option<Vec<u8>> {
    if pic.width == 0
        || pic.height == 0
        || pic.width > MAX_VIDEO_WIDTH
        || pic.height > MAX_VIDEO_HEIGHT
    {
        return None;
    }
    let width = usize::try_from(pic.width).ok()?;
    let height = usize::try_from(pic.height).ok()?;
    let mut out = vec![0_u8; width.checked_mul(height)?.checked_mul(4)?];

    for row in 0..height {
        let y_row = row.checked_mul(pic.y_stride)?;
        let uv_row = (row / 2).checked_mul(pic.uv_stride)?;
        let dst_row = row * width * 4;
        for col in 0..width {
            let luma = *pic.y.get(y_row.checked_add(col)?)?;
            let cb = *pic.u.get(uv_row.checked_add(col / 2)?)?;
            let cr = *pic.v.get(uv_row.checked_add(col / 2)?)?;
            let [red, green, blue] = yuv_to_rgb_bt601(luma, cb, cr);
            let idx = dst_row + col * 4;
            out[idx] = red;
            out[idx + 1] = green;
            out[idx + 2] = blue;
            out[idx + 3] = 255;
        }
    }
    Some(out)
}

/// Converts a single studio-swing BT.601 YUV pixel into `[r, g, b]`.
#[inline]
#[must_use]
pub(crate) fn yuv_to_rgb_bt601(y: u8, u: u8, v: u8) -> [u8; 3] {
    let y_adj = i32::from(y) - 16;
    let u_adj = i32::from(u) - 128;
    let v_adj = i32::from(v) - 128;
    let red = ((298 * y_adj + 409 * v_adj + 128) >> 8).clamp(0, 255);
    let green = ((298 * y_adj - 100 * u_adj - 208 * v_adj + 128) >> 8).clamp(0, 255);
    let blue = ((298 * y_adj + 516 * u_adj + 128) >> 8).clamp(0, 255);
    [
        u8::try_from(red).unwrap_or(0),
        u8::try_from(green).unwrap_or(0),
        u8::try_from(blue).unwrap_or(0),
    ]
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use vp8_decoder::Picture;

    use super::{
        MAX_VIDEO_WIDTH, RtpTrackOutput, RtpVideoPacket, VideoTrackOutput, Vp8RtpTrack,
        Vp8VideoTrack, i420_to_rgba,
    };

    #[test]
    fn converts_bt601_i420_black_white_and_rejects_oversized_dims() {
        let y_black = [16_u8; 4];
        let uv_neutral = [128_u8; 1];
        let pic_black = Picture {
            width: 2,
            height: 2,
            y: &y_black,
            u: &uv_neutral,
            v: &uv_neutral,
            y_stride: 2,
            uv_stride: 1,
        };
        assert_eq!(i420_to_rgba(&pic_black), Some([0, 0, 0, 255].repeat(4)));

        let y_white = [235_u8; 4];
        let pic_white = Picture {
            width: 2,
            height: 2,
            y: &y_white,
            u: &uv_neutral,
            v: &uv_neutral,
            y_stride: 2,
            uv_stride: 1,
        };
        assert_eq!(
            i420_to_rgba(&pic_white),
            Some([255, 255, 255, 255].repeat(4))
        );

        let oversized = Picture {
            width: MAX_VIDEO_WIDTH + 1,
            height: 2,
            y: &y_black,
            u: &uv_neutral,
            v: &uv_neutral,
            y_stride: 2,
            uv_stride: 1,
        };
        assert_eq!(i420_to_rgba(&oversized), None);

        let overflowing_stride = Picture {
            width: 2,
            height: 2,
            y: &y_black,
            u: &uv_neutral,
            v: &uv_neutral,
            y_stride: usize::MAX,
            uv_stride: usize::MAX,
        };
        assert_eq!(i420_to_rgba(&overflowing_stride), None);
    }

    #[test]
    fn single_pli_throttle_does_not_delay_recovery_after_suppressed_decode_error() {
        let mut rtp_track = Vp8RtpTrack::default();
        let mut decode_track = Vp8VideoTrack::new();
        let t0 = Instant::now();

        // t = 0: corrupt RTP packet (continuation without start-of-frame) emits first PLI.
        let corrupt_pkt = RtpVideoPacket {
            seq: 1,
            timestamp: 90_000,
            marker: false,
            payload: &[0x00, 0x01],
        };
        assert_eq!(
            rtp_track.push_rtp(corrupt_pkt, t0),
            RtpTrackOutput::RequestKeyframe
        );

        // t = 0.1s: decode error signals keyframe request, suppressed by Vp8RtpTrack's throttle.
        let interframe = [0x01_u8, 0x00, 0x00];
        let t1 = t0 + Duration::from_millis(100);
        assert_eq!(
            decode_track.decode_frame_if(&interframe, t1, true),
            VideoTrackOutput::RequestKeyframe
        );
        assert!(!rtp_track.allow_pli(t1));

        // t = 1.0s: decode error emits second PLI immediately at 1.0s (not delayed to 1.1s).
        let t2 = t0 + Duration::from_millis(1000);
        assert_eq!(
            decode_track.decode_frame_if(&interframe, t2, true),
            VideoTrackOutput::RequestKeyframe
        );
        assert!(rtp_track.allow_pli(t2));

        // t = 1.1s: within cooldown of the t = 1.0s PLI, suppressed again.
        assert!(!rtp_track.allow_pli(t0 + Duration::from_millis(1100)));
    }

    #[test]
    fn decodes_minimal_vp8_keyframe() {
        let mut frame = vec![
            0x10, 0x04, 0x00, // keyframe, show_frame=1, first_part_size=32
            0x9d, 0x01, 0x2a, // VP8 start code
            0x10, 0x00, // width = 16
            0x10, 0x00, // height = 16
        ];
        frame.extend_from_slice(&[0_u8; 64]);
        let mut dec = vp8_decoder::Decoder::new();
        let res = dec.decode(&frame);
        assert!(res.is_ok(), "decode failed: {res:?}");
    }

    #[test]
    fn throttles_emitted_frames_to_20_fps_and_skips_when_disallowed() {
        let mut frame = vec![0x10, 0x04, 0x00, 0x9d, 0x01, 0x2a, 0x10, 0x00, 0x10, 0x00];
        frame.extend_from_slice(&[0_u8; 64]);
        let mut track = Vp8VideoTrack::new();
        let t0 = Instant::now();

        assert!(matches!(
            track.decode_frame_if(&frame, t0, false),
            VideoTrackOutput::None
        ));
        assert!(matches!(
            track.decode_frame_if(&frame, t0, true),
            VideoTrackOutput::Frame {
                width: 16,
                height: 16,
                ..
            }
        ));
        assert_eq!(
            track.decode_frame_if(&frame, t0 + Duration::from_millis(20), true),
            VideoTrackOutput::None
        );
        assert!(matches!(
            track.decode_frame_if(&frame, t0 + Duration::from_millis(60), true),
            VideoTrackOutput::Frame {
                width: 16,
                height: 16,
                ..
            }
        ));
    }

    #[test]
    fn video_fps_derived_constants_stay_in_sync() {
        use super::{
            DEFAULT_VIDEO_FPS, MIN_FRAME_INTERVAL, VIDEO_RTP_CLOCK_HZ,
            encode::DEFAULT_KEYFRAME_INTERVAL_FRAMES,
        };
        use crate::{camera::FRAME_PACING, webrtc::DEFAULT_VIDEO_TS_STEP};

        assert_eq!(
            DEFAULT_VIDEO_TS_STEP * DEFAULT_VIDEO_FPS,
            VIDEO_RTP_CLOCK_HZ
        );
        assert_eq!(
            FRAME_PACING.as_millis(),
            1_000 / u128::from(DEFAULT_VIDEO_FPS)
        );
        assert_eq!(MIN_FRAME_INTERVAL, FRAME_PACING);
        assert_eq!(DEFAULT_KEYFRAME_INTERVAL_FRAMES, DEFAULT_VIDEO_FPS * 10);
    }
}
