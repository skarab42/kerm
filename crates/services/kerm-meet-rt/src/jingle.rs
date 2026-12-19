//! Jingle (XEP-0166/0167/0176/0320/0338/0339) domain types for `kerm-meet-rt`.

use std::fmt;

/// Negotiated RTP payload type (`<payload-type>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JinglePayloadType {
    /// Numeric RTP payload type ID (e.g. `111` for Opus).
    pub id: u8,
    /// Codec name (e.g. `"opus"`, `"VP8"`).
    pub name: String,
    /// RTP clock rate in Hz (e.g. `48000`, `90000`).
    pub clockrate: u32,
    /// Optional channel count (e.g. `Some(2)` for Opus).
    pub channels: Option<u8>,
    /// Codec-specific fmtp `<parameter name="..." value="..."/>` pairs.
    pub parameters: Vec<(String, String)>,
    /// RTCP feedback mechanisms (`<rtcp-fb type="..." subtype="..."/>`).
    pub rtcp_fb: Vec<(String, Option<String>)>,
}

/// RTP header extension (`<rtp-hdrext id="..." uri="..."/>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JingleHeaderExt {
    /// Numeric extension ID (`1..=14`).
    pub id: u8,
    /// Extension URI (e.g. `urn:ietf:params:rtp-hdrext:ssrc-audio-level`).
    pub uri: String,
}

/// Media SSRC source entry (`<source ssrc="...">`) with optional Jitsi owner/endpoint mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JingleSource {
    /// 32-bit RTP SSRC.
    pub ssrc: u32,
    /// Optional `cname` parameter.
    pub cname: Option<String>,
    /// Optional `msid` parameter (`"<stream-id> <track-id>"`).
    pub msid: Option<String>,
    /// Resolved MUC endpoint ID (extracted from `<ssrc-info owner=".../ep"/>` or `msid`).
    pub endpoint_id: Option<String>,
}

/// ICE-UDP candidate (`<candidate .../>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JingleCandidate {
    /// ICE foundation string.
    pub foundation: String,
    /// Component ID (`1` for RTP/muxed).
    pub component: u8,
    /// Transport protocol (`"udp"` or `"tcp"`).
    pub protocol: String,
    /// ICE candidate priority.
    pub priority: u32,
    /// Candidate IP address.
    pub ip: String,
    /// Candidate port.
    pub port: u16,
    /// Candidate type (`"host"`, `"srflx"`, `"relay"`, `"prflx"`).
    pub cand_type: String,
    /// ICE generation index (typically `0`).
    pub generation: u8,
    /// Optional related address for `srflx`/`relay` candidates.
    pub rel_addr: Option<String>,
    /// Optional related port for `srflx`/`relay` candidates.
    pub rel_port: Option<u16>,
}

/// DTLS certificate fingerprint (`<fingerprint hash="..." setup="...">...</fingerprint>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JingleFingerprint {
    /// Hash algorithm (`"sha-256"`).
    pub hash: String,
    /// DTLS setup role (`"actpass"`, `"active"`, `"passive"`).
    pub setup: String,
    /// Colon-separated hex digest.
    pub value: String,
}

/// SCTP `DataChannel` association parameters (`<sctpmap .../>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JingleSctpMap {
    /// SCTP port number (typically `5000`).
    pub port: u16,
    /// Protocol identifier (`"webrtc-datachannel"`).
    pub protocol: String,
    /// Optional max streams count.
    pub streams: Option<u32>,
}

/// ICE + DTLS + optional SCTP transport block for a Jingle content.
///
/// Redacts the ICE password (`pwd`) in [`fmt::Debug`].
#[derive(Clone, Default, PartialEq, Eq)]
pub struct JingleTransport {
    /// ICE username fragment (`ufrag`).
    pub ufrag: String,
    /// ICE password (`pwd`).
    pub pwd: String,
    /// ICE candidates advertised on this transport.
    pub candidates: Vec<JingleCandidate>,
    /// Optional DTLS fingerprint.
    pub fingerprint: Option<JingleFingerprint>,
    /// Optional SCTP map for the `data` content.
    pub sctpmap: Option<JingleSctpMap>,
    /// Optional JVB Colibri WebSocket bridge URL (`<web-socket url="wss://..."/>`).
    pub colibri_ws_url: Option<String>,
}

impl fmt::Debug for JingleTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut out = f.debug_struct("JingleTransport");
        out.field("ufrag", &self.ufrag);
        out.field("pwd", &"[REDACTED]");
        out.field("candidates", &self.candidates);
        out.field("fingerprint", &self.fingerprint);
        out.field("sctpmap", &self.sctpmap);
        out.field("colibri_ws_url", &self.colibri_ws_url);
        out.finish()
    }
}

/// Single media or data `<content>` inside a Jingle offer or answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JingleContent {
    /// Content name (`"audio"`, `"video"`, `"data"`).
    pub name: String,
    /// Creator role (`"initiator"` or `"responder"`).
    pub creator: String,
    /// Direction (`"both"`, `"initiator"`, `"responder"`, `"none"`).
    pub senders: String,
    /// Media type (`"audio"`, `"video"`, or empty for `data`).
    pub media: String,
    /// Whether `<rtcp-mux/>` is enabled.
    pub rtcp_mux: bool,
    /// Advertised RTP payload types.
    pub payload_types: Vec<JinglePayloadType>,
    /// Advertised RTP header extensions.
    pub header_exts: Vec<JingleHeaderExt>,
    /// Announced media SSRCs.
    pub sources: Vec<JingleSource>,
    /// ICE/DTLS/SCTP transport metadata.
    pub transport: JingleTransport,
}

impl JingleContent {
    /// Returns the effective media kind (`media` if non-empty, otherwise `name`).
    #[must_use]
    pub fn effective_media(&self) -> &str {
        if self.media.is_empty() {
            &self.name
        } else {
            &self.media
        }
    }

    /// Returns `true` if this content's effective media kind matches `kind`.
    #[must_use]
    pub fn is_media(&self, kind: &str) -> bool {
        self.effective_media() == kind
    }

    /// Returns `true` if this content represents an SCTP data channel rather than an RTP media section.
    #[must_use]
    pub fn is_data(&self) -> bool {
        self.transport.sctpmap.is_some() || matches!(self.effective_media(), "application" | "data")
    }
}

/// Parsed incoming Jingle `session-initiate` offer from Jicofo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JingleOffer {
    /// Originating IQ stanza `id` (acknowledged via `<iq type="result"/>`).
    pub iq_id: String,
    /// Originating IQ `from` JID.
    pub from: String,
    /// Jingle session identifier (`sid`).
    pub sid: String,
    /// Jingle `initiator` JID.
    pub initiator: String,
    /// Content names listed under `<group semantics="BUNDLE">`.
    pub bundle_group: Vec<String>,
    /// Offered media and data contents.
    pub contents: Vec<JingleContent>,
}

impl JingleOffer {
    /// Returns the first Colibri WebSocket bridge URL advertised in any content's transport.
    #[must_use]
    pub fn colibri_ws_url(&self) -> Option<&str> {
        self.contents
            .iter()
            .find_map(|c| c.transport.colibri_ws_url.as_deref())
    }

    /// Returns `true` if any offered content advertises an SCTP `<sctpmap/>` transport.
    #[must_use]
    pub fn has_sctp(&self) -> bool {
        self.contents.iter().any(|c| c.transport.sctpmap.is_some())
    }
}

/// Outbound Jingle `session-accept` answer sent back to Jicofo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JingleAnswer {
    /// Target recipient JID (the offer's `from` / `initiator`).
    pub to: String,
    /// Matching Jingle session identifier (`sid`).
    pub sid: String,
    /// Original offer initiator JID.
    pub initiator: String,
    /// Local bound full JID (`responder`).
    pub responder: String,
    /// Bundled content names.
    pub bundle_group: Vec<String>,
    /// Accepted media and data contents.
    pub contents: Vec<JingleContent>,
}

/// Per-content SSRC list inside an incremental [`JingleSourceUpdate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JingleSourceContent {
    /// Media type (`"audio"` or `"video"`, falling back to `<content name="...">`).
    pub media: String,
    /// Added or removed media SSRCs belonging to this content.
    pub sources: Vec<JingleSource>,
}

/// Incremental SSRC update (`source-add` or `source-remove`) from Jicofo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JingleSourceUpdate {
    /// Matching Jingle session identifier (`sid`).
    pub sid: String,
    /// Per-content media SSRC groups preserving each `<content>` block's media type.
    pub contents: Vec<JingleSourceContent>,
}

impl JingleSourceUpdate {
    /// Iterates over all audio SSRCs in this update (`media == "audio"` or empty).
    pub fn audio_sources(&self) -> impl Iterator<Item = &JingleSource> {
        self.contents
            .iter()
            .filter(|c| c.media == "audio" || c.media.is_empty())
            .flat_map(|c| c.sources.iter())
    }

    /// Iterates over all video SSRCs in this update (`media == "video"`).
    pub fn video_sources(&self) -> impl Iterator<Item = &JingleSource> {
        self.contents
            .iter()
            .filter(|c| c.media == "video")
            .flat_map(|c| c.sources.iter())
    }
}

#[cfg(test)]
mod tests {
    use super::JingleTransport;

    #[test]
    fn jingle_transport_debug_redacts_ice_password() {
        let tr = JingleTransport {
            ufrag: "ufrag-public-123".to_owned(),
            pwd: "ice-secret-pwd-1234567890".to_owned(),
            ..JingleTransport::default()
        };
        let rendered = format!("{tr:?}");
        assert!(!rendered.contains("ice-secret-pwd-1234567890"));
        assert!(rendered.contains("[REDACTED]"));
        assert!(rendered.contains("ufrag-public-123"));
    }
}
