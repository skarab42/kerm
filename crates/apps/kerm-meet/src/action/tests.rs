//! Unit tests for the `kerm-meet` TEA reducer (fencing, overlays, controls, and slash commands).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use kerm_meet_rt::{ConnectionState, MeetCommand, MeetEvent};
use kerm_tui::ThemePreset;

use super::{Action, Effect, reduce};
use crate::state::{AppState, Overlay, RoomFocus, Screen};

#[test]
fn stale_generation_meet_events_are_ignored() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.room_input = "standup-dev".to_owned();
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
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
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.open_theme_picker();
    assert!(matches!(state.overlay, Overlay::ThemePicker { .. }));

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
    );
    assert_eq!(state.theme_preset, ThemePreset::Tokyo);

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_preset, ThemePreset::Charm);
}

#[test]
fn room_controls_toggle_mic_and_hand() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;

    let e1 = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE)),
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
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;

    for ch in "/th".chars() {
        let _ = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE)),
        );
    }
    // `→` accepts inline ghost completion `/theme `
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE)),
    );
    assert_eq!(state.composer_text(), "/theme ");

    // `Tab` cycles theme preset arguments without losing focus
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
    );
    assert_eq!(state.room_focus, RoomFocus::Chat);
    assert_eq!(state.composer_text(), "/theme charm");

    // `Esc` dismisses the completion strip first, then clears the composer on second `Esc`
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
    );
    assert_eq!(
        state.completion_visibility,
        kerm_tui::CompletionVisibility::Dismissed
    );
    assert_eq!(state.composer_text(), "/theme charm");
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
    );
    assert_eq!(state.composer_text(), "");
}

#[test]
fn composer_history_recall_and_ctrl_t_in_room_work() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;

    for ch in "hello room".chars() {
        let _ = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE)),
        );
    }
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    assert_eq!(
        effects,
        vec![Effect::SendMeetCommand(MeetCommand::SendChat(
            "hello room".to_owned()
        ))]
    );

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)),
    );
    assert_eq!(state.composer_text(), "hello room");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL)),
    );
    assert!(matches!(state.overlay, Overlay::ThemePicker(_)));
}

#[test]
fn page_up_clamps_chat_scroll_offset_to_zero_when_unscrollable() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    let mut regions = state.layout.get();
    regions.chat_max_scroll = 0;
    state.layout.set(regions);

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE)),
    );
    assert_eq!(state.chat_scroll_offset, 0);
    assert_eq!(state.unread_below, 0);
}

#[test]
fn mouse_wheel_routes_to_help_overlay_without_scrolling_room_chat() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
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
        modifiers: KeyModifiers::NONE,
    };
    let _ = reduce(&mut state, Action::Mouse(wheel_down));

    assert_eq!(state.chat_scroll_offset, 0);
    assert_eq!(state.overlay, Overlay::Help { scroll: 3 });
}

#[test]
fn voice_events_respect_voice_generation_and_no_mic_guard() {
    use kerm_meet_media::{AudioDeviceStatus, AudioLevelSnapshot, VoiceEvent, VoiceState};

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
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
        Action::Key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE)),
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

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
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

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;

    let eff = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE)),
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
        Action::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
    );
    let applied = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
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

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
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
        [Effect::StartVoice { .. }]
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
    assert!(state.jingle_offer.is_some());

    let valid_term = send_meet(
        &mut state,
        MeetEvent::JingleTerminated {
            sid: "sid-active".to_owned(),
        },
    );
    assert_eq!(valid_term, vec![Effect::StopVoice]);
    assert_eq!(state.voice_state, VoiceState::Disconnected);
    assert!(state.jingle_offer.is_none());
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
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.room_input = "standup-dev".to_owned();
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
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
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.session_generation = 3;
    state.open_theme_picker();
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
    );
    assert_eq!(state.theme_preset, ThemePreset::Tokyo);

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
        Action::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_preset, ThemePreset::Charm);
}

#[test]
fn audio_devices_loaded_opens_picker_on_matching_room_session() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;
    state.session_generation = 5;

    for ch in "/audio".chars() {
        let _ = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE)),
        );
    }
    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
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

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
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
    assert_eq!(state.active_video_endpoint().as_deref(), Some("ep-bob"));

    let pin_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE)),
    );
    assert_eq!(state.pinned_video_endpoint.as_deref(), Some("ep-bob"));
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
        Action::Key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::NONE)),
    );
    assert!(!state.video_enabled);
    assert_eq!(state.active_video_endpoint(), None);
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
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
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
    state.pinned_video_endpoint = Some("ep-bob".to_owned());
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
    assert_eq!(state.pinned_video_endpoint, None);
    assert_eq!(state.active_video_endpoint(), None);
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
    assert_eq!(state.active_video_endpoint(), None);
}

#[test]
fn local_camera_toggle_slash_cam_and_preview_lifecycle() {
    use kerm_meet_media::{DecodedVideoFrame, VoiceCommand, VoiceEvent};

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    state.voice_generation = 4;

    let on_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE)),
    );
    assert!(!state.local_media.video_muted);
    assert_eq!(
        state.active_video_endpoint().as_deref(),
        Some(crate::state::LOCAL_PREVIEW_ENDPOINT)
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

    state.pinned_video_endpoint = Some(crate::state::LOCAL_PREVIEW_ENDPOINT.to_owned());
    assert_eq!(
        state.desired_video_constraints().on_stage_endpoints.len(),
        0
    );

    state.room_focus = RoomFocus::Chat;
    state.replace_composer_text("/cam off");
    let off_fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    assert!(state.local_media.video_muted && state.local_video_frame.is_none());
    assert_eq!(state.pinned_video_endpoint, None);
    assert_eq!(off_fx.len(), 2);
}

#[test]
fn unavailable_camera_reverts_mute_and_blocks_re_enabling() {
    use kerm_meet_media::{CameraDeviceStatus, VoiceEvent};

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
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
        Action::Key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE)),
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

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    state.session_generation = 7;
    let key = |code| Action::Key(KeyEvent::new(code, KeyModifiers::NONE));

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
    assert_eq!(reduce(&mut state, key(KeyCode::Esc)), Vec::new());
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

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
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
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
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
        Action::Key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE)),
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
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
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
        Action::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
    );
    assert_eq!(state.theme_preset, ThemePreset::Tokyo);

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
        Action::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.theme_preset, ThemePreset::Charm);
}

#[test]
fn empty_camera_picker_enter_preserves_preference_and_status() {
    use kerm_meet_media::CameraDeviceStatus;

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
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
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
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

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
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
    assert_eq!(state.active_video_endpoint(), None);
    assert!(!state.needs_tick());
}

#[test]
fn voice_disconnected_clears_local_video_and_stops_preview_ticks() {
    use kerm_meet_media::{CameraDeviceStatus, DecodedVideoFrame, VoiceEvent, VoiceState};

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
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
    assert_eq!(state.active_video_endpoint(), None);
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

    let _ = send_voice(&mut state, 2, VoiceEvent::VideoFrame(frame("ep-bob")));
    let _ = send_voice(&mut state, 2, VoiceEvent::VideoFrame(frame("ep-carol")));
    let _ = send_voice(&mut state, 2, VoiceEvent::LocalVideoFrame(frame("")));
    state.dominant_speaker = Some("ep-bob".to_owned());
    let bob_seq = state.active_video_frame_seq();
    assert_eq!(state.active_video_endpoint().as_deref(), Some("ep-bob"));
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
    state.pinned_video_endpoint = Some("ep-carol".to_owned());
    let carol_seq = state.active_video_frame_seq();
    assert_eq!(state.active_video_endpoint().as_deref(), Some("ep-carol"));
    assert_ne!(carol_seq, 0);
    assert_ne!(carol_seq, bob_seq_next);

    // Pinning local preview switches again and ignores remote speaker frames.
    state.pinned_video_endpoint = Some(crate::state::LOCAL_PREVIEW_ENDPOINT.to_owned());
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
        state.video_stage_endpoints(),
        vec![crate::state::LOCAL_PREVIEW_ENDPOINT.to_owned()]
    );
    assert_eq!(
        state.active_video_endpoint().as_deref(),
        Some(crate::state::LOCAL_PREVIEW_ENDPOINT)
    );
}

#[test]
fn pinning_local_preview_while_remote_video_paused_does_not_resume_remote_video() {
    use crossterm::event::MouseButton;
    use kerm_meet_media::{VideoConstraints, VoiceCommand, VoiceState};
    use kerm_meet_rt::{MediaFlags, Participant};
    use ratatui::layout::Rect;

    let mut state = sample_video_room_state();
    state.voice_state = VoiceState::Connected { relayed: false };
    state.local_media.video_muted = false;
    state.video_enabled = false;
    state.upsert_participant(Participant {
        endpoint_id: "me".to_owned(),
        nick: "Alice".to_owned(),
        media: MediaFlags {
            audio_muted: true,
            video_muted: false,
            raised_hand: false,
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
            modifiers: KeyModifiers::NONE,
        })
    };

    // Row 0 is self (sorted first): pinning local preview keeps remote video paused.
    let pin_local_fx = reduce(&mut state, click_row(0));
    assert_eq!(
        state.pinned_video_endpoint.as_deref(),
        Some(crate::state::LOCAL_PREVIEW_ENDPOINT)
    );
    assert!(!state.video_enabled);
    assert_eq!(pin_local_fx, Vec::new());

    // Clicking self again unpins without resuming remote video.
    let unpin_local_fx = reduce(&mut state, click_row(0));
    assert_eq!(state.pinned_video_endpoint, None);
    assert!(!state.video_enabled);
    assert_eq!(unpin_local_fx, Vec::new());

    // Row 1 is remote Bob: pinning a remote speaker explicitly resumes remote video reception.
    let pin_remote_fx = reduce(&mut state, click_row(1));
    assert_eq!(state.pinned_video_endpoint.as_deref(), Some("ep-bob"));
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
    use crossterm::event::MouseButton;
    use kerm_meet_media::{VideoConstraints, VoiceCommand};
    use kerm_meet_rt::{MediaFlags, Participant};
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
            modifiers: KeyModifiers::NONE,
        })
    };

    // Clicking self while local camera is muted is a no-op for pinning.
    let muted_fx = reduce(&mut state, click_self());
    assert_eq!(state.room_focus, RoomFocus::Controls);
    assert_eq!(state.pinned_video_endpoint, None);
    assert_eq!(muted_fx, Vec::new());

    // Once unmuted, clicking self toggles pin on LOCAL_PREVIEW_ENDPOINT.
    let expected_fx = vec![Effect::SendVoiceCommand(VoiceCommand::SetVideoConstraints(
        VideoConstraints::active(180, None),
    ))];
    state.local_media.video_muted = false;
    let pin_fx = reduce(&mut state, click_self());
    assert_eq!(
        state.pinned_video_endpoint.as_deref(),
        Some(crate::state::LOCAL_PREVIEW_ENDPOINT)
    );
    assert_eq!(pin_fx, expected_fx);

    let unpin_fx = reduce(&mut state, click_self());
    assert_eq!(state.pinned_video_endpoint, None);
    assert_eq!(unpin_fx, expected_fx);
}

#[test]
fn room_composer_alt_and_ctrl_backspace_delete_previous_word() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Chat;
    state.composer.insert_str("hello meet world");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT)),
    );
    assert_eq!(state.composer_text(), "hello meet ");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::CONTROL)),
    );
    assert_eq!(state.composer_text(), "hello ");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)),
    );
    assert_eq!(state.composer_text(), "hello");
}

#[test]
fn lobby_input_alt_and_ctrl_backspace_delete_previous_word() {
    let mut state = AppState::new(ThemePreset::Charm, "Alice Smith".to_owned(), Vec::new());
    state.screen = Screen::Lobby;
    state.lobby_field = crate::state::LobbyField::Nick;

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT)),
    );
    assert_eq!(state.nick_input, "Alice ");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::CONTROL)),
    );
    assert_eq!(state.nick_input, "");
}

#[test]
fn lobby_input_handles_alt_del_and_rejects_alt_or_control_chars() {
    let mut state = AppState::new(
        ThemePreset::Charm,
        "Alice Marie Smith".to_owned(),
        Vec::new(),
    );
    state.screen = Screen::Lobby;
    state.lobby_field = crate::state::LobbyField::Nick;

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('\x7f'), KeyModifiers::ALT)),
    );
    assert_eq!(state.nick_input, "Alice Marie ");

    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT)),
    );
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('\x01'), KeyModifiers::NONE)),
    );
    assert_eq!(state.nick_input, "Alice Marie ");
}
