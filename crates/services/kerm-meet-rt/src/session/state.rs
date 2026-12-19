//! Room participant table and local presence state tracked inside a `kerm-meet-rt` session.

use std::collections::HashMap;

use super::MeetSessionConfig;
use crate::{MediaFlags, MeetCommand, MeetEvent, Participant, RoomMessage, xml::PresenceStanza};

pub(super) struct SessionState {
    local_endpoint_id: String,
    room_focus_jid: String,
    pub(super) local_full_jid: String,
    pub(super) jingle_iq_seq: u64,
    active_jingle_sid: Option<String>,
    pub(super) local_presence: MediaFlags,
    pub(super) extdisco_settled: bool,
    pub(super) pending_ping_id: Option<String>,
    participants: HashMap<String, Participant>,
}

impl SessionState {
    pub(super) fn new(config: &MeetSessionConfig) -> Self {
        Self {
            local_endpoint_id: config.endpoint_id.as_str().to_owned(),
            room_focus_jid: config.room_focus_jid(),
            local_full_jid: String::new(),
            jingle_iq_seq: 0,
            active_jingle_sid: None,
            local_presence: MediaFlags::default(),
            extdisco_settled: false,
            pending_ping_id: None,
            participants: HashMap::new(),
        }
    }

    pub(super) const fn apply_media_command(&mut self, command: &MeetCommand) -> bool {
        match command {
            MeetCommand::SetAudioMuted(muted) => self.local_presence.audio_muted = *muted,
            MeetCommand::SetVideoMuted(muted) => self.local_presence.video_muted = *muted,
            MeetCommand::SetRaisedHand(raised) => self.local_presence.raised_hand = *raised,
            _ => return false,
        }
        true
    }

    pub(super) fn accept_jingle_offer(&mut self, from: &str, sid: &str) -> bool {
        if from != self.room_focus_jid || sid.is_empty() {
            return false;
        }
        self.active_jingle_sid = Some(sid.to_owned());
        true
    }

    pub(super) fn matches_active_jingle(&self, from: &str, sid: &str) -> bool {
        from == self.room_focus_jid && self.active_jingle_sid.as_deref() == Some(sid)
    }

    pub(super) fn accept_jingle_terminate(&mut self, from: &str, sid: &str) -> bool {
        if !self.matches_active_jingle(from, sid) {
            return false;
        }
        self.active_jingle_sid = None;
        true
    }

    pub(super) fn apply_presence(&mut self, stanza: PresenceStanza) -> Option<MeetEvent> {
        let (_, resource) = stanza.from.rsplit_once('/')?;
        if resource.is_empty() || resource == "focus" {
            return None;
        }
        match stanza.presence_type.as_deref() {
            Some("unavailable") => {
                self.participants.remove(resource);
                return Some(MeetEvent::ParticipantLeft {
                    endpoint_id: resource.to_owned(),
                });
            }
            Some(other) => {
                tracing::debug!(
                    from = %stanza.from,
                    presence_type = other,
                    "ignoring non-available MUC presence stanza"
                );
                return None;
            }
            None => {}
        }

        let is_self = resource == self.local_endpoint_id;
        let entry = self
            .participants
            .entry(resource.to_owned())
            .or_insert_with(|| Participant {
                endpoint_id: resource.to_owned(),
                nick: resource.to_owned(),
                media: MediaFlags::default(),
                role: None,
                is_self,
            });
        if let Some(nick) = stanza.nick {
            entry.nick = nick;
        }
        if let Some(audio) = stanza.audio_muted {
            entry.media.audio_muted = audio;
        }
        if let Some(video) = stanza.video_muted {
            entry.media.video_muted = video;
        }
        entry.media.raised_hand = stanza.raised_hand.unwrap_or(false);
        if let Some(role) = stanza.role {
            entry.role = Some(role);
        }
        Some(MeetEvent::ParticipantUpserted(entry.clone()))
    }

    pub(super) fn build_chat_event(&self, from: &str, body: String) -> MeetEvent {
        let sender_id = from.rsplit_once('/').map_or(from, |(_, r)| r).to_owned();
        let sender_nick = self
            .participants
            .get(&sender_id)
            .map_or_else(|| sender_id.clone(), |p| p.nick.clone());
        let timestamp_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_millis()).ok())
            .unwrap_or(0);
        MeetEvent::MessageReceived(RoomMessage {
            is_self: sender_id == self.local_endpoint_id,
            sender_id,
            sender_nick,
            body,
            timestamp_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::SessionState;
    use crate::{
        DisplayName, EndpointId, MeetEvent, MeetSessionConfig, RoomName, xml::PresenceStanza,
    };

    fn test_state() -> Result<SessionState, crate::MeetRtError> {
        let mut cfg =
            MeetSessionConfig::production(RoomName::parse("demo")?, DisplayName::parse("Me")?);
        cfg.endpoint_id = EndpointId::parse("local1")?;
        Ok(SessionState::new(&cfg))
    }

    fn presence(from: &str, presence_type: Option<&str>) -> PresenceStanza {
        PresenceStanza {
            from: from.to_owned(),
            presence_type: presence_type.map(str::to_owned),
            nick: None,
            audio_muted: None,
            video_muted: None,
            is_self_presence: false,
            raised_hand: None,
            role: None,
        }
    }

    #[test]
    fn apply_presence_ignores_error_and_other_non_available_types() -> Result<(), crate::MeetRtError>
    {
        let mut state = test_state()?;

        for kind in ["error", "probe", "subscribe"] {
            let event = state.apply_presence(presence("room@conference.example/ghost", Some(kind)));
            assert!(
                event.is_none(),
                "presence type={kind} must not emit a participant event"
            );
            assert!(
                !state.participants.contains_key("ghost"),
                "presence type={kind} must not insert ghost into participants"
            );
        }

        let joined = state.apply_presence(presence("room@conference.example/alice", None));
        assert!(
            matches!(joined, Some(MeetEvent::ParticipantUpserted(p)) if p.endpoint_id == "alice")
        );
        assert!(state.participants.contains_key("alice"));

        let left = state.apply_presence(presence(
            "room@conference.example/alice",
            Some("unavailable"),
        ));
        assert!(matches!(
            left,
            Some(MeetEvent::ParticipantLeft { endpoint_id }) if endpoint_id == "alice"
        ));
        assert!(!state.participants.contains_key("alice"));
        Ok(())
    }
}
