//! Jitsi Videobridge (JVB) Colibri JSON bridge-channel messages over SCTP `DataChannel`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Default low-bandwidth simulcast target height (180p) for terminal Halfblocks rendering.
pub const DEFAULT_VIDEO_MAX_HEIGHT: u16 = 180;

/// Higher-detail simulcast target height (360p) for HD Kitty/Sixel terminal rendering.
pub const HD_VIDEO_MAX_HEIGHT: u16 = 360;

/// Receiver-side simulcast constraints sent to JVB via `ReceiverVideoConstraints`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoConstraints {
    /// Maximum video height in pixels (`0` pauses remote video forwarding; `180` or `360` active).
    pub max_height: u16,
    /// Preferred on-stage remote endpoint IDs (empty = let JVB choose dominant speaker).
    pub on_stage_endpoints: Vec<String>,
    /// Maximum number of concurrent forwarded video streams (`0` when paused, typically `1`).
    pub last_n: i32,
}

impl Default for VideoConstraints {
    fn default() -> Self {
        Self {
            max_height: DEFAULT_VIDEO_MAX_HEIGHT,
            on_stage_endpoints: Vec::new(),
            last_n: 1,
        }
    }
}

impl VideoConstraints {
    /// Creates paused video constraints (`maxHeight: 0`, `lastN: 0`) to stop JVB video forwarding.
    #[must_use]
    pub const fn paused() -> Self {
        Self {
            max_height: 0,
            on_stage_endpoints: Vec::new(),
            last_n: 0,
        }
    }

    /// Creates active single-stage constraints for `max_height` (`180` or `360`) and optional pinned endpoint.
    #[must_use]
    pub fn active(max_height: u16, pinned_endpoint: Option<String>) -> Self {
        if max_height == 0 {
            return Self::paused();
        }
        Self {
            max_height,
            on_stage_endpoints: pinned_endpoint.into_iter().collect(),
            last_n: 1,
        }
    }
}

/// Inbound Colibri bridge-channel events emitted by JVB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColibriEvent {
    /// JVB reported a new dominant speaker endpoint ID.
    DominantSpeakerChanged {
        /// Active dominant speaker MUC endpoint ID.
        endpoint_id: String,
        /// Recently active speaker endpoint IDs in descending recency order.
        previous_speakers: Vec<String>,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReceiverVideoConstraintsWire {
    colibri_class: &'static str,
    last_n: i32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    on_stage_sources: Vec<String>,
    default_constraints: MaxHeightWire,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    constraints: BTreeMap<String, MaxHeightWire>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MaxHeightWire {
    max_height: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ColibriEnvelope {
    colibri_class: Option<String>,
    dominant_speaker_endpoint: Option<String>,
    #[serde(default)]
    previous_speakers: Vec<String>,
}

/// Serializes [`VideoConstraints`] into a JVB `ReceiverVideoConstraints` JSON message.
#[must_use]
pub fn encode_receiver_video_constraints(constraints: &VideoConstraints) -> String {
    let mut per_source = BTreeMap::new();
    let mut on_stage_sources = Vec::new();
    if constraints.max_height > 0 {
        for ep in &constraints.on_stage_endpoints {
            if !ep.is_empty() {
                let source_name = format!("{ep}-v0");
                per_source.insert(
                    source_name.clone(),
                    MaxHeightWire {
                        max_height: constraints.max_height,
                    },
                );
                on_stage_sources.push(source_name);
            }
        }
    }
    let wire = ReceiverVideoConstraintsWire {
        colibri_class: "ReceiverVideoConstraints",
        last_n: if constraints.max_height == 0 {
            0
        } else {
            constraints.last_n.max(1)
        },
        on_stage_sources,
        default_constraints: MaxHeightWire {
            max_height: constraints.max_height,
        },
        constraints: per_source,
    };
    serde_json::to_string(&wire).unwrap_or_else(|err| {
        tracing::warn!(error = %err, "failed to serialize Colibri ReceiverVideoConstraints");
        String::new()
    })
}

/// Parses an inbound JVB Colibri JSON message, returning `None` for unknown or malformed payloads.
#[must_use]
pub fn parse_colibri_message(raw: &[u8]) -> Option<ColibriEvent> {
    let env: ColibriEnvelope = match serde_json::from_slice(raw) {
        Ok(env) => env,
        Err(err) => {
            tracing::debug!(error = %err, "malformed Colibri JSON message");
            return None;
        }
    };
    match env.colibri_class.as_deref() {
        Some("DominantSpeakerEndpointChangeEvent") => {
            let endpoint_id = env
                .dominant_speaker_endpoint
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())?;
            Some(ColibriEvent::DominantSpeakerChanged {
                endpoint_id,
                previous_speakers: env.previous_speakers,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ColibriEvent, DEFAULT_VIDEO_MAX_HEIGHT, HD_VIDEO_MAX_HEIGHT, VideoConstraints,
        encode_receiver_video_constraints, parse_colibri_message,
    };

    #[test]
    fn encodes_active_pinned_and_paused_receiver_video_constraints() {
        let active = VideoConstraints::active(HD_VIDEO_MAX_HEIGHT, Some("peer42".to_owned()));
        let json = encode_receiver_video_constraints(&active);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
        assert_eq!(v["colibriClass"], "ReceiverVideoConstraints");
        assert_eq!(v["lastN"], 1);
        assert_eq!(v["defaultConstraints"]["maxHeight"], 360);
        assert_eq!(v["onStageSources"][0], "peer42-v0");
        assert_eq!(v["constraints"]["peer42-v0"]["maxHeight"], 360);
        assert!(v.get("onStageEndpoints").is_none());

        let paused = VideoConstraints::paused();
        let paused_json = encode_receiver_video_constraints(&paused);
        let pv: serde_json::Value = serde_json::from_str(&paused_json).unwrap_or_default();
        assert_eq!(pv["lastN"], 0);
        assert_eq!(pv["defaultConstraints"]["maxHeight"], 0);
        assert!(pv.get("onStageSources").is_none());
        assert!(pv.get("onStageEndpoints").is_none());
        assert_eq!(
            VideoConstraints::default().max_height,
            DEFAULT_VIDEO_MAX_HEIGHT
        );
    }

    #[test]
    fn parses_dominant_speaker_and_ignores_unknown_or_malformed_messages() {
        let msg = br#"{"colibriClass":"DominantSpeakerEndpointChangeEvent","dominantSpeakerEndpoint":"ep-bob","previousSpeakers":["ep-alice"]}"#;
        assert_eq!(
            parse_colibri_message(msg),
            Some(ColibriEvent::DominantSpeakerChanged {
                endpoint_id: "ep-bob".to_owned(),
                previous_speakers: vec!["ep-alice".to_owned()],
            })
        );
        assert_eq!(
            parse_colibri_message(br#"{"colibriClass":"SenderVideoConstraints"}"#),
            None
        );
        assert_eq!(parse_colibri_message(b"not-json"), None);
        assert_eq!(
            parse_colibri_message(
                br#"{"colibriClass":"DominantSpeakerEndpointChangeEvent","dominantSpeakerEndpoint":"  "}"#
            ),
            None
        );
    }
}
