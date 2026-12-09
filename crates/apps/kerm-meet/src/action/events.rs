//! Generation-fenced `kerm-meet-rt` signaling and `kerm-meet-media` event handlers.

use kerm_meet_media::{
    AudioLevelSnapshot, CameraDeviceStatus, VoiceCommand, VoiceEvent, VoiceState,
};
use kerm_meet_rt::{JingleOffer, MeetCommand, MeetEvent, Participant};
use kerm_tui::RgbaFrame;
use rust_i18n::t;

use super::Effect;
use crate::state::{AppState, LOCAL_PREVIEW_ENDPOINT};

pub(super) fn handle_meet_event(state: &mut AppState, event: MeetEvent) -> Vec<Effect> {
    match event {
        MeetEvent::ConnectionChanged(conn) => state.connection = conn,
        MeetEvent::JoinedRoom { room, .. } => {
            state.active_room = Some(room.clone());
            state.recent_rooms.retain(|r| r != &room);
            state.recent_rooms.insert(0, room);
        }
        MeetEvent::ExtDiscoServices(services) => state.extdisco = services,
        MeetEvent::ParticipantUpserted(p) => return handle_participant_upserted(state, p),
        MeetEvent::ParticipantLeft { endpoint_id } => {
            return handle_participant_left(state, &endpoint_id);
        }
        MeetEvent::MessageReceived(msg) => {
            if state.chat_scroll_offset > 0 {
                state.unread_below = state.unread_below.saturating_add(1);
            }
            state.messages.push(msg);
        }
        MeetEvent::JingleOfferReceived(offer) => return handle_jingle_offer(state, offer),
        MeetEvent::JingleSourcesAdded(update) => {
            if state.is_active_jingle_sid(&update.sid) {
                return vec![Effect::SendVoiceCommand(VoiceCommand::SourcesAdded(update))];
            }
        }
        MeetEvent::JingleSourcesRemoved(update) => {
            if state.is_active_jingle_sid(&update.sid) {
                return vec![Effect::SendVoiceCommand(VoiceCommand::SourcesRemoved(
                    update,
                ))];
            }
        }
        MeetEvent::JingleTerminated { sid } => {
            if state.is_active_jingle_sid(&sid) {
                state.voice_generation = state.voice_generation.wrapping_add(1);
                state.jingle_offer = None;
                state.voice_state = VoiceState::Disconnected;
                clear_voice_media_state(state);
                return vec![Effect::StopVoice];
            }
        }
        MeetEvent::Error(err) => state.banner = Some(err),
    }
    Vec::new()
}

fn handle_participant_upserted(state: &mut AppState, participant: Participant) -> Vec<Effect> {
    let endpoint_id = participant.endpoint_id.clone();
    let video_muted = participant.media.video_muted;
    state.upsert_participant(participant);
    if !video_muted {
        return Vec::new();
    }
    state.video_frames.remove(&endpoint_id);
    if state.pinned_video_endpoint.as_deref() == Some(endpoint_id.as_str()) {
        state.pinned_video_endpoint = None;
        return vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
            state.desired_video_constraints(),
        ))];
    }
    Vec::new()
}

fn handle_participant_left(state: &mut AppState, endpoint_id: &str) -> Vec<Effect> {
    state.audio_levels.remote_levels.remove(endpoint_id);
    state.video_frames.remove(endpoint_id);
    if state.dominant_speaker.as_deref() == Some(endpoint_id) {
        state.dominant_speaker = None;
    }
    let unpinned = if state.pinned_video_endpoint.as_deref() == Some(endpoint_id) {
        state.pinned_video_endpoint = None;
        true
    } else {
        false
    };
    state.remove_participant(endpoint_id);
    if unpinned {
        return vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
            state.desired_video_constraints(),
        ))];
    }
    Vec::new()
}

fn handle_jingle_offer(state: &mut AppState, offer: JingleOffer) -> Vec<Effect> {
    state.voice_generation = state.voice_generation.wrapping_add(1);
    state.jingle_offer = Some(offer.clone());
    state.voice_state = VoiceState::Connecting;
    vec![Effect::StartVoice {
        generation: state.voice_generation,
        offer,
        extdisco: state.extdisco.clone(),
        input: state.preferred_input.clone(),
        output: state.preferred_output.clone(),
        camera: state.preferred_camera.clone(),
        initial_muted: state.local_media.audio_muted,
        initial_video_muted: state.local_media.video_muted,
        initial_video_constraints: state.desired_video_constraints(),
    }]
}

pub(super) fn handle_voice_event(state: &mut AppState, event: VoiceEvent) -> Vec<Effect> {
    match event {
        VoiceEvent::JingleAnswerReady(answer) => {
            return vec![Effect::SendMeetCommand(MeetCommand::SendJingleAccept(
                answer,
            ))];
        }
        VoiceEvent::StateChanged(voice_state) => {
            state.voice_state = voice_state;
            if matches!(voice_state, VoiceState::Disconnected) {
                clear_voice_media_state(state);
            }
        }
        VoiceEvent::DeviceStatusChanged(status) => {
            let no_input = !status.has_input();
            state.audio_status = Some(status);
            if no_input && !state.local_media.audio_muted {
                state.local_media.audio_muted = true;
                state.audio_levels.local_level = 0.0;
                return vec![
                    Effect::SendMeetCommand(MeetCommand::SetAudioMuted(true)),
                    Effect::SendVoiceCommand(VoiceCommand::SetMuted(true)),
                ];
            }
        }
        VoiceEvent::LevelsUpdated(levels) => state.audio_levels = levels,
        VoiceEvent::DominantSpeakerChanged(endpoint_id) => {
            state.dominant_speaker = Some(endpoint_id);
        }
        VoiceEvent::VideoFrame(frame) => handle_remote_video_frame(state, frame),
        VoiceEvent::CameraStatusChanged(status) => return handle_camera_status(state, status),
        VoiceEvent::LocalVideoFrame(frame) => handle_local_video_frame(state, frame),
        VoiceEvent::Error(err) => state.banner = Some(err),
    }
    Vec::new()
}

fn clear_voice_media_state(state: &mut AppState) {
    state.audio_levels = AudioLevelSnapshot::default();
    state.dominant_speaker = None;
    state.video_frames.clear();
    state.local_video_frame = None;
    state.camera_status = CameraDeviceStatus::Idle;
}

fn handle_camera_status(state: &mut AppState, status: CameraDeviceStatus) -> Vec<Effect> {
    let unavailable = matches!(status, CameraDeviceStatus::Unavailable { .. });
    state.camera_status = status;
    if unavailable && !state.local_media.video_muted {
        state.local_media.video_muted = true;
        state.local_video_frame = None;
        if state.pinned_video_endpoint.as_deref() == Some(LOCAL_PREVIEW_ENDPOINT) {
            state.pinned_video_endpoint = None;
        }
        state.banner = Some(t!("error.no_camera").into_owned());
        return vec![Effect::SendMeetCommand(MeetCommand::SetVideoMuted(true))];
    }
    Vec::new()
}

fn handle_local_video_frame(state: &mut AppState, frame: kerm_meet_media::DecodedVideoFrame) {
    if !state.local_media.video_muted {
        state.set_local_video_frame(RgbaFrame {
            width: frame.width,
            height: frame.height,
            rgba: frame.rgba,
        });
    }
}

fn handle_remote_video_frame(state: &mut AppState, frame: kerm_meet_media::DecodedVideoFrame) {
    let accepts = state.video_enabled
        && state
            .participants
            .iter()
            .any(|p| !p.is_self && p.endpoint_id == frame.endpoint_id && !p.media.video_muted);
    if accepts {
        state.set_remote_video_frame(
            frame.endpoint_id,
            RgbaFrame {
                width: frame.width,
                height: frame.height,
                rgba: frame.rgba,
            },
        );
    }
}
