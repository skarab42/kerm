//! Pure RFC 7741 VP8 RTP payload packetizer for outbound video transmission.

/// Maximum RTP payload bytes per VP8 packet (fits comfortably inside 1280-byte IPv6/TURN MTU).
pub const MAX_VP8_RTP_PAYLOAD: usize = 1200;

/// Single RFC 7741 VP8 RTP payload ready to hand to `str0m::rtp::RtpWrite`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vp8RtpPacket {
    /// 1-byte RFC 7741 VP8 payload descriptor followed by the frame slice.
    pub payload: Vec<u8>,
    /// True on the final packet of the VP8 frame (`RTP M bit`).
    pub marker: bool,
}

/// Splits one raw RFC 6386 VP8 frame into MTU-bounded RFC 7741 RTP payloads.
///
/// Uses the minimal 1-byte descriptor (`0x10` = `S=1, PID=0` on the first packet;
/// `0x00` = `S=0, PID=0` on continuation packets) and sets `marker = true` on the last packet.
#[must_use]
pub fn packetize_vp8_frame(frame: &[u8], max_payload_bytes: usize) -> Vec<Vp8RtpPacket> {
    if frame.is_empty() {
        return Vec::new();
    }
    let max_chunk = max_payload_bytes.saturating_sub(1).max(1);
    let total_chunks = frame.len().div_ceil(max_chunk);
    let mut packets = Vec::with_capacity(total_chunks);

    for (idx, chunk) in frame.chunks(max_chunk).enumerate() {
        let mut payload = Vec::with_capacity(1 + chunk.len());
        let descriptor = if idx == 0 { 0x10_u8 } else { 0x00_u8 };
        payload.push(descriptor);
        payload.extend_from_slice(chunk);
        packets.push(Vp8RtpPacket {
            payload,
            marker: idx + 1 == total_chunks,
        });
    }
    packets
}

#[cfg(test)]
mod tests {
    use super::{MAX_VP8_RTP_PAYLOAD, packetize_vp8_frame};
    use crate::video::depacketizer::{AssemblerOutput, Vp8RtpAssembler};

    #[test]
    fn handles_empty_and_single_packet_frames() {
        assert_eq!(packetize_vp8_frame(&[], MAX_VP8_RTP_PAYLOAD).len(), 0);

        let frame = vec![0x10, 0x04, 0x00, 0x9d, 0x01, 0x2a];
        let pkts = packetize_vp8_frame(&frame, MAX_VP8_RTP_PAYLOAD);
        assert_eq!(pkts.len(), 1);
        assert!(pkts[0].marker);
        assert_eq!(pkts[0].payload[0], 0x10);
        assert_eq!(&pkts[0].payload[1..], frame.as_slice());
    }

    #[test]
    fn roundtrips_multipacket_frame_through_rfc7741_depacketizer() {
        let mut frame = vec![0x10_u8; 3000];
        frame[0] = 0x00; // keyframe tag bit 0 == 0
        for (i, b) in frame.iter_mut().enumerate().skip(1) {
            *b = u8::try_from(i % 251).unwrap_or(0);
        }

        let pkts = packetize_vp8_frame(&frame, 1000);
        assert_eq!(pkts.len(), 4);
        assert!(pkts.iter().all(|p| p.payload.len() <= 1000));
        assert!(pkts[..3].iter().all(|p| !p.marker));
        assert!(pkts[3].marker);

        let mut asm = Vp8RtpAssembler::default();
        let mut reassembled = None;
        for (idx, pkt) in pkts.iter().enumerate() {
            let seq = u16::try_from(100 + idx).unwrap_or(0);
            match asm.push_packet(seq, 90_000, pkt.marker, &pkt.payload) {
                AssemblerOutput::Incomplete => assert!(!pkt.marker),
                AssemblerOutput::Frame { data, is_keyframe } => {
                    assert!(pkt.marker);
                    assert!(is_keyframe);
                    reassembled = Some(data);
                }
                AssemblerOutput::Corrupt => {
                    assert_eq!(reassembled, Some(Vec::new()), "unexpected corrupt frame");
                }
            }
        }
        assert_eq!(reassembled, Some(frame));
    }
}
