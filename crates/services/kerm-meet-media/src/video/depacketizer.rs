//! Pure RFC 7741 VP8 RTP payload depacketizer and single-frame reassembler.

/// Maximum reassembled VP8 frame size accepted (512 `KiB`) to bound memory on corrupt streams.
pub(super) const MAX_VP8_FRAME_BYTES: usize = 512 * 1024;

/// Result of feeding one VP8 RTP packet into [`Vp8RtpAssembler`].
#[derive(Debug, PartialEq, Eq)]
pub(super) enum AssemblerOutput {
    /// More packets are needed to complete the current frame.
    Incomplete,
    /// A complete VP8 frame was reassembled (`marker == true`).
    Frame {
        /// Raw RFC 6386 VP8 frame bytes starting at the 3-byte frame tag.
        data: Vec<u8>,
        /// True when bit 0 of the VP8 frame tag is `0` (intra/keyframe).
        is_keyframe: bool,
    },
    /// Packet loss or malformed payload corrupted the in-flight frame; request a keyframe.
    Corrupt,
}

/// Stateful per-SSRC RFC 7741 VP8 RTP frame reassembler.
#[derive(Debug, Default)]
pub(super) struct Vp8RtpAssembler {
    buf: Vec<u8>,
    active_ts: Option<u32>,
    last_seq: Option<u16>,
    corrupted: bool,
}

impl Vp8RtpAssembler {
    /// Feeds one RTP packet (`seq`, `timestamp`, `marker`, `payload`) and returns any completed frame.
    pub(super) fn push_packet(
        &mut self,
        seq: u16,
        timestamp: u32,
        marker: bool,
        payload: &[u8],
    ) -> AssemblerOutput {
        let Some((start_of_frame, vp8_slice)) = parse_vp8_descriptor(payload) else {
            self.reset_corrupt();
            return AssemblerOutput::Corrupt;
        };

        if start_of_frame {
            if !self.begin_frame(seq, timestamp, vp8_slice) {
                return AssemblerOutput::Corrupt;
            }
        } else if !self.can_continue(seq, timestamp) {
            self.last_seq = Some(seq);
            self.reset_corrupt();
            return AssemblerOutput::Corrupt;
        } else {
            self.last_seq = Some(seq);
        }

        if self.buf.len().saturating_add(vp8_slice.len()) > MAX_VP8_FRAME_BYTES {
            self.reset_corrupt();
            return AssemblerOutput::Corrupt;
        }
        self.buf.extend_from_slice(vp8_slice);

        if !marker {
            return AssemblerOutput::Incomplete;
        }
        self.finish_frame()
    }

    fn begin_frame(&mut self, seq: u16, timestamp: u32, vp8_slice: &[u8]) -> bool {
        let is_keyframe = (vp8_slice[0] & 0x01) == 0;
        let needs_keyframe = self.corrupted
            || self.active_ts.is_some()
            || self
                .last_seq
                .is_some_and(|prev| seq != prev.wrapping_add(1));
        self.last_seq = Some(seq);
        if needs_keyframe && !is_keyframe {
            self.reset_corrupt();
            return false;
        }
        self.buf.clear();
        self.active_ts = Some(timestamp);
        self.corrupted = false;
        true
    }

    fn can_continue(&self, seq: u16, timestamp: u32) -> bool {
        !self.corrupted
            && self.active_ts == Some(timestamp)
            && self
                .last_seq
                .is_some_and(|prev| seq == prev.wrapping_add(1))
    }

    fn finish_frame(&mut self) -> AssemblerOutput {
        self.active_ts = None;
        if self.corrupted || self.buf.is_empty() {
            self.buf.clear();
            self.corrupted = false;
            return AssemblerOutput::Corrupt;
        }
        let data = std::mem::take(&mut self.buf);
        let is_keyframe = (data[0] & 0x01) == 0;
        AssemblerOutput::Frame { data, is_keyframe }
    }

    fn reset_corrupt(&mut self) {
        self.buf.clear();
        self.active_ts = None;
        self.corrupted = true;
    }
}

/// Strips the RFC 7741 VP8 payload descriptor and returns `(is_frame_start, vp8_payload)`.
///
/// `is_frame_start` is true when `S == 1` and `PID == 0`.
pub(super) fn parse_vp8_descriptor(payload: &[u8]) -> Option<(bool, &[u8])> {
    let b0 = *payload.first()?;
    let has_ext = (b0 & 0x80) != 0;
    let start_of_partition = (b0 & 0x10) != 0;
    let pid = b0 & 0x07;
    let mut offset = 1_usize;

    if has_ext {
        let ext = *payload.get(offset)?;
        offset += 1;
        if (ext & 0x80) != 0 {
            let pid_hi = *payload.get(offset)?;
            offset += 1;
            if (pid_hi & 0x80) != 0 {
                let _pid_lo = *payload.get(offset)?;
                offset += 1;
            }
        }
        if (ext & 0x40) != 0 {
            let _tl0 = *payload.get(offset)?;
            offset += 1;
        }
        if (ext & 0x30) != 0 {
            let _tid_key = *payload.get(offset)?;
            offset += 1;
        }
    }

    let vp8_data = payload.get(offset..)?;
    if vp8_data.is_empty() {
        return None;
    }
    Some((start_of_partition && pid == 0, vp8_data))
}

#[cfg(test)]
mod tests {
    use super::{AssemblerOutput, Vp8RtpAssembler, parse_vp8_descriptor};

    #[test]
    fn parses_basic_and_extended_rfc7741_descriptors() {
        // Basic: S=1, PID=0 -> 0x10
        assert_eq!(
            parse_vp8_descriptor(&[0x10, 0x30, 0x01, 0x00]),
            Some((true, &[0x30, 0x01, 0x00][..]))
        );
        // Extended: X=1, S=1, PID=0 (0x90); I=1, L=1, T=1 (0xE0); 15-bit PictureID (0x81, 0x23); TL0=0x05; TID=0x40
        let ext = [0x90, 0xE0, 0x81, 0x23, 0x05, 0x40, 0xAA, 0xBB];
        assert_eq!(parse_vp8_descriptor(&ext), Some((true, &[0xAA, 0xBB][..])));
        // Truncated descriptor returns None
        assert_eq!(parse_vp8_descriptor(&[0x90, 0x80, 0x81]), None);
        assert_eq!(parse_vp8_descriptor(&[0x10]), None);
    }

    #[test]
    fn reassembles_multipacket_keyframe_and_drops_on_sequence_gap() {
        let mut asm = Vp8RtpAssembler::default();
        assert_eq!(
            asm.push_packet(10, 90_000, false, &[0x10, 0x00, 0x01]),
            AssemblerOutput::Incomplete
        );
        assert_eq!(
            asm.push_packet(11, 90_000, true, &[0x00, 0x02, 0x03]),
            AssemblerOutput::Frame {
                data: vec![0x00, 0x01, 0x02, 0x03],
                is_keyframe: true,
            }
        );

        // Gap between seq 12 and seq 14 drops frame as Corrupt
        assert_eq!(
            asm.push_packet(12, 93_000, false, &[0x10, 0x01, 0xAA]),
            AssemblerOutput::Incomplete
        );
        assert_eq!(
            asm.push_packet(14, 93_000, true, &[0x00, 0xBB]),
            AssemblerOutput::Corrupt
        );
    }

    #[test]
    fn flags_corrupt_on_missing_marker_or_interframe_gap_and_recovers_on_keyframe() {
        let mut asm = Vp8RtpAssembler::default();
        // Start frame 1 (marker packet seq=11 lost)
        assert_eq!(
            asm.push_packet(10, 90_000, false, &[0x10, 0x00, 0x01]),
            AssemblerOutput::Incomplete
        );
        // Frame 2 is an interframe -> must flag Corrupt so caller sends PLI
        assert_eq!(
            asm.push_packet(12, 93_000, true, &[0x10, 0x01, 0xAA]),
            AssemblerOutput::Corrupt
        );
        // Keyframe after gap recovers cleanly
        assert_eq!(
            asm.push_packet(15, 96_000, true, &[0x10, 0x00, 0xCC]),
            AssemblerOutput::Frame {
                data: vec![0x00, 0xCC],
                is_keyframe: true,
            }
        );
        // Whole frame lost (seq 16 missing) before interframe at seq 17 -> Corrupt
        assert_eq!(
            asm.push_packet(17, 99_000, true, &[0x10, 0x01, 0xDD]),
            AssemblerOutput::Corrupt
        );
    }

    #[test]
    fn handles_u16_sequence_wraparound_and_max_frame_cap() {
        let mut asm = Vp8RtpAssembler::default();
        assert_eq!(
            asm.push_packet(u16::MAX, 90_000, false, &[0x10, 0x00, 0x11]),
            AssemblerOutput::Incomplete
        );
        assert_eq!(
            asm.push_packet(0, 90_000, true, &[0x00, 0x22]),
            AssemblerOutput::Frame {
                data: vec![0x00, 0x11, 0x22],
                is_keyframe: true,
            }
        );

        let mut oversized = vec![0x10, 0x00];
        oversized.resize(super::MAX_VP8_FRAME_BYTES + 2, 0xFF);
        assert_eq!(
            asm.push_packet(1, 93_000, true, &oversized),
            AssemblerOutput::Corrupt
        );
    }

    #[test]
    fn rejects_contiguous_interframe_after_mid_frame_loss_until_keyframe() {
        let mut asm = Vp8RtpAssembler::default();
        // Start keyframe at seq=10, then drop seq=11.
        assert_eq!(
            asm.push_packet(10, 90_000, false, &[0x10, 0x00, 0x01]),
            AssemblerOutput::Incomplete
        );
        // Continuation packet seq=12 (S=0, marker=true) detects the gap and marks stream corrupt.
        assert_eq!(
            asm.push_packet(12, 90_000, true, &[0x00, 0x02]),
            AssemblerOutput::Corrupt
        );
        // Next frame is an interframe with contiguous seq=13 (S=1, marker=true):
        // must remain Corrupt until a recovery keyframe arrives.
        assert_eq!(
            asm.push_packet(13, 93_000, true, &[0x10, 0x01, 0xAA]),
            AssemblerOutput::Corrupt
        );
        // Subsequent recovery keyframe clears corrupted state and emits the frame.
        assert_eq!(
            asm.push_packet(14, 96_000, true, &[0x10, 0x00, 0xBB]),
            AssemblerOutput::Frame {
                data: vec![0x00, 0xBB],
                is_keyframe: true,
            }
        );
    }
}
