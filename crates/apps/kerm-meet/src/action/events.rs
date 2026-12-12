//! Generation-fenced `kerm-meet-rt` signaling and `kerm-meet-media` event handlers.

use kerm_meet_media::{
    AudioDeviceStatus, CameraDeviceStatus, VoiceCommand, VoiceEvent, VoiceSessionConfig, VoiceState,
};
use kerm_meet_rt::{
    ConnectionState, JingleOffer, MeetCommand, MeetEvent, Participant, RoomJoinFailure,
};
use kerm_tui::{RgbaFrame, sanitize_pasted_text, sanitize_terminal_text};
use rust_i18n::t;

use super::Effect;
use crate::state::AppState;

pub(super) fn handle_meet_event(state: &mut AppState, event: MeetEvent) -> Vec<Effect> {
    match event {
        MeetEvent::ConnectionChanged(conn) => {
            state.connection = conn;
            if conn == ConnectionState::Disconnected && state.active_jingle_sid.is_some() {
                return stop_room_voice(state);
            }
        }
        MeetEvent::JoinedRoom { room, .. } => return handle_joined_room(state, room),
        MeetEvent::ExtDiscoServices(services) => state.extdisco = services,
        MeetEvent::ParticipantUpserted(p) => return handle_participant_upserted(state, p),
        MeetEvent::ParticipantLeft { endpoint_id } => {
            return handle_participant_left(state, &endpoint_id);
        }
        MeetEvent::MessageReceived(msg) => {
            if msg.is_self && state.pending_outgoing_chat.as_deref() == Some(msg.body.as_str()) {
                state.pending_outgoing_chat = None;
            }
            if state.chat_scroll_offset > 0 {
                state.unread_below = state.unread_below.saturating_add(1);
            }
            state.push_message(msg);
        }
        MeetEvent::MessageSendFailed { body, reason } => {
            handle_message_send_failed(state, body, &reason);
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
                return stop_room_voice(state);
            }
        }
        MeetEvent::RoomJoinFailed(failure) => state.banner = Some(room_join_message(failure)),
        MeetEvent::Error(err) => state.banner = Some(err),
    }
    Vec::new()
}

fn room_join_message(failure: RoomJoinFailure) -> String {
    match failure {
        RoomJoinFailure::Rejected => t!("error.room_join_rejected"),
        RoomJoinFailure::TimedOut => t!("error.room_join_timed_out"),
    }
    .into_owned()
}

fn handle_message_send_failed(state: &mut AppState, body: Option<String>, reason: &str) {
    let clean_reason = sanitize_terminal_text(reason);
    state.banner = Some(t!("error.message_send_failed", reason = clean_reason).into_owned());
    let failed_body = match body {
        Some(text) => {
            if state.pending_outgoing_chat.as_deref() == Some(text.as_str()) {
                state.pending_outgoing_chat = None;
            }
            Some(text)
        }
        None => state.pending_outgoing_chat.take(),
    };
    if let Some(text) = failed_body
        && state.composer_text().trim().is_empty()
        && let Some(restorable) = sanitize_restorable_chat_body(&text)
    {
        state.replace_composer_text(&restorable);
    }
}

fn sanitize_restorable_chat_body(raw: &str) -> Option<String> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let clean = sanitize_pasted_text(&normalized, true);
    let trimmed_start = clean.trim_start();
    if trimmed_start.trim().is_empty() {
        return None;
    }
    if trimmed_start.starts_with('/') {
        Some(format!("/{trimmed_start}"))
    } else {
        Some(clean)
    }
}

fn stop_room_voice(state: &mut AppState) -> Vec<Effect> {
    state.voice_generation = state.voice_generation.wrapping_add(1);
    state.active_jingle_sid = None;
    state.voice_state = VoiceState::Disconnected;
    state.clear_voice_media_state();
    vec![Effect::StopVoice]
}

fn handle_joined_room(state: &mut AppState, room: String) -> Vec<Effect> {
    crate::config::push_recent_room(&mut state.recent_rooms, &room);
    state.active_room = Some(room.clone());
    vec![Effect::RecordRecentRoom {
        room,
        nick: state.nick_input.trim().to_owned(),
    }]
}

fn unpin_if_matching(state: &mut AppState, endpoint_id: &str) -> Vec<Effect> {
    let matches_pin = state
        .pinned_video_source
        .as_ref()
        .is_some_and(|src| src.remote_endpoint() == Some(endpoint_id));
    if matches_pin {
        state.pinned_video_source = None;
        return vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
            state.desired_video_constraints(),
        ))];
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
    unpin_if_matching(state, &endpoint_id)
}

fn handle_participant_left(state: &mut AppState, endpoint_id: &str) -> Vec<Effect> {
    state.audio_levels.remote_levels.remove(endpoint_id);
    state.video_frames.remove(endpoint_id);
    if state.dominant_speaker.as_deref() == Some(endpoint_id) {
        state.dominant_speaker = None;
    }
    state.remove_participant(endpoint_id);
    unpin_if_matching(state, endpoint_id)
}

fn handle_jingle_offer(state: &mut AppState, offer: JingleOffer) -> Vec<Effect> {
    state.voice_generation = state.voice_generation.wrapping_add(1);
    state.active_jingle_sid = Some(offer.sid.clone());
    state.voice_state = VoiceState::Connecting;
    vec![Effect::StartVoice {
        generation: state.voice_generation,
        config: Box::new(VoiceSessionConfig {
            offer,
            extdisco: state.extdisco.clone(),
            input_device: state.preferred_input.clone(),
            output_device: state.preferred_output.clone(),
            camera_device: state.preferred_camera.clone(),
            initial_muted: state.local_media.audio_muted,
            initial_video_muted: state.local_media.video_muted,
            initial_video_constraints: state.desired_video_constraints(),
        }),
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
                state.clear_voice_media_state();
            }
        }
        VoiceEvent::DeviceStatusChanged(status) => return handle_device_status(state, status),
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

fn handle_device_status(state: &mut AppState, status: AudioDeviceStatus) -> Vec<Effect> {
    let was_unmuted = !state.local_media.audio_muted;
    let no_input = !status.has_input();
    if let Some(banner) =
        audio_degradation_banner(state.audio_status.as_ref(), &status, was_unmuted)
    {
        state.banner = Some(banner);
    }
    state.audio_status = Some(status);
    if no_input && was_unmuted {
        state.apply_local_audio_muted(true);
        return vec![
            Effect::SendMeetCommand(MeetCommand::SetAudioMuted(true)),
            Effect::SendVoiceCommand(VoiceCommand::SetMuted(true)),
        ];
    }
    Vec::new()
}

fn audio_degradation_banner(
    prev: Option<&AudioDeviceStatus>,
    next: &AudioDeviceStatus,
    was_unmuted: bool,
) -> Option<String> {
    match next {
        AudioDeviceStatus::Unavailable { .. } => {
            let degraded = matches!(
                prev,
                Some(AudioDeviceStatus::Ready { .. } | AudioDeviceStatus::ListenOnly { .. })
            );
            (degraded || was_unmuted).then(|| t!("error.audio_lost").into_owned())
        }
        AudioDeviceStatus::ListenOnly { .. } => {
            if matches!(prev, Some(AudioDeviceStatus::Ready { .. })) {
                Some(t!("error.mic_lost").into_owned())
            } else if was_unmuted {
                Some(t!("error.no_mic").into_owned())
            } else {
                None
            }
        }
        AudioDeviceStatus::Ready { .. } => None,
    }
}

fn handle_camera_status(state: &mut AppState, status: CameraDeviceStatus) -> Vec<Effect> {
    let unavailable = matches!(status, CameraDeviceStatus::Unavailable { .. });
    state.camera_status = status;
    if unavailable && !state.local_media.video_muted {
        state.apply_local_camera_muted(true);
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
