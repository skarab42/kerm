//! Colibri SCTP data-channel state and `ReceiverVideoConstraints` dispatch for [`super::VoicePeer`].

use str0m::{
    Rtc,
    channel::{ChannelConfig, ChannelId},
};
use tracing::{debug, info, warn};

use super::PeerOutput;
use crate::colibri::{
    ColibriEvent, VideoConstraints, encode_receiver_video_constraints, parse_colibri_message,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum ColibriChannel {
    #[default]
    Disabled,
    PendingOpen,
    Open(ChannelId),
}

#[derive(Debug, Default)]
pub(super) struct ColibriSctpState {
    channel: ColibriChannel,
    video_constraints: VideoConstraints,
}

impl ColibriSctpState {
    pub(super) const fn mark_pending_open(&mut self) {
        self.channel = ColibriChannel::PendingOpen;
    }

    pub(super) fn on_connected(&self, rtc: &mut Rtc) {
        if self.channel == ColibriChannel::PendingOpen {
            let cfg = ChannelConfig {
                label: "JVB data channel".to_owned(),
                protocol: "http://jitsi.org/protocols/colibri".to_owned(),
                ..Default::default()
            };
            let _ = rtc.direct_api().create_data_channel(cfg);
        }
    }

    pub(super) fn on_open(&mut self, rtc: &mut Rtc, cid: ChannelId, label: &str) {
        if label.is_empty()
            || label.eq_ignore_ascii_case("colibri")
            || label.eq_ignore_ascii_case("jvb data channel")
        {
            info!(label, "Colibri SCTP DataChannel opened");
            self.channel = ColibriChannel::Open(cid);
            self.send_constraints(rtc);
        }
    }

    pub(super) fn on_close(&mut self, cid: ChannelId) {
        if self.channel == ColibriChannel::Open(cid) {
            warn!(?cid, "Colibri SCTP DataChannel closed");
            self.channel = ColibriChannel::Disabled;
        }
    }

    pub(super) fn on_data(&self, cid: ChannelId, data: &[u8]) -> Option<PeerOutput> {
        if self.channel == ColibriChannel::Open(cid) {
            debug!(
                msg = %String::from_utf8_lossy(data),
                "received Colibri SCTP message"
            );
            if let Some(ColibriEvent::DominantSpeakerChanged { endpoint_id, .. }) =
                parse_colibri_message(data)
            {
                return Some(PeerOutput::DominantSpeakerChanged(endpoint_id));
            }
        }
        None
    }

    pub(super) fn set_video_constraints(&mut self, rtc: &mut Rtc, constraints: VideoConstraints) {
        self.video_constraints = constraints;
        self.send_constraints(rtc);
    }

    fn send_constraints(&self, rtc: &mut Rtc) {
        let ColibriChannel::Open(cid) = self.channel else {
            return;
        };
        let payload = encode_receiver_video_constraints(&self.video_constraints);
        if let Some(mut channel) = rtc.channel(cid) {
            debug!(payload = %payload, "sending Colibri ReceiverVideoConstraints over SCTP");
            if let Err(err) = channel.write(false, payload.as_bytes()) {
                warn!(error = %err, "Colibri SCTP write failed");
            }
        }
    }
}
