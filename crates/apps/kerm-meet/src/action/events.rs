//! Generation-fenced `kerm-meet-rt` signaling and `kerm-meet-media` event handlers.

use std::time::Instant;

use kerm_meet_media::{
    AudioDeviceStatus, CameraDeviceStatus, VoiceCommand, VoiceEvent, VoiceSessionConfig, VoiceState,
};
use kerm_meet_rt::{
    ConnectionState, JingleOffer, MeetCommand, MeetEvent, Participant, RoomJoinFailure,
};
use kerm_tui::{RgbaFrame, sanitize_pasted_text, sanitize_terminal_text};
use rust_i18n::t;

use super::{Effect, notify};
use crate::state::AppState;

pub(super) fn handle_meet_event(state: &mut AppState, event: MeetEvent) -> Vec<Effect> {
    handle_meet_event_at(state, event, Instant::now())
}

pub(super) fn handle_meet_event_at(
    state: &mut AppState,
    event: MeetEvent,
    now: Instant,
) -> Vec<Effect> {
    match event {
        MeetEvent::ConnectionChanged(conn) => return handle_connection_changed(state, conn),
        MeetEvent::JoinedRoom { room, .. } => return handle_joined_room(state, room, now),
        MeetEvent::ExtDiscoServices(services) => state.extdisco = services,
        MeetEvent::ParticipantUpserted(p) => return handle_participant_upserted(state, p, now),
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
            let effects = notify::maybe_notify_chat_message(state, &msg, now);
            state.push_message(msg);
            return effects;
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
        MeetEvent::RoomJoinFailed(failure) => state.set_error_banner(room_join_message(failure)),
        MeetEvent::Error(err) => state.set_error_banner(err),
    }
    Vec::new()
}

fn handle_connection_changed(state: &mut AppState, conn: ConnectionState) -> Vec<Effect> {
    let was_disconnected = state.connection == ConnectionState::Disconnected;
    state.connection = conn;
    let has_solo_preview =
        !was_disconnected && (!state.local_media.video_muted || state.local_video_frame.is_some());
    if conn == ConnectionState::Disconnected
        && (state.active_jingle_sid.is_some() || has_solo_preview)
    {
        return stop_room_voice(state);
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
    state.set_error_banner(t!("error.message_send_failed", reason = clean_reason).into_owned());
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

fn handle_joined_room(state: &mut AppState, room: String, now: Instant) -> Vec<Effect> {
    crate::config::push_recent_room(&mut state.recent_rooms, &room);
    state.active_room = Some(room.clone());
    state.room_joined_at = Some(now);
    state.unread_unfocused_chat = 0;
    let mut effects = vec![Effect::RecordRecentRoom {
        room,
        nick: state.nick_input.trim().to_owned(),
    }];
    if let Some(title_effect) = notify::sync_window_title(state) {
        effects.push(title_effect);
    }
    effects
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

fn handle_participant_upserted(
    state: &mut AppState,
    participant: Participant,
    now: Instant,
) -> Vec<Effect> {
    let endpoint_id = participant.endpoint_id.clone();
    let video_muted = participant.media.video_muted;
    let existed = state
        .participants
        .iter()
        .any(|p| p.endpoint_id == endpoint_id);
    let mut effects = notify::maybe_notify_participant_joined(state, &participant, existed, now)
        .into_iter()
        .collect::<Vec<_>>();
    state.upsert_participant(participant);
    if !video_muted {
        return effects;
    }
    state.video_frames.remove(&endpoint_id);
    effects.extend(unpin_if_matching(state, &endpoint_id));
    effects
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
        VoiceEvent::Error(err) => state.set_error_banner(err),
    }
    Vec::new()
}

fn handle_device_status(state: &mut AppState, status: AudioDeviceStatus) -> Vec<Effect> {
    let was_unmuted = !state.local_media.audio_muted;
    let no_input = !status.has_input();
    let audio_key = state
        .keymap
        .controls
        .primary_key(crate::keymap::MeetControlsAction::OpenAudioPicker);
    if let Some(banner) = audio_degradation_banner(
        state.audio_status.as_ref(),
        &status,
        was_unmuted,
        audio_key.as_deref(),
    ) {
        state.set_error_banner(banner);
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

pub(super) fn format_audio_lost_banner(audio_key: Option<&str>) -> String {
    audio_key.map_or_else(
        || t!("error.audio_lost_no_key").into_owned(),
        |key| t!("error.audio_lost", key = key).into_owned(),
    )
}

fn audio_degradation_banner(
    prev: Option<&AudioDeviceStatus>,
    next: &AudioDeviceStatus,
    was_unmuted: bool,
    audio_key: Option<&str>,
) -> Option<String> {
    match next {
        AudioDeviceStatus::Unavailable { .. } => {
            let degraded = matches!(
                prev,
                Some(AudioDeviceStatus::Ready { .. } | AudioDeviceStatus::ListenOnly { .. })
            );
            (degraded || was_unmuted).then(|| format_audio_lost_banner(audio_key))
        }
        AudioDeviceStatus::ListenOnly { .. } => {
            if matches!(prev, Some(AudioDeviceStatus::Ready { .. })) {
                Some(audio_key.map_or_else(
                    || t!("error.mic_lost_no_key").into_owned(),
                    |key| t!("error.mic_lost", key = key).into_owned(),
                ))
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
    if matches!(status, CameraDeviceStatus::Active { .. }) && state.local_media.video_muted {
        return Vec::new();
    }
    let unavailable = matches!(status, CameraDeviceStatus::Unavailable { .. });
    state.camera_status = status;
    if unavailable && !state.local_media.video_muted {
        state.apply_local_camera_muted(true);
        state.set_error_banner(t!("error.no_camera").into_owned());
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
