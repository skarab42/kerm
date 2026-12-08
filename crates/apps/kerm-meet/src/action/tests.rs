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
    state.reset_room();
    assert_ne!(state.session_generation, gen1);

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
fn voice_events_respect_session_generation_and_no_mic_guard() {
    use kerm_meet_media::{AudioDeviceStatus, AudioLevelSnapshot, VoiceEvent, VoiceState};

    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.room_focus = RoomFocus::Controls;
    state.session_generation = 4;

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
    state.session_generation = 4;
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
