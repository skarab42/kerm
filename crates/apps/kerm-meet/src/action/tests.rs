//! Unit tests for the `kerm-meet` TEA reducer (fencing, overlays, controls, and slash commands).

use kerm_meet_rt::{ConnectionState, MeetCommand, MeetEvent};
use kerm_tui::{
    ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseEvent, MouseEventKind},
};

use super::{Action, Effect, reduce};
use crate::state::{AppState, Overlay, RoomFocus, Screen, VideoStageSource};

#[test]
fn stale_generation_meet_events_are_ignored() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.room_input = "standup-dev".to_owned();
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    let gen1 = state.session_generation;
    let vgen1 = state.voice_generation;
    state.reset_room();
    assert_ne!(state.session_generation, gen1);
    assert_ne!(state.voice_generation, vgen1);

    let _ = reduce(
        &mut state,
        Action::Meet {
            generation: gen1,
            event: MeetEvent::ConnectionChanged(ConnectionState::Connected),
        },
    );
    assert_eq!(state.connection, ConnectionState::Disconnected);
}

#[test]
fn theme_picker_previews_live_and_reverts_on_esc() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.open_theme_picker();
    assert!(matches!(state.overlay, Overlay::ThemePicker { .. }));

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::NONE)),
    );
    assert_eq!(state.theme_name, "kerm-light");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_name, "kerm");
}

#[test]
fn room_controls_toggle_mic_and_hand() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;

    let e1 = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('m'), Modifiers::NONE)),
    );
    assert_eq!(
        e1,
        vec![
            Effect::SendMeetCommand(MeetCommand::SetAudioMuted(false)),
            Effect::SendVoiceCommand(kerm_meet_media::VoiceCommand::SetMuted(false)),
        ]
    );
}

#[test]
fn composer_slash_autocomplete_ghost_text_and_esc_dismiss_work() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;

    for ch in "/th".chars() {
        let _ = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), Modifiers::NONE)),
        );
    }
    // `→` accepts inline ghost completion `/theme `
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Right, Modifiers::NONE)),
    );
    assert_eq!(state.composer_text(), "/theme ");

    // `Tab` cycles theme preset arguments without losing focus
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, Modifiers::NONE)),
    );
    assert_eq!(state.room_focus, RoomFocus::Chat);
    assert_eq!(state.composer_text(), "/theme kerm");

    // `Esc` dismisses the completion strip first, then clears the composer on second `Esc`
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(
        state.completion_visibility,
        kerm_tui::CompletionVisibility::Dismissed
    );
    assert_eq!(state.composer_text(), "/theme kerm");
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(state.composer_text(), "");
}

#[test]
fn composer_history_recall_and_ctrl_t_in_room_work() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;

    for ch in "hello room".chars() {
        let _ = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), Modifiers::NONE)),
        );
    }
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(
        effects,
        vec![Effect::SendMeetCommand(MeetCommand::SendChat(
            "hello room".to_owned()
        ))]
    );

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, Modifiers::NONE)),
    );
    assert_eq!(state.composer_text(), "hello room");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('t'), Modifiers::CONTROL)),
    );
    assert!(matches!(state.overlay, Overlay::ThemePicker(_)));
}

#[test]
fn page_up_clamps_chat_scroll_offset_to_zero_when_unscrollable() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    let mut regions = state.layout.get();
    regions.chat_max_scroll = 0;
    state.layout.set(regions);

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::PageUp, Modifiers::NONE)),
    );
    assert_eq!(state.chat_scroll_offset, 0);
    assert_eq!(state.unread_below, 0);
}

#[test]
fn mouse_wheel_routes_to_help_overlay_without_scrolling_room_chat() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.overlay = Overlay::Help { scroll: 0 };
    let mut regions = state.layout.get();
    regions.chat_max_scroll = 20;
    regions.help_max_scroll = 5;
    state.layout.set(regions);

    let wheel_down = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 40,
        row: 12,
        modifiers: Modifiers::NONE,
    };
    let _ = reduce(&mut state, Action::Mouse(wheel_down));

    assert_eq!(state.chat_scroll_offset, 0);
    assert_eq!(state.overlay, Overlay::Help { scroll: 3 });
}

#[test]
fn voice_events_respect_voice_generation_and_no_mic_guard() {
    use kerm_meet_media::{AudioDeviceStatus, AudioLevelSnapshot, VoiceEvent, VoiceState};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    state.voice_generation = 4;

    let _ = reduce(
        &mut state,
        Action::Voice {
            generation: 3,
            event: VoiceEvent::StateChanged(VoiceState::Connected { relayed: false }),
        },
    );
    assert_eq!(state.voice_state, VoiceState::Idle);

    let _ = reduce(
        &mut state,
        Action::Voice {
            generation: 4,
            event: VoiceEvent::StateChanged(VoiceState::Connected { relayed: true }),
        },
    );
    assert_eq!(state.voice_state, VoiceState::Connected { relayed: true });

    let status = AudioDeviceStatus::ListenOnly {
        output_name: "Speakers".to_owned(),
        reason: "no mic".to_owned(),
    };
    let _ = reduce(
        &mut state,
        Action::Voice {
            generation: 4,
            event: VoiceEvent::DeviceStatusChanged(status),
        },
    );

    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('m'), Modifiers::NONE)),
    );
    assert_eq!(effects.len(), 0);
    assert!(state.local_media.audio_muted);
    assert!(state.banner.is_some());

    let mut levels = AudioLevelSnapshot::default();
    levels.remote_levels.insert("peer1".to_owned(), 0.8);
    let _ = reduce(
        &mut state,
        Action::Voice {
            generation: 4,
            event: VoiceEvent::LevelsUpdated(levels),
        },
    );
    assert_eq!(state.audio_levels.remote_levels.get("peer1"), Some(&0.8));
}

#[test]
fn listen_only_device_status_while_unmuted_mutes_both_meet_and_voice() {
    use kerm_meet_media::{AudioDeviceStatus, VoiceCommand, VoiceEvent};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.voice_generation = 4;
    state.local_media.audio_muted = false;
    state.audio_levels.local_level = 0.75;

    let status = AudioDeviceStatus::ListenOnly {
        output_name: "Speakers".to_owned(),
        reason: "no mic".to_owned(),
    };
    let effects = reduce(
        &mut state,
        Action::Voice {
            generation: 4,
            event: VoiceEvent::DeviceStatusChanged(status),
        },
    );

    assert_eq!(
        effects,
        vec![
            Effect::SendMeetCommand(MeetCommand::SetAudioMuted(true)),
            Effect::SendVoiceCommand(VoiceCommand::SetMuted(true)),
        ]
    );
    assert!(state.local_media.audio_muted);
    assert_eq!(state.audio_levels.local_level.to_bits(), 0.0_f32.to_bits());
}

#[test]
fn audio_picker_opens_navigates_and_persists_selection() {
    use kerm_meet_media::VoiceCommand;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;

    let eff = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('a'), Modifiers::NONE)),
    );
    assert_eq!(
        eff,
        vec![Effect::LoadAudioDevices {
            generation: state.session_generation,
        }]
    );

    let generation = state.session_generation;
    let _ = reduce(
        &mut state,
        Action::AudioDevicesLoaded {
            generation,
            devices: sample_audio_devices(),
        },
    );
    assert!(matches!(state.overlay, Overlay::AudioPicker(_)));

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::NONE)),
    );
    let applied = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.preferred_input.as_deref(), Some("USB Mic"));
    assert_eq!(
        applied,
        vec![
            Effect::SendVoiceCommand(VoiceCommand::SelectDevices {
                input: Some("USB Mic".to_owned()),
                output: Some("Headphones".to_owned()),
            }),
            Effect::SaveAudioDevices {
                input: Some("USB Mic".to_owned()),
                output: Some("Headphones".to_owned()),
            },
        ]
    );
}

#[test]
fn jingle_terminate_and_source_updates_require_matching_sid() {
    use kerm_meet_media::VoiceState;
    use kerm_meet_rt::{JingleOffer, JingleSourceUpdate};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.session_generation = 2;

    let offer = JingleOffer {
        iq_id: "iq1".to_owned(),
        from: "demo@muc.test.local/focus".to_owned(),
        sid: "sid-active".to_owned(),
        initiator: "demo@muc.test.local/focus".to_owned(),
        bundle_group: Vec::new(),
        contents: Vec::new(),
    };
    let start_effects = send_meet(&mut state, MeetEvent::JingleOfferReceived(offer));
    assert!(matches!(
        start_effects.as_slice(),
        [Effect::StartVoice { config, .. }] if config.offer.sid == "sid-active"
    ));

    let wrong_add = send_meet(
        &mut state,
        MeetEvent::JingleSourcesAdded(JingleSourceUpdate {
            sid: "sid-other".to_owned(),
            contents: Vec::new(),
        }),
    );
    assert_eq!(wrong_add, Vec::new());

    let wrong_term = send_meet(
        &mut state,
        MeetEvent::JingleTerminated {
            sid: "sid-other".to_owned(),
        },
    );
    assert_eq!(wrong_term, Vec::new());
    assert_eq!(state.voice_state, VoiceState::Connecting);
    assert_eq!(state.active_jingle_sid.as_deref(), Some("sid-active"));

    let valid_term = send_meet(
        &mut state,
        MeetEvent::JingleTerminated {
            sid: "sid-active".to_owned(),
        },
    );
    assert_eq!(valid_term, vec![Effect::StopVoice]);
    assert_eq!(state.voice_state, VoiceState::Disconnected);
    assert!(state.active_jingle_sid.is_none());
}

fn send_meet(state: &mut AppState, event: MeetEvent) -> Vec<Effect> {
    reduce(
        state,
        Action::Meet {
            generation: state.session_generation,
            event,
        },
    )
}

fn sample_audio_devices() -> kerm_meet_media::AudioDevices {
    use kerm_meet_media::{AudioDeviceInfo, AudioDevices};

    AudioDevices {
        inputs: vec![
            AudioDeviceInfo {
                name: "Built-in Mic".to_owned(),
                is_default: true,
            },
            AudioDeviceInfo {
                name: "USB Mic".to_owned(),
                is_default: false,
            },
        ],
        outputs: vec![AudioDeviceInfo {
            name: "Headphones".to_owned(),
            is_default: true,
        }],
    }
}

#[test]
fn audio_devices_loaded_ignored_on_stale_generation_or_lobby() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.room_input = "standup-dev".to_owned();
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    let gen1 = state.session_generation;
    state.reset_room();
    assert_eq!(state.screen, Screen::Lobby);
    assert_ne!(state.session_generation, gen1);

    // Late response from the previous room session is ignored.
    let _ = reduce(
        &mut state,
        Action::AudioDevicesLoaded {
            generation: gen1,
            devices: sample_audio_devices(),
        },
    );
    assert_eq!(state.overlay, Overlay::None);

    // Even a matching generation is ignored while on the Lobby screen.
    let gen2 = state.session_generation;
    let _ = reduce(
        &mut state,
        Action::AudioDevicesLoaded {
            generation: gen2,
            devices: sample_audio_devices(),
        },
    );
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn audio_devices_loaded_does_not_overwrite_theme_picker() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.session_generation = 3;
    state.open_theme_picker();
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::NONE)),
    );
    assert_eq!(state.theme_name, "kerm-light");

    let _ = reduce(
        &mut state,
        Action::AudioDevicesLoaded {
            generation: 3,
            devices: sample_audio_devices(),
        },
    );
    assert!(matches!(state.overlay, Overlay::ThemePicker(_)));

    // Esc still reverts to the original theme preserved by ThemePicker.
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_name, "kerm");
}

#[test]
fn audio_devices_loaded_opens_picker_on_matching_room_session() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;
    state.session_generation = 5;

    for ch in "/audio".chars() {
        let _ = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), Modifiers::NONE)),
        );
    }
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(effects, vec![Effect::LoadAudioDevices { generation: 5 }]);

    let _ = reduce(
        &mut state,
        Action::AudioDevicesLoaded {
            generation: 5,
            devices: sample_audio_devices(),
        },
    );
    assert!(matches!(state.overlay, Overlay::AudioPicker(_)));
}

fn sample_video_room_state() -> AppState {
    use kerm_meet_rt::{MediaFlags, Participant};
    use kerm_tui::GraphicsProtocol;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.graphics_protocol = GraphicsProtocol::Halfblocks;
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    state.session_generation = 2;
    state.voice_generation = 2;
    state.upsert_participant(Participant {
        endpoint_id: "ep-bob".to_owned(),
        nick: "Bob".to_owned(),
        media: MediaFlags {
            audio_muted: false,
            video_muted: false,
            raised_hand: false,
        },
        role: None,
        is_self: false,
    });
    state
}

#[test]
fn video_frame_and_speaker_pinning_emit_colibri_constraints() {
    use kerm_meet_media::{DecodedVideoFrame, VideoConstraints, VoiceCommand, VoiceEvent};

    let mut state = sample_video_room_state();
    let _ = reduce(
        &mut state,
        Action::Voice {
            generation: 2,
            event: VoiceEvent::VideoFrame(DecodedVideoFrame {
                endpoint_id: "ep-bob".to_owned(),
                width: 16,
                height: 16,
                rgba: vec![200; 16 * 16 * 4],
            }),
        },
    );
    assert!(state.video_frames.contains_key("ep-bob"));
    assert_eq!(
        state.active_video_source(),
        Some(VideoStageSource::Remote("ep-bob".to_owned()))
    );

    let pin_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('n'), Modifiers::NONE)),
    );
    assert_eq!(
        state.pinned_video_source,
        Some(VideoStageSource::Remote("ep-bob".to_owned()))
    );
    assert_eq!(
        pin_fx,
        vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
            VideoConstraints::active(180, Some("ep-bob".to_owned()))
        ))]
    );
}

#[test]
fn video_toggle_and_slash_command_pause_and_resume_video() {
    use kerm_meet_media::{VideoConstraints, VoiceCommand};

    let mut state = sample_video_room_state();
    let off_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('w'), Modifiers::NONE)),
    );
    assert!(!state.video_enabled);
    assert_eq!(state.active_video_source(), None);
    assert_eq!(
        off_fx,
        vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
            VideoConstraints::paused()
        ))]
    );

    state.room_focus = RoomFocus::Chat;
    state.replace_composer_text("/video on");
    let on_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(state.video_enabled);
    assert_eq!(
        on_fx,
        vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
            VideoConstraints::active(180, None)
        ))]
    );

    // HD graphics protocol (Kitty / Sixel) requests 360p simulcast layer
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Kitty;
    assert_eq!(state.desired_video_constraints().max_height, 360);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Sixel;
    assert_eq!(state.desired_video_constraints().max_height, 360);
}

#[test]
fn video_frame_evicted_on_camera_mute_and_rejected_after_participant_leaves() {
    use kerm_meet_media::{DecodedVideoFrame, VideoConstraints, VoiceCommand, VoiceEvent};
    use kerm_meet_rt::{MediaFlags, Participant};

    let mut state = sample_video_room_state();
    state.pinned_video_source = Some(VideoStageSource::Remote("ep-bob".to_owned()));
    let bob_frame = || Action::Voice {
        generation: 2,
        event: VoiceEvent::VideoFrame(DecodedVideoFrame {
            endpoint_id: "ep-bob".to_owned(),
            width: 8,
            height: 8,
            rgba: vec![128; 8 * 8 * 4],
        }),
    };
    let _ = reduce(&mut state, bob_frame());
    assert!(state.video_frames.contains_key("ep-bob"));

    // Remote camera mute evicts frame, unpins, and updates constraints
    let mute_fx = send_meet(
        &mut state,
        MeetEvent::ParticipantUpserted(Participant {
            endpoint_id: "ep-bob".to_owned(),
            nick: "Bob".to_owned(),
            media: MediaFlags {
                audio_muted: false,
                video_muted: true,
                raised_hand: false,
            },
            role: None,
            is_self: false,
        }),
    );
    assert!(!state.video_frames.contains_key("ep-bob"));
    assert_eq!(state.pinned_video_source, None);
    assert_eq!(state.active_video_source(), None);
    assert_eq!(
        mute_fx,
        vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
            VideoConstraints::active(180, None)
        ))]
    );

    // Late frame while muted is ignored
    let _ = reduce(&mut state, bob_frame());
    assert!(!state.video_frames.contains_key("ep-bob"));

    // Participant leaves -> late frame does not resurrect departed peer
    let _ = send_meet(
        &mut state,
        MeetEvent::ParticipantLeft {
            endpoint_id: "ep-bob".to_owned(),
        },
    );
    let _ = reduce(&mut state, bob_frame());
    assert!(!state.video_frames.contains_key("ep-bob"));
    assert_eq!(state.active_video_source(), None);
}

#[test]
fn local_camera_toggle_slash_cam_and_preview_lifecycle() {
    use kerm_meet_media::{DecodedVideoFrame, VoiceCommand, VoiceEvent};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    state.voice_generation = 4;

    let on_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('v'), Modifiers::NONE)),
    );
    assert!(!state.local_media.video_muted);
    assert_eq!(
        state.active_video_source(),
        Some(VideoStageSource::LocalPreview)
    );
    assert!(state.needs_tick());
    assert_eq!(
        on_fx,
        vec![
            Effect::SendMeetCommand(MeetCommand::SetVideoMuted(false)),
            Effect::SendVoiceCommand(VoiceCommand::SetVideoMuted(false)),
        ]
    );

    let _ = reduce(
        &mut state,
        Action::Voice {
            generation: 4,
            event: VoiceEvent::LocalVideoFrame(DecodedVideoFrame {
                endpoint_id: String::new(),
                width: 32,
                height: 18,
                rgba: vec![120; 32 * 18 * 4],
            }),
        },
    );
    assert!(state.local_video_frame.is_some());
    assert!(!state.needs_tick());

    state.pinned_video_source = Some(VideoStageSource::LocalPreview);
    assert_eq!(
        state.desired_video_constraints().on_stage_endpoints.len(),
        0
    );

    state.room_focus = RoomFocus::Chat;
    state.replace_composer_text("/cam off");
    let off_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(state.local_media.video_muted && state.local_video_frame.is_none());
    assert_eq!(state.pinned_video_source, None);
    assert_eq!(off_fx.len(), 2);
}

#[test]
fn unavailable_camera_reverts_mute_and_blocks_re_enabling() {
    use kerm_meet_media::{CameraDeviceStatus, VoiceEvent};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    state.session_generation = 4;
    state.voice_generation = 4;
    state.local_media.video_muted = false;

    let unavailable = CameraDeviceStatus::Unavailable {
        reason: "no camera".to_owned(),
    };
    let revert_fx = reduce(
        &mut state,
        Action::Voice {
            generation: 4,
            event: VoiceEvent::CameraStatusChanged(unavailable.clone()),
        },
    );
    assert!(state.local_media.video_muted);
    assert_eq!(state.camera_status, unavailable);
    assert!(state.banner.is_some());
    assert_eq!(
        revert_fx,
        vec![Effect::SendMeetCommand(MeetCommand::SetVideoMuted(true))]
    );

    let blocked = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('v'), Modifiers::NONE)),
    );
    assert_eq!(blocked, Vec::new());
    assert!(state.local_media.video_muted);
    assert_eq!(state.camera_status, unavailable);
}

fn sample_camera_devices() -> Vec<kerm_meet_media::CameraDeviceInfo> {
    use kerm_meet_media::CameraDeviceInfo;

    vec![
        CameraDeviceInfo {
            name: "Integrated Cam".to_owned(),
            is_default: true,
        },
        CameraDeviceInfo {
            name: "USB HD Cam".to_owned(),
            is_default: false,
        },
    ]
}

#[test]
fn camera_picker_loads_fences_selects_and_cancels() {
    use kerm_meet_media::VoiceCommand;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    state.session_generation = 7;
    let key = |code| Action::Key(KeyEvent::new(code, Modifiers::NONE));

    assert_eq!(
        reduce(&mut state, key(KeyCode::Char('c'))),
        vec![Effect::LoadCameraDevices { generation: 7 }]
    );

    let cams = sample_camera_devices();
    let _ = reduce(
        &mut state,
        Action::CameraDevicesLoaded {
            generation: 6,
            devices: cams.clone(),
        },
    );
    assert_eq!(state.overlay, Overlay::None);

    // Esc closes the picker without mutating preference or emitting effects.
    let load = |devices| Action::CameraDevicesLoaded {
        generation: 7,
        devices,
    };
    let _ = reduce(&mut state, load(cams.clone()));
    assert!(matches!(state.overlay, Overlay::CameraPicker(_)));
    let _ = reduce(&mut state, key(KeyCode::Down));
    assert_eq!(reduce(&mut state, key(KeyCode::Escape)), Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.preferred_camera, None);

    // Reopening and pressing Enter persists the newly selected camera.
    let _ = reduce(&mut state, load(cams));
    let _ = reduce(&mut state, key(KeyCode::Down));
    let apply_fx = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.preferred_camera.as_deref(), Some("USB HD Cam"));
    assert_eq!(
        apply_fx,
        vec![
            Effect::SendVoiceCommand(VoiceCommand::SelectCamera(Some("USB HD Cam".to_owned()))),
            Effect::SaveCameraDevice(Some("USB HD Cam".to_owned())),
        ]
    );
}

#[test]
fn camera_picker_select_resets_unavailable_status_and_allows_unmute() {
    use kerm_meet_media::{CameraDeviceInfo, CameraDeviceStatus, VoiceCommand};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    state.session_generation = 7;
    state.camera_status = CameraDeviceStatus::Unavailable {
        reason: "no camera".to_owned(),
    };

    let _ = reduce(
        &mut state,
        Action::CameraDevicesLoaded {
            generation: 7,
            devices: vec![CameraDeviceInfo {
                name: "USB HD Cam".to_owned(),
                is_default: true,
            }],
        },
    );
    let apply_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.camera_status, CameraDeviceStatus::Idle);
    assert_eq!(state.preferred_camera.as_deref(), Some("USB HD Cam"));
    assert_eq!(
        apply_fx,
        vec![
            Effect::SendVoiceCommand(VoiceCommand::SelectCamera(Some("USB HD Cam".to_owned()))),
            Effect::SaveCameraDevice(Some("USB HD Cam".to_owned())),
        ]
    );

    let unmute_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('v'), Modifiers::NONE)),
    );
    assert!(!state.local_media.video_muted);
    assert_eq!(
        unmute_fx,
        vec![
            Effect::SendMeetCommand(MeetCommand::SetVideoMuted(false)),
            Effect::SendVoiceCommand(VoiceCommand::SetVideoMuted(false)),
        ]
    );
}

#[test]
fn camera_devices_loaded_ignored_on_lobby_or_active_overlay() {
    use kerm_meet_media::CameraDeviceInfo;

    let cams = vec![CameraDeviceInfo {
        name: "Integrated Cam".to_owned(),
        is_default: true,
    }];

    // Ignored on Screen::Lobby even with a matching generation.
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.session_generation = 4;
    assert_eq!(state.screen, Screen::Lobby);
    let _ = reduce(
        &mut state,
        Action::CameraDevicesLoaded {
            generation: 4,
            devices: cams.clone(),
        },
    );
    assert_eq!(state.overlay, Overlay::None);

    // Ignored on Screen::Room when another overlay (e.g. ThemePicker) is already open.
    state.screen = Screen::Room;
    state.open_theme_picker();
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::NONE)),
    );
    assert_eq!(state.theme_name, "kerm-light");

    let _ = reduce(
        &mut state,
        Action::CameraDevicesLoaded {
            generation: 4,
            devices: cams,
        },
    );
    assert!(matches!(state.overlay, Overlay::ThemePicker(_)));

    // Esc still reverts the ThemePicker preview to the original preset.
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_name, "kerm");
}

#[test]
fn empty_camera_picker_enter_preserves_preference_and_status() {
    use kerm_meet_media::CameraDeviceStatus;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    state.session_generation = 7;
    state.preferred_camera = Some("USB HD Cam".to_owned());
    let unavailable = CameraDeviceStatus::Unavailable {
        reason: "no camera".to_owned(),
    };
    state.camera_status = unavailable.clone();

    let _ = reduce(
        &mut state,
        Action::CameraDevicesLoaded {
            generation: 7,
            devices: Vec::new(),
        },
    );
    assert!(matches!(state.overlay, Overlay::CameraPicker(_)));

    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.preferred_camera.as_deref(), Some("USB HD Cam"));
    assert_eq!(state.camera_status, unavailable);
    assert_eq!(fx, Vec::new());
}

#[test]
fn jingle_terminated_clears_local_video_and_stops_preview_ticks() {
    use kerm_meet_media::{CameraDeviceStatus, DecodedVideoFrame, VoiceEvent, VoiceState};
    use kerm_meet_rt::JingleOffer;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.session_generation = 2;
    let offer = JingleOffer {
        iq_id: "iq1".to_owned(),
        from: "demo@muc.test.local/focus".to_owned(),
        sid: "sid-active".to_owned(),
        initiator: "demo@muc.test.local/focus".to_owned(),
        bundle_group: Vec::new(),
        contents: Vec::new(),
    };
    let _ = send_meet(&mut state, MeetEvent::JingleOfferReceived(offer));
    let voice_gen = state.voice_generation;
    state.local_media.video_muted = false;
    state.camera_status = CameraDeviceStatus::Active {
        name: "USB Cam".to_owned(),
    };
    let _ = reduce(
        &mut state,
        Action::Voice {
            generation: voice_gen,
            event: VoiceEvent::LocalVideoFrame(DecodedVideoFrame {
                endpoint_id: String::new(),
                width: 16,
                height: 16,
                rgba: vec![200; 16 * 16 * 4],
            }),
        },
    );
    let seq_before = state.active_video_frame_seq();
    assert_ne!(seq_before, 0);

    let fx = send_meet(
        &mut state,
        MeetEvent::JingleTerminated {
            sid: "sid-active".to_owned(),
        },
    );
    assert_eq!(fx, vec![Effect::StopVoice]);
    assert_ne!(state.voice_generation, voice_gen);
    assert_eq!(state.voice_state, VoiceState::Disconnected);
    assert!(state.local_video_frame.is_none());
    assert_eq!(state.camera_status, CameraDeviceStatus::Idle);
    assert_eq!(state.active_video_frame_seq(), 0);
    assert!(!state.local_media.video_muted);
    assert_eq!(state.active_video_source(), None);
    assert!(!state.needs_tick());
}

#[test]
fn signaling_disconnect_stops_media_and_fences_late_voice_events() {
    use kerm_meet_media::{CameraDeviceStatus, DecodedVideoFrame, VoiceEvent, VoiceState};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    let generation = state.begin_room_join("demo".to_owned());
    state.connection = ConnectionState::Connected;
    state.active_jingle_sid = Some("sid-active".to_owned());
    state.voice_state = VoiceState::Connected { relayed: false };
    state.local_media.video_muted = false;
    state.camera_status = CameraDeviceStatus::Active {
        name: "USB Cam".to_owned(),
    };
    let voice_generation = state.voice_generation;
    let video_frame = || Action::Voice {
        generation: voice_generation,
        event: VoiceEvent::LocalVideoFrame(DecodedVideoFrame {
            endpoint_id: String::new(),
            width: 2,
            height: 2,
            rgba: vec![200; 2 * 2 * 4],
        }),
    };
    let _ = reduce(&mut state, video_frame());
    assert!(state.local_video_frame.is_some());

    let disconnected = || Action::Meet {
        generation,
        event: MeetEvent::ConnectionChanged(ConnectionState::Disconnected),
    };
    assert_eq!(reduce(&mut state, disconnected()), vec![Effect::StopVoice]);
    assert_eq!(state.connection, ConnectionState::Disconnected);
    assert_eq!(state.voice_state, VoiceState::Disconnected);
    assert!(state.active_jingle_sid.is_none());
    assert_eq!(state.camera_status, CameraDeviceStatus::Idle);
    assert_ne!(state.voice_generation, voice_generation);
    assert!(state.local_video_frame.is_none());

    assert_eq!(reduce(&mut state, video_frame()), Vec::new());
    assert!(state.local_video_frame.is_none());
    assert_eq!(reduce(&mut state, disconnected()), Vec::new());
}

#[test]
fn voice_disconnected_clears_local_video_and_stops_preview_ticks() {
    use kerm_meet_media::{CameraDeviceStatus, DecodedVideoFrame, VoiceEvent, VoiceState};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.session_generation = 3;
    state.voice_generation = 3;
    state.voice_state = VoiceState::Connected { relayed: false };
    state.local_media.video_muted = false;
    state.camera_status = CameraDeviceStatus::Active {
        name: "USB Cam".to_owned(),
    };
    let _ = reduce(
        &mut state,
        Action::Voice {
            generation: 3,
            event: VoiceEvent::LocalVideoFrame(DecodedVideoFrame {
                endpoint_id: String::new(),
                width: 16,
                height: 16,
                rgba: vec![200; 16 * 16 * 4],
            }),
        },
    );
    let seq_before = state.active_video_frame_seq();
    assert_ne!(seq_before, 0);

    let _ = reduce(
        &mut state,
        Action::Voice {
            generation: 3,
            event: VoiceEvent::StateChanged(VoiceState::Disconnected),
        },
    );
    assert_eq!(state.voice_state, VoiceState::Disconnected);
    assert!(state.local_video_frame.is_none());
    assert_eq!(state.camera_status, CameraDeviceStatus::Idle);
    assert_eq!(state.active_video_frame_seq(), 0);
    assert!(!state.local_media.video_muted);
    assert_eq!(state.active_video_source(), None);
    assert!(!state.needs_tick());
}

fn sample_jingle_offer(sid: &str) -> kerm_meet_rt::JingleOffer {
    kerm_meet_rt::JingleOffer {
        iq_id: format!("iq-{sid}"),
        from: "demo@muc.test.local/focus".to_owned(),
        sid: sid.to_owned(),
        initiator: "demo@muc.test.local/focus".to_owned(),
        bundle_group: Vec::new(),
        contents: Vec::new(),
    }
}

fn send_voice(
    state: &mut AppState,
    generation: u64,
    event: kerm_meet_media::VoiceEvent,
) -> Vec<Effect> {
    reduce(state, Action::Voice { generation, event })
}

#[test]
fn stale_voice_disconnected_after_jingle_reoffer_is_ignored() {
    use kerm_meet_media::{DecodedVideoFrame, VoiceEvent, VoiceState};

    let mut state = sample_video_room_state();
    state.local_media.video_muted = false;
    let room_gen = state.session_generation;

    let fx1 = send_meet(
        &mut state,
        MeetEvent::JingleOfferReceived(sample_jingle_offer("sid-1")),
    );
    let gen1 = state.voice_generation;
    assert!(matches!(
        fx1.as_slice(),
        [Effect::StartVoice { generation, .. }] if *generation == gen1
    ));

    let fx2 = send_meet(
        &mut state,
        MeetEvent::JingleOfferReceived(sample_jingle_offer("sid-2")),
    );
    let gen2 = state.voice_generation;
    assert_eq!(state.session_generation, room_gen);
    assert_ne!(gen2, gen1);
    assert!(matches!(
        fx2.as_slice(),
        [Effect::StartVoice { generation, .. }] if *generation == gen2
    ));

    let frame = |ep: &str| DecodedVideoFrame {
        endpoint_id: ep.to_owned(),
        width: 8,
        height: 8,
        rgba: vec![128; 8 * 8 * 4],
    };
    let _ = send_voice(
        &mut state,
        gen2,
        VoiceEvent::StateChanged(VoiceState::Connected { relayed: false }),
    );
    let _ = send_voice(&mut state, gen2, VoiceEvent::VideoFrame(frame("ep-bob")));
    let _ = send_voice(&mut state, gen2, VoiceEvent::LocalVideoFrame(frame("")));

    let stale_fx = send_voice(
        &mut state,
        gen1,
        VoiceEvent::StateChanged(VoiceState::Disconnected),
    );
    assert_eq!(stale_fx, Vec::new());
    assert_eq!(state.voice_state, VoiceState::Connected { relayed: false });
    assert!(state.video_frames.contains_key("ep-bob"));
    assert!(state.local_video_frame.is_some());
}

#[test]
fn non_active_video_frames_do_not_bump_active_video_frame_seq() {
    use kerm_meet_media::{DecodedVideoFrame, VoiceEvent};
    use kerm_meet_rt::{MediaFlags, Participant};

    let mut state = sample_video_room_state();
    state.local_media.video_muted = false;
    state.upsert_participant(Participant {
        endpoint_id: "ep-carol".to_owned(),
        nick: "Carol".to_owned(),
        media: MediaFlags {
            audio_muted: false,
            video_muted: false,
            raised_hand: false,
        },
        role: None,
        is_self: false,
    });
    let frame = |ep: &str| DecodedVideoFrame {
        endpoint_id: ep.to_owned(),
        width: 16,
        height: 16,
        rgba: vec![128; 16 * 16 * 4],
    };

    let bob = VideoStageSource::Remote("ep-bob".to_owned());
    let carol = VideoStageSource::Remote("ep-carol".to_owned());
    let _ = send_voice(&mut state, 2, VoiceEvent::VideoFrame(frame("ep-bob")));
    let _ = send_voice(&mut state, 2, VoiceEvent::VideoFrame(frame("ep-carol")));
    let _ = send_voice(&mut state, 2, VoiceEvent::LocalVideoFrame(frame("")));
    state.dominant_speaker = Some("ep-bob".to_owned());
    let bob_seq = state.active_video_frame_seq();
    assert_eq!(state.active_video_source(), Some(bob));
    assert_ne!(bob_seq, 0);

    // Local preview and non-active remote speaker frames leave active seq untouched.
    let _ = send_voice(&mut state, 2, VoiceEvent::LocalVideoFrame(frame("")));
    let _ = send_voice(&mut state, 2, VoiceEvent::VideoFrame(frame("ep-carol")));
    assert_eq!(state.active_video_frame_seq(), bob_seq);

    // A fresh frame for the active endpoint advances its sequence number.
    let _ = send_voice(&mut state, 2, VoiceEvent::VideoFrame(frame("ep-bob")));
    let bob_seq_next = state.active_video_frame_seq();
    assert!(bob_seq_next > bob_seq);

    // Pinning another endpoint switches to that endpoint's distinct sequence number.
    state.pinned_video_source = Some(carol.clone());
    let carol_seq = state.active_video_frame_seq();
    assert_eq!(state.active_video_source(), Some(carol));
    assert_ne!(carol_seq, 0);
    assert_ne!(carol_seq, bob_seq_next);

    // Pinning local preview switches again and ignores remote speaker frames.
    state.pinned_video_source = Some(VideoStageSource::LocalPreview);
    let local_seq = state.active_video_frame_seq();
    assert_ne!(local_seq, 0);
    assert_ne!(local_seq, carol_seq);
    let _ = send_voice(&mut state, 2, VoiceEvent::VideoFrame(frame("ep-bob")));
    assert_eq!(state.active_video_frame_seq(), local_seq);
}

#[test]
fn local_preview_remains_visible_when_remote_video_is_paused() {
    use kerm_meet_media::VoiceState;

    let mut state = sample_video_room_state();
    state.voice_state = VoiceState::Connected { relayed: false };
    state.local_media.video_muted = false;
    state.video_enabled = false;

    assert_eq!(
        state.video_stage_sources(),
        vec![VideoStageSource::LocalPreview]
    );
    assert_eq!(
        state.active_video_source(),
        Some(VideoStageSource::LocalPreview)
    );
}

#[test]
fn pinning_local_preview_while_remote_video_paused_does_not_resume_remote_video() {
    use kerm_meet_media::{VideoConstraints, VoiceCommand, VoiceState};
    use kerm_meet_rt::{MediaFlags, Participant};
    use kerm_tui::event::MouseButton;
    use ratatui::layout::Rect;

    let mut state = sample_video_room_state();
    state.voice_state = VoiceState::Connected { relayed: false };
    state.local_media.video_muted = false;
    state.video_enabled = false;
    state.upsert_participant(Participant {
        endpoint_id: "me".to_owned(),
        nick: "Alice".to_owned(),
        media: MediaFlags {
            video_muted: false,
            ..MediaFlags::default()
        },
        role: None,
        is_self: true,
    });
    let mut regions = state.layout.get();
    regions.participants_list = Rect::new(0, 4, 24, 10);
    state.layout.set(regions);

    let click_row = |row: u16| {
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 4,
            row: 4 + row,
            modifiers: Modifiers::NONE,
        })
    };

    // Row 0 is self (sorted first): pinning local preview keeps remote video paused.
    let pin_local_fx = reduce(&mut state, click_row(0));
    assert_eq!(
        state.pinned_video_source,
        Some(VideoStageSource::LocalPreview)
    );
    assert!(!state.video_enabled && pin_local_fx.is_empty());

    // Clicking self again unpins without resuming remote video.
    let unpin_local_fx = reduce(&mut state, click_row(0));
    assert_eq!(state.pinned_video_source, None);
    assert!(!state.video_enabled && unpin_local_fx.is_empty());

    // Row 1 is remote Bob: pinning a remote speaker explicitly resumes remote video reception.
    let pin_remote_fx = reduce(&mut state, click_row(1));
    assert_eq!(
        state.pinned_video_source,
        Some(VideoStageSource::Remote("ep-bob".to_owned()))
    );
    assert!(state.video_enabled);
    assert_eq!(
        pin_remote_fx,
        vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
            VideoConstraints::active(180, Some("ep-bob".to_owned()))
        ))]
    );
}

#[test]
fn sidebar_self_click_pins_only_when_local_camera_unmuted() {
    use kerm_meet_media::{VideoConstraints, VoiceCommand};
    use kerm_meet_rt::{MediaFlags, Participant};
    use kerm_tui::event::MouseButton;
    use ratatui::layout::Rect;

    let mut state = sample_video_room_state();
    state.room_focus = RoomFocus::Chat;
    state.local_media.video_muted = true;
    state.upsert_participant(Participant {
        endpoint_id: "me".to_owned(),
        nick: "Alice".to_owned(),
        media: MediaFlags {
            audio_muted: true,
            video_muted: true,
            raised_hand: false,
        },
        role: None,
        is_self: true,
    });
    let mut regions = state.layout.get();
    regions.participants_list = Rect::new(0, 4, 24, 10);
    state.layout.set(regions);

    let click_self = || {
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 4,
            row: 4,
            modifiers: Modifiers::NONE,
        })
    };

    // Clicking self while local camera is muted is a no-op for pinning.
    let muted_fx = reduce(&mut state, click_self());
    assert_eq!(state.room_focus, RoomFocus::Controls);
    assert_eq!(state.pinned_video_source, None);
    assert_eq!(muted_fx, Vec::new());

    // Once unmuted, clicking self toggles pin on LocalPreview.
    let expected_fx = vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
        VideoConstraints::active(180, None),
    ))];
    state.local_media.video_muted = false;
    let pin_fx = reduce(&mut state, click_self());
    assert_eq!(
        state.pinned_video_source,
        Some(VideoStageSource::LocalPreview)
    );
    assert_eq!(pin_fx, expected_fx);

    let unpin_fx = reduce(&mut state, click_self());
    assert_eq!(state.pinned_video_source, None);
    assert_eq!(unpin_fx, expected_fx);
}

#[test]
fn room_composer_alt_and_ctrl_backspace_delete_previous_word() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;
    state.composer.insert_str("hello meet world");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, Modifiers::ALT)),
    );
    assert_eq!(state.composer_text(), "hello meet ");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, Modifiers::CONTROL)),
    );
    assert_eq!(state.composer_text(), "hello ");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, Modifiers::NONE)),
    );
    assert_eq!(state.composer_text(), "hello");
}

#[test]
fn lobby_input_alt_and_ctrl_backspace_delete_previous_word() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice Smith".to_owned(), Vec::new());
    state.screen = Screen::Lobby;
    state.lobby_field = crate::state::LobbyField::Nick;

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, Modifiers::ALT)),
    );
    assert_eq!(state.nick_input, "Alice ");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, Modifiers::CONTROL)),
    );
    assert_eq!(state.nick_input, "");
}

#[test]
fn lobby_input_handles_alt_del_and_rejects_alt_or_control_chars() {
    let mut state = AppState::new(
        ThemePreset::Kerm,
        "Alice Marie Smith".to_owned(),
        Vec::new(),
    );
    state.screen = Screen::Lobby;
    state.lobby_field = crate::state::LobbyField::Nick;

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('\x7f'), Modifiers::ALT)),
    );
    assert_eq!(state.nick_input, "Alice Marie ");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('x'), Modifiers::ALT)),
    );
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('\x01'), Modifiers::NONE)),
    );
    assert_eq!(state.nick_input, "Alice Marie ");
}

fn populated_active_room_state() -> AppState {
    use kerm_meet_media::{CameraDeviceStatus, VoiceState};
    use kerm_meet_rt::MediaFlags;
    use kerm_tui::RgbaFrame;

    let mut state = sample_video_room_state();
    state.session_generation = 2;
    state.voice_generation = 5;
    state.active_room = Some("old-room".to_owned());
    state.room_focus = RoomFocus::Chat;
    state.overlay = Overlay::Help { scroll: 2 };
    state.banner = Some("stale banner".to_owned());
    state.connection = ConnectionState::Connected;
    state.local_media = MediaFlags {
        audio_muted: false,
        video_muted: false,
        raised_hand: true,
    };
    state.replace_composer_text("draft message");
    state.chat_scroll_offset = 4;
    state.unread_below = 3;
    state.active_jingle_sid = Some("sid-old".to_owned());
    state.voice_state = VoiceState::Connected { relayed: false };
    state.camera_status = CameraDeviceStatus::Active {
        name: "USB Cam".to_owned(),
    };
    state.audio_levels.local_level = 0.6;
    state
        .audio_levels
        .remote_levels
        .insert("ep-bob".to_owned(), 0.9);
    state.dominant_speaker = Some("ep-bob".to_owned());
    state.video_enabled = false;
    state.pinned_video_source = Some(VideoStageSource::Remote("ep-bob".to_owned()));
    state.set_remote_video_frame(
        "ep-bob".to_owned(),
        RgbaFrame {
            width: 4,
            height: 4,
            rgba: vec![255; 4 * 4 * 4],
        },
    );
    state.set_local_video_frame(RgbaFrame {
        width: 4,
        height: 4,
        rgba: vec![128; 4 * 4 * 4],
    });
    state
}

#[test]
fn join_requested_from_active_room_resets_all_room_and_voice_state() {
    use kerm_meet_media::{CameraDeviceStatus, VoiceState};
    use kerm_meet_rt::MediaFlags;

    let mut state = populated_active_room_state();
    let fx = reduce(&mut state, Action::JoinRequested("new-room".to_owned()));

    assert_eq!(state.session_generation, 3);
    assert_eq!(state.voice_generation, 6);
    assert!(matches!(
        fx.as_slice(),
        [Effect::Connect { generation: 3, room, nick }]
            if room.as_str() == "new-room" && nick.as_str() == "Alice"
    ));
    assert_eq!(state.screen, Screen::Room);
    assert_eq!(state.active_room.as_deref(), Some("new-room"));
    assert_eq!(state.banner, None);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.room_focus, RoomFocus::Controls);
    assert_eq!(state.connection, ConnectionState::Disconnected);
    assert_eq!(state.local_media, MediaFlags::default());
    assert!(state.participants.is_empty() && state.messages.is_empty());
    assert_eq!(state.composer_text(), "");
    assert_eq!((state.chat_scroll_offset, state.unread_below), (0, 0));
    assert!(state.active_jingle_sid.is_none() && state.extdisco.is_empty());
    assert_eq!(state.voice_state, VoiceState::Idle);
    assert_eq!(state.camera_status, CameraDeviceStatus::Idle);
    assert_eq!(state.audio_levels.local_level.to_bits(), 0.0_f32.to_bits());
    assert!(state.audio_levels.remote_levels.is_empty());
    assert_eq!(state.dominant_speaker, None);
    assert!(state.video_enabled && state.pinned_video_source.is_none());
    assert!(state.video_frames.is_empty() && state.local_video_frame.is_none());
}

#[test]
fn joined_room_events_cap_recent_rooms_at_eight_evicting_oldest() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());

    for idx in 1..=10 {
        let _ = send_meet(
            &mut state,
            MeetEvent::JoinedRoom {
                room: format!("room-{idx}"),
                local_endpoint_id: format!("ep-{idx}"),
            },
        );
    }

    assert_eq!(state.recent_rooms.len(), 8);
    assert_eq!(
        state.recent_rooms,
        vec![
            "room-10", "room-9", "room-8", "room-7", "room-6", "room-5", "room-4", "room-3"
        ]
    );
}

#[test]
fn paste_is_ignored_behind_open_overlays_in_lobby_and_room() {
    use kerm_tui::CompletionVisibility;

    let mut lobby = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    lobby.room_input = "standup".to_owned();
    lobby.open_theme_picker();
    let _ = reduce(&mut lobby, Action::Paste("hello".to_owned()));
    assert_eq!(lobby.room_input, "standup");

    let mut room = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    room.screen = Screen::Room;
    room.room_focus = RoomFocus::Chat;
    room.overlay = Overlay::Help { scroll: 0 };
    let _ = reduce(&mut room, Action::Paste("hello".to_owned()));
    assert_eq!(room.composer_text(), "");

    room.open_theme_picker();
    let _ = reduce(&mut room, Action::Paste("hello".to_owned()));
    assert_eq!(room.composer_text(), "");

    // Closing overlay allows paste and resets completion visibility & history navigation.
    room.overlay = Overlay::None;
    room.completion_visibility = CompletionVisibility::Dismissed;
    room.input_history.push("prev".to_owned());
    let _ = room.input_history.older("");
    let _ = reduce(&mut room, Action::Paste("hello".to_owned()));
    assert_eq!(room.composer_text(), "hello");
    assert_eq!(room.completion_visibility, CompletionVisibility::Visible);
    assert_eq!(room.input_history.newer(), None);
}

#[test]
fn mouse_wheel_moves_theme_audio_and_camera_picker_selection() {
    use crate::state::{AudioPickerState, CameraPickerState};

    let wheel = |kind| {
        Action::Mouse(MouseEvent {
            kind,
            column: 40,
            row: 12,
            modifiers: Modifiers::NONE,
        })
    };

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.open_theme_picker();
    let _ = reduce(&mut state, wheel(MouseEventKind::ScrollDown));
    assert_eq!(state.theme_name, "kerm-light");
    let _ = reduce(&mut state, wheel(MouseEventKind::ScrollUp));
    assert_eq!(state.theme_name, "kerm");

    state.overlay =
        Overlay::AudioPicker(AudioPickerState::open(sample_audio_devices(), None, None));
    let _ = reduce(&mut state, wheel(MouseEventKind::ScrollDown));
    assert!(matches!(
        &state.overlay,
        Overlay::AudioPicker(p) if p.input_selected == 1
    ));

    state.overlay = Overlay::CameraPicker(CameraPickerState::open(sample_camera_devices(), None));
    let _ = reduce(&mut state, wheel(MouseEventKind::ScrollDown));
    assert!(matches!(
        &state.overlay,
        Overlay::CameraPicker(p) if p.selected == 1
    ));
}

#[test]
fn device_pickers_support_ctrl_n_ctrl_p_and_q_cancel() {
    use crate::state::{AudioPickerSection, AudioPickerState, CameraPickerState};

    let press = |state: &mut AppState, code: KeyCode, mods: Modifiers| {
        let _ = reduce(state, Action::Key(KeyEvent::new(code, mods)));
    };
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.apply_keymap(kerm_tui::KeymapPreset::Vim);
    state.screen = Screen::Room;

    state.overlay =
        Overlay::AudioPicker(AudioPickerState::open(sample_audio_devices(), None, None));
    press(&mut state, KeyCode::Char('n'), Modifiers::CONTROL);
    assert!(matches!(&state.overlay, Overlay::AudioPicker(p) if p.input_selected == 1));
    press(&mut state, KeyCode::Char('p'), Modifiers::CONTROL);
    assert!(matches!(&state.overlay, Overlay::AudioPicker(p) if p.input_selected == 0));
    press(&mut state, KeyCode::Tab, Modifiers::NONE);
    assert!(
        matches!(&state.overlay, Overlay::AudioPicker(p) if p.section == AudioPickerSection::Output)
    );
    press(&mut state, KeyCode::Char('q'), Modifiers::NONE);
    assert_eq!(state.overlay, Overlay::None);

    state.overlay = Overlay::CameraPicker(CameraPickerState::open(sample_camera_devices(), None));
    press(&mut state, KeyCode::Char('n'), Modifiers::CONTROL);
    assert!(matches!(&state.overlay, Overlay::CameraPicker(p) if p.selected == 1));
    press(&mut state, KeyCode::Char('p'), Modifiers::CONTROL);
    assert!(matches!(&state.overlay, Overlay::CameraPicker(p) if p.selected == 0));
    press(&mut state, KeyCode::Char('q'), Modifiers::NONE);
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn slash_commands_match_case_insensitively_and_report_bare_slash_and_toggle_usage() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let submit = |state: &mut AppState, input: &str| {
        state.replace_composer_text(input);
        reduce(
            state,
            Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
        )
    };

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;

    let effects = submit(&mut state, "/HELP");
    assert_eq!(effects, Vec::new());
    assert_eq!(state.overlay, Overlay::Help { scroll: 0 });
    assert_eq!(state.banner, None);
    state.overlay = Overlay::None;
    state.sync_composer_focus();

    let effects = submit(&mut state, "/Theme tokyo-night");
    assert_eq!(state.theme_name, "tokyo-night");
    assert_eq!(
        effects,
        vec![Effect::SaveTheme {
            name: "tokyo-night".to_owned(),
            auto: true,
        }]
    );

    let effects = submit(&mut state, "/");
    assert_eq!(effects, Vec::new());
    assert_eq!(
        state.banner.as_deref(),
        Some(rust_i18n::t!("error.unknown_command").as_ref())
    );

    let effects = submit(&mut state, "/cam maybe");
    assert_eq!(effects, Vec::new());
    assert_eq!(
        state.banner.as_deref(),
        Some(rust_i18n::t!("error.invalid_toggle_arg", usage = "/cam [on|off]").as_ref())
    );

    let effects = submit(&mut state, "/video maybe");
    assert_eq!(effects, Vec::new());
    assert_eq!(
        state.banner.as_deref(),
        Some(rust_i18n::t!("error.invalid_toggle_arg", usage = "/video [on|off]").as_ref())
    );

    let effects = submit(&mut state, "/Quit");
    assert!(state.should_quit);
    assert_eq!(effects, vec![Effect::DisconnectSession]);
}

#[test]
fn room_composer_paste_preserves_newlines_and_strips_ansi_csi() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;

    let effects = reduce(
        &mut state,
        Action::Paste("\x1b[31mline1\x1b[0m\nline2\r\n\x1b[1;34mline3\x1b[0m".to_owned()),
    );
    assert_eq!(effects, Vec::new());
    assert_eq!(state.composer_text(), "line1\nline2\nline3");

    // Lobby single-line paste strips ANSI CSI sequences completely without leaving parameter bodies.
    let mut lobby = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    let _ = reduce(
        &mut lobby,
        Action::Paste("\x1b[31mstandup-room\x1b[0m".to_owned()),
    );
    assert_eq!(lobby.room_input, "standup-room");
}

#[test]
fn failed_and_aborted_joins_do_not_record_recent_rooms() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.room_input = "standup-dev".to_owned();

    // Starting a join emits only Connect — never RecordRecentRoom.
    let connect_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(matches!(connect_fx.as_slice(), [Effect::Connect { .. }]));
    assert_eq!(state.recent_rooms, Vec::<String>::new());

    // A failed join (error + disconnect) neither records nor persists the room.
    assert_eq!(
        send_meet(&mut state, MeetEvent::Error("connect failed".to_owned())),
        Vec::new()
    );
    assert_eq!(
        send_meet(
            &mut state,
            MeetEvent::ConnectionChanged(ConnectionState::Disconnected),
        ),
        Vec::new()
    );
    assert_eq!(state.recent_rooms, Vec::<String>::new());

    // Aborting the room join leaves recent_rooms untouched and fences stale JoinedRoom events.
    let aborted_gen = state.session_generation;
    let leave_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('l'), Modifiers::NONE)),
    );
    assert_eq!(
        leave_fx,
        vec![
            Effect::DisconnectSession,
            Effect::SetWindowTitle("kerm-meet".to_owned()),
        ]
    );
    assert_eq!(
        reduce(
            &mut state,
            Action::Meet {
                generation: aborted_gen,
                event: MeetEvent::JoinedRoom {
                    room: "standup-dev".to_owned(),
                    local_endpoint_id: "ep-stale".to_owned(),
                },
            },
        ),
        Vec::new()
    );
    assert_eq!(state.recent_rooms, Vec::<String>::new());
}

#[test]
fn joined_room_updates_recent_rooms_and_emits_record_recent_room() {
    let mut state = AppState::new(ThemePreset::Kerm, "  Alice  ".to_owned(), Vec::new());
    state.room_input = "standup-dev".to_owned();

    let connect_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert!(matches!(connect_fx.as_slice(), [Effect::Connect { .. }]));

    let joined_fx = send_meet(
        &mut state,
        MeetEvent::JoinedRoom {
            room: "standup-dev".to_owned(),
            local_endpoint_id: "ep-live".to_owned(),
        },
    );
    assert_eq!(state.recent_rooms, vec!["standup-dev"]);
    assert_eq!(state.active_room.as_deref(), Some("standup-dev"));
    assert_eq!(
        joined_fx,
        vec![
            Effect::RecordRecentRoom {
                room: "standup-dev".to_owned(),
                nick: "Alice".to_owned(),
            },
            Effect::SetWindowTitle("kerm-meet · standup-dev".to_owned()),
        ]
    );
}

#[test]
fn audio_picker_confirm_on_empty_device_lists_preserves_preferences_and_stays_open() {
    use kerm_meet_media::AudioDevices;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.session_generation = 5;
    state.preferred_input = Some("Saved Mic".to_owned());
    state.preferred_output = Some("Saved Headphones".to_owned());

    let _ = reduce(
        &mut state,
        Action::AudioDevicesLoaded {
            generation: 5,
            devices: AudioDevices::default(),
        },
    );
    assert!(matches!(state.overlay, Overlay::AudioPicker(_)));

    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(effects, Vec::new());
    assert!(matches!(state.overlay, Overlay::AudioPicker(_)));
    assert_eq!(state.preferred_input.as_deref(), Some("Saved Mic"));
    assert_eq!(state.preferred_output.as_deref(), Some("Saved Headphones"));

    let esc_effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Escape, Modifiers::NONE)),
    );
    assert_eq!(esc_effects, Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.preferred_input.as_deref(), Some("Saved Mic"));
    assert_eq!(state.preferred_output.as_deref(), Some("Saved Headphones"));
}

#[test]
fn audio_picker_confirm_with_empty_inputs_preserves_saved_input_preference() {
    use kerm_meet_media::{AudioDeviceInfo, AudioDevices, VoiceCommand};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.session_generation = 5;
    state.preferred_input = Some("USB Mic".to_owned());
    state.preferred_output = Some("Old Headphones".to_owned());

    let _ = reduce(
        &mut state,
        Action::AudioDevicesLoaded {
            generation: 5,
            devices: AudioDevices {
                inputs: Vec::new(),
                outputs: vec![AudioDeviceInfo {
                    name: "Speakers".to_owned(),
                    is_default: true,
                }],
            },
        },
    );
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.preferred_input.as_deref(), Some("USB Mic"));
    assert_eq!(state.preferred_output.as_deref(), Some("Speakers"));
    assert_eq!(
        effects,
        vec![
            Effect::SendVoiceCommand(VoiceCommand::SelectDevices {
                input: Some("USB Mic".to_owned()),
                output: Some("Speakers".to_owned()),
            }),
            Effect::SaveAudioDevices {
                input: Some("USB Mic".to_owned()),
                output: Some("Speakers".to_owned()),
            },
        ]
    );
}

#[test]
fn audio_picker_confirm_with_empty_outputs_preserves_saved_output_preference() {
    use kerm_meet_media::{AudioDeviceInfo, AudioDevices, VoiceCommand};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.session_generation = 5;
    state.preferred_input = Some("USB Mic".to_owned());
    state.preferred_output = Some("Speakers".to_owned());

    let _ = reduce(
        &mut state,
        Action::AudioDevicesLoaded {
            generation: 5,
            devices: AudioDevices {
                inputs: vec![AudioDeviceInfo {
                    name: "Studio Mic".to_owned(),
                    is_default: true,
                }],
                outputs: Vec::new(),
            },
        },
    );
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.preferred_input.as_deref(), Some("Studio Mic"));
    assert_eq!(state.preferred_output.as_deref(), Some("Speakers"));
    assert_eq!(
        effects,
        vec![
            Effect::SendVoiceCommand(VoiceCommand::SelectDevices {
                input: Some("Studio Mic".to_owned()),
                output: Some("Speakers".to_owned()),
            }),
            Effect::SaveAudioDevices {
                input: Some("Studio Mic".to_owned()),
                output: Some("Speakers".to_owned()),
            },
        ]
    );
}

#[test]
fn mid_call_audio_degradation_mutes_and_surfaces_banner() {
    use kerm_meet_media::{AudioDeviceStatus, VoiceCommand, VoiceEvent};
    use rust_i18n::t;

    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    state.voice_generation = 4;
    state.local_media.audio_muted = false;
    state.audio_status = Some(AudioDeviceStatus::Ready {
        input_name: "USB Mic".to_owned(),
        output_name: "Headphones".to_owned(),
    });
    let status_action = |st| Action::Voice {
        generation: 4,
        event: VoiceEvent::DeviceStatusChanged(st),
    };

    let listen_effects = reduce(
        &mut state,
        status_action(AudioDeviceStatus::ListenOnly {
            output_name: "Headphones".to_owned(),
            reason: "mic unplugged".to_owned(),
        }),
    );
    assert_eq!(
        listen_effects,
        vec![
            Effect::SendMeetCommand(MeetCommand::SetAudioMuted(true)),
            Effect::SendVoiceCommand(VoiceCommand::SetMuted(true)),
        ]
    );
    assert!(state.local_media.audio_muted);
    let expected_mic = t!("error.mic_lost", key = "a").into_owned();
    let expected_audio = t!("error.audio_lost", key = "a").into_owned();
    assert_eq!(state.banner.as_deref(), Some(expected_mic.as_str()));

    state.banner = None;
    let unavail = AudioDeviceStatus::Unavailable {
        reason: "speakers disconnected".to_owned(),
    };
    assert_eq!(reduce(&mut state, status_action(unavail)), Vec::new());
    assert!(state.local_media.audio_muted);
    assert_eq!(state.banner.as_deref(), Some(expected_audio.as_str()));

    state.banner = None;
    let m_key = Action::Key(KeyEvent::new(KeyCode::Char('m'), Modifiers::NONE));
    assert_eq!(reduce(&mut state, m_key), Vec::new());
    assert!(state.local_media.audio_muted);
    assert_eq!(state.banner.as_deref(), Some(expected_audio.as_str()));
}

#[test]
fn message_send_failed_restores_empty_composer_without_clobbering_new_input() {
    use rust_i18n::t;

    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.begin_room_join("standup-dev".to_owned());
    state.room_focus = RoomFocus::Chat;
    let enter = || Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE));
    let fail = |body: Option<&str>, reason: &str| MeetEvent::MessageSendFailed {
        body: body.map(str::to_owned),
        reason: reason.to_owned(),
    };

    // 1. Echoed body + sanitized server reason restores empty composer for one-key retry.
    state.replace_composer_text("first attempt");
    let _ = reduce(&mut state, enter());
    assert_eq!(state.composer_text(), "");
    assert_eq!(
        state.pending_outgoing_chat.as_deref(),
        Some("first attempt")
    );
    assert_eq!(
        send_meet(
            &mut state,
            fail(Some("first attempt"), "\x1b[31mnot-acceptable\x1b[0m")
        ),
        Vec::new()
    );
    assert_eq!(
        state.banner,
        Some(t!("error.message_send_failed", reason = "not-acceptable").into_owned())
    );
    assert_eq!(state.composer_text(), "first attempt");
    assert_eq!(state.pending_outgoing_chat, None);

    // 2. Server error without echoed `<body>` falls back to `pending_outgoing_chat`.
    let _ = reduce(&mut state, enter());
    assert_eq!(send_meet(&mut state, fail(None, "forbidden")), Vec::new());
    assert_eq!(
        state.banner,
        Some(t!("error.message_send_failed", reason = "forbidden").into_owned())
    );
    assert_eq!(state.composer_text(), "first attempt");

    // 3. Existing draft in composer is never overwritten by a late send failure.
    let _ = reduce(&mut state, enter());
    state.replace_composer_text("new draft");
    assert_eq!(
        send_meet(&mut state, fail(Some("first attempt"), "forbidden")),
        Vec::new()
    );
    assert_eq!(state.composer_text(), "new draft");
}

#[test]
fn message_send_failed_sanitizes_body_and_reescapes_leading_slash_for_retry() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.begin_room_join("standup-dev".to_owned());
    state.room_focus = RoomFocus::Chat;
    let enter = || Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE));

    // 1. ANSI/OSC escape sequences and C0/C1 controls in echoed body are stripped on restore.
    assert_eq!(
        send_meet(
            &mut state,
            MeetEvent::MessageSendFailed {
                body: Some("\x1b]52;c;abc\x07\x1b[31mhello\x1b[0m\r\nworld\u{0007}".to_owned()),
                reason: "rejected".to_owned(),
            }
        ),
        Vec::new()
    );
    assert_eq!(state.composer_text(), "hello\nworld");
    assert!(!state.composer_text().contains('\x1b'));

    // 2. Escaped `//leave` message re-escapes leading `/` on restore so Enter retries chat, not `/leave`.
    state.replace_composer_text("//leave");
    let sent = reduce(&mut state, enter());
    assert_eq!(
        sent,
        vec![Effect::SendMeetCommand(MeetCommand::SendChat(
            "/leave".to_owned()
        ))]
    );
    assert_eq!(state.banner, None);
    assert_eq!(
        send_meet(
            &mut state,
            MeetEvent::MessageSendFailed {
                body: Some("/leave".to_owned()),
                reason: "not-acceptable".to_owned(),
            }
        ),
        Vec::new()
    );
    assert_eq!(state.composer_text(), "//leave");
    let retried = reduce(&mut state, enter());
    assert_eq!(
        retried,
        vec![Effect::SendMeetCommand(MeetCommand::SendChat(
            "/leave".to_owned()
        ))]
    );
    assert_eq!(state.screen, Screen::Room);
    assert_eq!(state.banner, None);
}

#[test]
fn custom_theme_new_and_builtin_edit_validation_work() {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;

    let submit = |state: &mut AppState, input: &str| {
        state.replace_composer_text(input);
        reduce(
            state,
            Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
        )
    };

    for cmd in [
        "/theme edit",
        "/theme edit kerm",
        "/theme new",
        "/theme new new",
    ] {
        assert_eq!(submit(&mut state, cmd), Vec::new(), "cmd={cmd}");
        assert_eq!(state.banner_kind, kerm_tui::BannerKind::Error);
    }
    assert_eq!(
        submit(&mut state, "/theme new gruvbox"),
        vec![Effect::CreateTheme {
            name: "gruvbox".to_owned(),
            source: kerm_tui::ThemePalette::from_preset(ThemePreset::Kerm),
        }]
    );

    let sample = std::path::PathBuf::from("gruvbox.toml");
    for (outcome, expected) in [
        (
            kerm_tui::ThemeFileOutcome::AlreadyExists("nord".to_owned()),
            kerm_tui::BannerKind::Error,
        ),
        (
            kerm_tui::ThemeFileOutcome::NotFound("ghost".to_owned()),
            kerm_tui::BannerKind::Error,
        ),
        (
            kerm_tui::ThemeFileOutcome::Opened(sample),
            kerm_tui::BannerKind::Info,
        ),
    ] {
        assert_eq!(
            reduce(&mut state, Action::ThemeFileResult(outcome)),
            Vec::new()
        );
        assert_eq!(state.banner_kind, expected);
    }
}

#[test]
fn custom_theme_commands_reload_and_edit_work() -> Result<(), Box<dyn std::error::Error>> {
    let submit = |state: &mut AppState, input: &str| {
        state.replace_composer_text(input);
        reduce(
            state,
            Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
        )
    };
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    std::fs::write(dir.join("nord.toml"), "accent = \"#88c0d0\"\n")?;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;

    let reg = kerm_tui::ThemeRegistry::load_from_dir(dir);
    assert_eq!(
        submit(&mut state, "/theme reload"),
        vec![Effect::ReloadThemes]
    );
    let _ = reduce(&mut state, Action::ThemesReloaded(reg));
    assert_eq!(state.theme_registry.custom_count(), 1);
    assert_eq!(
        submit(&mut state, "/theme NORD"),
        vec![Effect::SaveTheme {
            name: "nord".to_owned(),
            auto: true,
        }]
    );
    assert_eq!(state.theme_name, "nord");
    assert_eq!(
        state.theme.accent,
        ratatui::style::Color::Rgb(0x88, 0xc0, 0xd0)
    );
    let edit = |n: &str| Effect::EditTheme { name: n.to_owned() };
    assert_eq!(submit(&mut state, "/theme edit"), vec![edit("nord")]);
    assert_eq!(
        submit(&mut state, "/theme edit gruvbox"),
        vec![edit("gruvbox")]
    );

    Ok(())
}

#[test]
fn theme_new_created_outcome_registers_activates_and_persists()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let mut state = AppState::new(ThemePreset::TokyoNight, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;

    let gruvbox_path = kerm_tui::create_theme_file(
        dir,
        "gruvbox",
        state
            .theme_registry
            .active_source_palette(&state.theme_name),
    )?;
    let reloaded = kerm_tui::PaletteRegistry::load_from_dir(dir);
    let fx = reduce(
        &mut state,
        Action::ThemeFileResult(kerm_tui::ThemeFileOutcome::Created {
            name: "gruvbox".to_owned(),
            path: gruvbox_path,
            registry: reloaded,
        }),
    );
    assert_eq!(state.theme_name, "gruvbox");
    assert!(state.theme_registry.find("gruvbox").is_some());
    assert_eq!(
        state.theme.accent,
        kerm_tui::Theme::from_preset(ThemePreset::TokyoNight).accent
    );
    assert_eq!(
        fx,
        vec![Effect::SaveTheme {
            name: "gruvbox".to_owned(),
            auto: true,
        }]
    );
    assert_eq!(state.banner_kind, kerm_tui::BannerKind::Info);

    Ok(())
}

#[test]
fn custom_theme_scrolled_picker_click_applies_entry() -> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;

    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    std::fs::write(dir.join("nord.toml"), "accent = \"#88c0d0\"\n")?;
    std::fs::write(dir.join("solar.toml"), "accent = \"#b58900\"\n")?;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.reload_themes(kerm_tui::ThemeRegistry::load_from_dir(dir));
    state.open_theme_picker();
    state.layout.set(crate::state::LayoutRegions {
        overlay_modal: Rect::new(10, 4, 56, 10),
        theme_list: Rect::new(12, 6, 52, 4),
        theme_list_offset: ThemePreset::ALL.len(),
        ..crate::state::LayoutRegions::default()
    });
    let effects = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 15,
            row: 7,
            modifiers: Modifiers::NONE,
        }),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_name, "solar");
    assert_eq!(
        effects,
        vec![Effect::SaveTheme {
            name: "solar".to_owned(),
            auto: true,
        }]
    );

    Ok(())
}

#[test]
fn mode_2031_live_switches_builtin_and_custom_theme_pairs() -> Result<(), Box<dyn std::error::Error>>
{
    use kerm_tui::ColorScheme;

    let submit = |state: &mut AppState, input: &str| {
        state.replace_composer_text(input);
        reduce(
            state,
            Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
        )
    };
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    std::fs::write(
        dir.join("brand.toml"),
        "is_light = false\naccent = \"#112233\"\n",
    )?;
    std::fs::write(
        dir.join("brand-light.toml"),
        "is_light = true\naccent = \"#445566\"\n",
    )?;
    std::fs::write(
        dir.join("solo.toml"),
        "is_light = false\naccent = \"#778899\"\n",
    )?;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;
    state.reload_themes(kerm_tui::ThemeRegistry::load_from_dir(dir));

    assert_eq!(state.theme_name, "kerm");
    assert!(state.theme_auto);
    assert_eq!(state.detected_color_scheme, None);

    assert_eq!(
        reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Light)),
        Vec::new()
    );
    assert_eq!(state.theme_name, "kerm-light");
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    assert_eq!(state.theme_name, "kerm");

    let _ = submit(&mut state, "/theme tokyo-night");
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Light));
    assert_eq!(state.theme_name, "tokyo-day");
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    assert_eq!(state.theme_name, "tokyo-night");

    let _ = submit(&mut state, "/theme brand");
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Light));
    assert_eq!(state.theme_name, "brand-light");
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    assert_eq!(state.theme_name, "brand");

    let _ = submit(&mut state, "/theme solo");
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Light));
    assert_eq!(state.theme_name, "solo");
    Ok(())
}

#[test]
fn mode_2031_opposite_polarity_disables_auto_and_theme_auto_command_works() {
    use kerm_tui::ColorScheme;

    let submit = |state: &mut AppState, input: &str| {
        state.replace_composer_text(input);
        reduce(
            state,
            Action::Key(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
        )
    };
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;

    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    let fx = submit(&mut state, "/theme kerm-light");
    assert_eq!(state.theme_name, "kerm-light");
    assert!(!state.theme_auto);
    assert_eq!(
        fx,
        vec![Effect::SaveTheme {
            name: "kerm-light".to_owned(),
            auto: false,
        }]
    );
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    assert_eq!(state.theme_name, "kerm-light");

    let on_fx = submit(&mut state, "/theme auto on");
    assert!(state.theme_auto);
    assert_eq!(state.theme_name, "kerm");
    assert_eq!(
        on_fx,
        vec![Effect::SaveTheme {
            name: "kerm".to_owned(),
            auto: true,
        }]
    );
    let off_fx = submit(&mut state, "/theme auto");
    assert!(!state.theme_auto);
    assert_eq!(
        off_fx,
        vec![Effect::SaveTheme {
            name: "kerm".to_owned(),
            auto: false,
        }]
    );
    let _ = submit(&mut state, "/theme auto on");
    assert_eq!(submit(&mut state, "/theme auto nope"), Vec::new());
    assert_eq!(state.banner_kind, kerm_tui::BannerKind::Error);
}

#[test]
fn mode_2031_theme_picker_preview_guard_toggle_and_no_color() {
    use kerm_tui::ColorScheme;

    let key = |code: KeyCode| KeyEvent::new(code, Modifiers::NONE);
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;

    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    state.open_theme_picker();
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    assert_eq!(state.theme_name, "kerm-light");
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Light));
    assert_eq!(state.theme_name, "kerm-light");
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Char('a')))),
        vec![Effect::SaveThemeAuto(false)]
    );
    assert!(!state.theme_auto);
    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Char('a')))),
        vec![Effect::SaveThemeAuto(true)]
    );
    assert!(state.theme_auto);
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_name, "kerm-light");

    state.theme.monochrome = true;
    let _ = reduce(&mut state, Action::ColorSchemeChanged(ColorScheme::Dark));
    assert_eq!(state.theme_name, "kerm");
    assert!(state.theme.monochrome);
    state.replace_composer_text("/theme auto off");
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(state.theme.monochrome);
}

#[test]
fn lobby_ten_digit_code_fences_stale_and_handles_errors_without_exiting()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_rt::RoomName;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    let effects = reduce(&mut state, Action::JoinRequested("123-4567-890".to_owned()));
    assert_eq!(state.screen, Screen::Lobby);
    assert!(state.launch.resolving_code && state.needs_tick());
    assert_eq!(
        effects,
        vec![Effect::ResolveMeetingCode {
            generation: 1,
            digits: "1234567890".to_owned(),
        }]
    );

    let ignored = reduce(
        &mut state,
        Action::MeetingCodeResolved {
            generation: 99,
            result: Ok(RoomName::parse("wrong-room")?),
        },
    );
    assert_eq!(ignored, Vec::new());
    assert_eq!(state.screen, Screen::Lobby);

    let err_fx = reduce(
        &mut state,
        Action::MeetingCodeResolved {
            generation: 1,
            result: Err("Meeting code not found".to_owned()),
        },
    );
    assert_eq!(err_fx, vec![Effect::ClearPendingJwt]);
    assert!(!state.should_quit && !state.launch.resolving_code);
    assert_eq!(state.screen, Screen::Lobby);
    assert_eq!(state.banner.as_deref(), Some("Meeting code not found"));
    Ok(())
}

#[test]
fn in_flight_code_resolution_cannot_hijack_subsequent_room_join()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_rt::RoomName;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    let first_fx = reduce(&mut state, Action::JoinRequested("123-4567-890".to_owned()));
    assert_eq!(
        first_fx,
        vec![Effect::ResolveMeetingCode {
            generation: 1,
            digits: "1234567890".to_owned(),
        }]
    );

    let join_fx = reduce(&mut state, Action::JoinRequested("standup-dev".to_owned()));
    assert_eq!(state.screen, Screen::Room);
    assert_eq!(state.active_room.as_deref(), Some("standup-dev"));
    assert_eq!(join_fx.len(), 1);

    let late_fx = reduce(
        &mut state,
        Action::MeetingCodeResolved {
            generation: 1,
            result: Ok(RoomName::parse("old-room")?),
        },
    );
    assert_eq!(late_fx, Vec::new());
    assert_eq!(state.active_room.as_deref(), Some("standup-dev"));
    Ok(())
}

#[test]
fn lobby_ten_digit_code_resolves_and_connects() -> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_rt::{DisplayName, RoomName};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    let effects = reduce(&mut state, Action::JoinRequested("1234567890".to_owned()));
    assert_eq!(
        effects,
        vec![Effect::ResolveMeetingCode {
            generation: 1,
            digits: "1234567890".to_owned(),
        }]
    );
    let ok_fx = reduce(
        &mut state,
        Action::MeetingCodeResolved {
            generation: 1,
            result: Ok(RoomName::parse("resolved-slug")?),
        },
    );
    assert_eq!(state.screen, Screen::Room);
    assert_eq!(state.active_room.as_deref(), Some("resolved-slug"));
    assert_eq!(
        ok_fx,
        vec![Effect::Connect {
            generation: state.session_generation,
            room: RoomName::parse("resolved-slug")?,
            nick: DisplayName::parse("Alice")?,
        }]
    );
    Ok(())
}

#[test]
fn profile_auto_nick_prefills_unmodified_lobby_and_never_overwrites_user_input()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_rt::DisplayName;

    let mut state = AppState::new(ThemePreset::Kerm, "os-user".to_owned(), Vec::new());
    let _ = reduce(
        &mut state,
        Action::ProfileNickLoaded(DisplayName::parse("Alice Martin")?),
    );
    assert_eq!(state.nick_input, "Alice Martin");

    // Once user types in Nick field, late profile responses must not overwrite it.
    state.lobby_field = crate::state::LobbyField::Nick;
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('!'), Modifiers::NONE)),
    );
    assert!(state.launch.nick_edited);
    assert_eq!(state.nick_input, "Alice Martin!");

    let _ = reduce(
        &mut state,
        Action::ProfileNickLoaded(DisplayName::parse("Stale Name")?),
    );
    assert_eq!(state.nick_input, "Alice Martin!");
    Ok(())
}

fn left_click_action(column: u16, row: u16) -> Action {
    Action::Mouse(MouseEvent {
        kind: MouseEventKind::Down(kerm_tui::event::MouseButton::Left),
        column,
        row,
        modifiers: Modifiers::NONE,
    })
}

fn sample_multi_audio_devices() -> kerm_meet_media::AudioDevices {
    use kerm_meet_media::{AudioDeviceInfo, AudioDevices};

    AudioDevices {
        inputs: vec![
            AudioDeviceInfo {
                name: "Built-in Mic".to_owned(),
                is_default: true,
            },
            AudioDeviceInfo {
                name: "USB Mic".to_owned(),
                is_default: false,
            },
        ],
        outputs: vec![
            AudioDeviceInfo {
                name: "Built-in Speakers".to_owned(),
                is_default: true,
            },
            AudioDeviceInfo {
                name: "Headphones".to_owned(),
                is_default: false,
            },
        ],
    }
}

#[test]
fn audio_picker_mouse_click_selects_input_row() -> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_media::VoiceCommand;
    use ratatui::{Terminal, backend::TestBackend};

    use crate::state::AudioPickerState;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.begin_room_join("standup-dev".to_owned());
    state.overlay = Overlay::AudioPicker(AudioPickerState::open(
        sample_multi_audio_devices(),
        None,
        None,
    ));
    let mut terminal = Terminal::new(TestBackend::new(100, 30))?;
    terminal.draw(|frame| crate::ui::draw(frame, &state))?;
    let regions = state.layout.get();
    assert!(regions.audio_input_list.height >= 2);

    let heading_fx = reduce(
        &mut state,
        left_click_action(
            regions.audio_input_list.x + 2,
            regions.audio_input_list.y - 1,
        ),
    );
    assert_eq!(heading_fx, Vec::new());
    assert!(matches!(state.overlay, Overlay::AudioPicker(_)));

    let input_fx = reduce(
        &mut state,
        left_click_action(
            regions.audio_input_list.x + 2,
            regions.audio_input_list.y + 1,
        ),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.preferred_input.as_deref(), Some("USB Mic"));
    assert_eq!(state.preferred_output.as_deref(), Some("Built-in Speakers"));
    assert_eq!(
        input_fx,
        vec![
            Effect::SendVoiceCommand(VoiceCommand::SelectDevices {
                input: Some("USB Mic".to_owned()),
                output: Some("Built-in Speakers".to_owned()),
            }),
            Effect::SaveAudioDevices {
                input: Some("USB Mic".to_owned()),
                output: Some("Built-in Speakers".to_owned()),
            },
        ]
    );
    Ok(())
}

#[test]
fn audio_picker_mouse_click_selects_output_row() -> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_media::VoiceCommand;
    use ratatui::{Terminal, backend::TestBackend};

    use crate::state::AudioPickerState;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.begin_room_join("standup-dev".to_owned());
    state.preferred_input = Some("USB Mic".to_owned());
    state.overlay = Overlay::AudioPicker(AudioPickerState::open(
        sample_multi_audio_devices(),
        state.preferred_input.as_deref(),
        None,
    ));
    let mut terminal = Terminal::new(TestBackend::new(100, 30))?;
    terminal.draw(|frame| crate::ui::draw(frame, &state))?;
    let regions = state.layout.get();
    assert!(regions.audio_output_list.height >= 2);

    let output_fx = reduce(
        &mut state,
        left_click_action(
            regions.audio_output_list.x + 2,
            regions.audio_output_list.y + 1,
        ),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.preferred_input.as_deref(), Some("USB Mic"));
    assert_eq!(state.preferred_output.as_deref(), Some("Headphones"));
    assert_eq!(
        output_fx,
        vec![
            Effect::SendVoiceCommand(VoiceCommand::SelectDevices {
                input: Some("USB Mic".to_owned()),
                output: Some("Headphones".to_owned()),
            }),
            Effect::SaveAudioDevices {
                input: Some("USB Mic".to_owned()),
                output: Some("Headphones".to_owned()),
            },
        ]
    );
    Ok(())
}

#[test]
fn camera_picker_mouse_click_selects_device_row() -> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_media::{CameraDeviceStatus, VoiceCommand};
    use ratatui::{Terminal, backend::TestBackend};

    use crate::state::CameraPickerState;

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.begin_room_join("standup-dev".to_owned());
    state.camera_status = CameraDeviceStatus::Unavailable {
        reason: "disconnected".to_owned(),
    };
    state.overlay = Overlay::CameraPicker(CameraPickerState::open(sample_camera_devices(), None));
    let mut terminal = Terminal::new(TestBackend::new(100, 30))?;
    terminal.draw(|frame| crate::ui::draw(frame, &state))?;
    let regions = state.layout.get();
    assert!(regions.camera_list.height >= 2);

    let heading_fx = reduce(
        &mut state,
        left_click_action(regions.camera_list.x + 2, regions.camera_list.y - 1),
    );
    assert_eq!(heading_fx, Vec::new());
    assert!(matches!(state.overlay, Overlay::CameraPicker(_)));

    let expected_name = sample_camera_devices()[1].name.clone();
    let cam_fx = reduce(
        &mut state,
        left_click_action(regions.camera_list.x + 2, regions.camera_list.y + 1),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state.preferred_camera.as_deref(),
        Some(expected_name.as_str())
    );
    assert_eq!(state.camera_status, CameraDeviceStatus::Idle);
    assert_eq!(
        cam_fx,
        vec![
            Effect::SendVoiceCommand(VoiceCommand::SelectCamera(Some(expected_name.clone()))),
            Effect::SaveCameraDevice(Some(expected_name)),
        ]
    );
    Ok(())
}

#[test]
fn empty_device_pickers_ignore_mouse_clicks() -> Result<(), Box<dyn std::error::Error>> {
    use kerm_meet_media::AudioDevices;
    use ratatui::{Terminal, backend::TestBackend};

    use crate::state::{AudioPickerState, CameraPickerState};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.begin_room_join("standup-dev".to_owned());
    let mut terminal = Terminal::new(TestBackend::new(100, 30))?;

    state.overlay =
        Overlay::AudioPicker(AudioPickerState::open(AudioDevices::default(), None, None));
    terminal.draw(|frame| crate::ui::draw(frame, &state))?;
    let regions = state.layout.get();
    let audio_fx = reduce(
        &mut state,
        left_click_action(regions.overlay_modal.x + 4, regions.overlay_modal.y + 3),
    );
    assert_eq!(audio_fx, Vec::new());
    assert!(matches!(state.overlay, Overlay::AudioPicker(_)));

    state.overlay = Overlay::CameraPicker(CameraPickerState::open(Vec::new(), None));
    terminal.draw(|frame| crate::ui::draw(frame, &state))?;
    let regions = state.layout.get();
    let cam_fx = reduce(
        &mut state,
        left_click_action(regions.overlay_modal.x + 4, regions.overlay_modal.y + 3),
    );
    assert_eq!(cam_fx, Vec::new());
    assert!(matches!(state.overlay, Overlay::CameraPicker(_)));
    Ok(())
}

#[test]
fn reduced_motion_disables_ticks_and_freezes_spinner_frame() {
    use kerm_meet_media::VoiceState;
    use kerm_meet_rt::{ConnectionState, MediaFlags, Participant};

    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.reduced_motion = true;
    state.spinner_frame = 4;

    state.launch.resolving_code = true;
    assert!(!state.needs_tick());
    state.launch.resolving_code = false;

    state.begin_room_join("standup-dev".to_owned());
    state.connection = ConnectionState::Connecting;
    assert!(!state.needs_tick());

    state.connection = ConnectionState::Connected;
    state.voice_state = VoiceState::Connecting;
    assert!(!state.needs_tick());

    state.voice_state = VoiceState::Connected { relayed: false };
    state.upsert_participant(Participant {
        endpoint_id: "remote1".to_owned(),
        nick: "Bob".to_owned(),
        media: MediaFlags {
            audio_muted: false,
            video_muted: false,
            raised_hand: false,
        },
        role: None,
        is_self: false,
    });
    assert!(state.active_video_source().is_some());
    assert!(!state.needs_tick());

    state.overlay = Overlay::Update(kerm_tui::UpdateModalState::checking());
    assert!(!state.needs_tick());

    let fx = reduce(&mut state, Action::Tick);
    assert_eq!(fx, Vec::new());
    assert_eq!(state.spinner_frame, 4);
}
