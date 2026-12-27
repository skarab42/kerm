//! Top-level Ratatui rendering for `kerm-meet`.

mod device_pickers;
mod help;
mod lobby;
mod overlays;
mod room;
mod room_footer;
mod room_header;
mod room_sidebar;
mod room_video;

use kerm_tui::{MIN_TERMINAL_HEIGHT, MIN_TERMINAL_WIDTH, render_too_small};
use ratatui::Frame;
use rust_i18n::t;

use crate::state::{AppState, LayoutRegions, Screen};

/// Renders the entire `kerm-meet` TUI frame from [`AppState`].
pub(crate) fn draw(frame: &mut Frame<'_>, state: &AppState) {
    state.layout.set(LayoutRegions::default());
    let area = frame.area();
    if area.width < MIN_TERMINAL_WIDTH || area.height < MIN_TERMINAL_HEIGHT {
        let title = t!("app.too_small_title").into_owned();
        let hint = t!(
            "app.too_small_hint",
            min_w = MIN_TERMINAL_WIDTH,
            min_h = MIN_TERMINAL_HEIGHT,
            width = area.width,
            height = area.height,
        )
        .into_owned();
        render_too_small(frame, area, &title, &hint, &state.theme);
        return;
    }

    match state.screen {
        Screen::Lobby => lobby::render(frame, area, state),
        Screen::Room => room::render(frame, area, state),
    }

    overlays::render(frame, area, state);
}

#[cfg(test)]
mod tests {
    use kerm_meet_rt::{ConnectionState, MediaFlags, Participant, RoomMessage};
    use kerm_tui::ThemePreset;
    use ratatui::{Terminal, backend::TestBackend};

    use super::draw;
    use crate::state::{AppState, Overlay, Screen};

    fn render_to_string(state: &AppState, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap_or_else(|_| unreachable!());
        let _ = terminal.draw(|f| draw(f, state));
        let buf = terminal.backend().buffer();
        (0..height)
            .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn renders_lobby_room_modals_resize_guard_and_sanitizes_remote_text() {
        let mut state = AppState::new(
            ThemePreset::Kerm,
            "Alice".to_owned(),
            vec!["standup-dev".to_owned()],
        );
        let small = render_to_string(&state, 40, 10);
        assert!(small.contains("60×16"));

        let lobby = render_to_string(&state, 80, 24);
        assert!(lobby.contains("kerm-meet"));
        assert!(lobby.contains("standup-dev"));
        assert!(lobby.contains("↵ "));

        state.screen = Screen::Room;
        state.active_room = Some("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;
        state.upsert_participant(Participant {
            endpoint_id: "me1234".to_owned(),
            nick: "\x1b[31mAlice\x1b[0m".to_owned(),
            media: MediaFlags {
                audio_muted: false,
                video_muted: false,
                raised_hand: true,
            },
            role: Some("moderator".to_owned()),
            is_self: true,
        });
        state.push_message(RoomMessage {
            sender_id: "me1234".to_owned(),
            sender_nick: "\x1b[31mAlice\x1b[0m".to_owned(),
            body: "\x1b[1mHello live room!\x1b[0m".to_owned(),
            timestamp_ms: 1_765_026_000_000,
            is_self: true,
        });

        let room = render_to_string(&state, 80, 24);
        assert!(room.contains("standup-dev"));
        assert!(room.contains("Alice"));
        assert!(room.contains("Hello live room!"));
        assert!(!room.contains('\x1b'));

        state.open_theme_picker();
        let theme_modal = render_to_string(&state, 80, 24);
        assert!(theme_modal.contains("kerm"));
        assert!(theme_modal.contains("kerm-light"));

        state.overlay = Overlay::Help { scroll: 0 };
        let help_modal = render_to_string(&state, 80, 24);
        assert!(help_modal.contains("/theme"));

        // Slash completion strip + inline ghost text render cleanly in the composer slot
        state.overlay = Overlay::None;
        state.room_focus = crate::state::RoomFocus::Chat;
        state.replace_composer_text("/th");
        let with_completion = render_to_string(&state, 80, 24);
        assert!(with_completion.contains("  Tab "));
        assert!(with_completion.contains("/theme"));
    }

    #[test]
    fn renders_theme_picker_with_polarity_tags_and_16_char_names() {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.open_theme_picker();
        let default_modal = render_to_string(&state, 80, 24);
        assert!(default_modal.contains("(dark)"));
        assert!(default_modal.contains("(light)"));

        state.overlay = Overlay::ThemePicker(kerm_tui::ThemePickerState::open(
            "catppuccin-mocha",
            &state.theme_registry,
        ));
        let catppuccin_modal = render_to_string(&state, 80, 24);
        assert!(catppuccin_modal.contains("catppuccin-mocha"));
        assert!(catppuccin_modal.contains("catppuccin-latte"));
    }

    #[test]
    fn vertical_divider_stays_ambient_and_only_active_horizontal_rule_highlights() {
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.screen = Screen::Room;
        state.active_room = Some("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;

        let base_bg = state.theme.surface_base.unwrap_or_else(|| unreachable!());
        let panel_bg = state.theme.surface_panel.unwrap_or_else(|| unreachable!());
        let input_bg = state.theme.surface_input.unwrap_or_else(|| unreachable!());

        for focus in [
            crate::state::RoomFocus::Controls,
            crate::state::RoomFocus::Chat,
        ] {
            state.room_focus = focus;
            let buf = draw_buffer(&state, 80, 24);
            assert_eq!(buf[(27, 0)].bg, panel_bg);
            assert_eq!(buf[(28, 0)].bg, input_bg);
            for y in 1..19 {
                assert_eq!(buf[(27, y)].bg, panel_bg);
                assert_eq!((buf[(28, y)].symbol(), buf[(28, y)].bg), (" ", base_bg));
            }
            let expected = if focus == crate::state::RoomFocus::Controls {
                "┃"
            } else {
                " "
            };
            assert_eq!(buf[(0, 0)].symbol(), expected);
            assert_ne!(buf[(1, 1)].symbol(), "━");
            assert_eq!(
                buf[(28, state.layout.get().composer.y.saturating_sub(1))].symbol(),
                " "
            );
        }

        // Transparent fallback keeps the ambient thin `│` vertical divider and `─` header rules.
        state.theme.surface_base = None;
        state.theme.surface_panel = None;
        state.theme.surface_input = None;
        for focus in [
            crate::state::RoomFocus::Controls,
            crate::state::RoomFocus::Chat,
        ] {
            state.room_focus = focus;
            let buf = draw_buffer(&state, 80, 24);
            for y in 0..19 {
                assert_eq!(
                    (buf[(28, y)].symbol(), buf[(28, y)].fg),
                    ("│", state.theme.divider)
                );
            }
            assert_eq!(buf[(29, 1)].symbol(), "─");
        }
    }

    #[test]
    fn room_chat_wraps_long_messages_and_keeps_newest_tail_visible() {
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.screen = Screen::Room;
        state.active_room = Some("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;
        for idx in 0..8 {
            state.push_message(RoomMessage {
                sender_id: format!("peer{idx}"),
                sender_nick: format!("Peer{idx}"),
                body: format!(
                    "Message {idx}: {}",
                    "wrapping-word ".repeat(14) + &format!("TAIL_MARKER_{idx}")
                ),
                timestamp_ms: 1_765_026_000_000 + i64::from(idx) * 1_000,
                is_self: false,
            });
        }

        let rendered = render_to_string(&state, 80, 24);
        assert!(rendered.contains("TAIL_MARKER_7"));
        assert!(state.layout.get().chat_max_scroll > 0);
    }

    #[test]
    fn oversized_chat_scroll_offset_renders_clamped_without_mutating_state() {
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.screen = Screen::Room;
        state.active_room = Some("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;

        // Empty room with stale scroll offset: badge stays hidden and state is untouched.
        state.chat_scroll_offset = 10;
        state.unread_below = 1;
        let empty = render_to_string(&state, 80, 24);
        assert_eq!((state.chat_scroll_offset, state.unread_below), (10, 1));
        assert_eq!(state.layout.get().chat_max_scroll, 0);
        assert!(!empty.contains('↓'));

        // Unscrollable single message: effective scroll clamps to 0, hiding badge without mutation.
        state.push_message(RoomMessage {
            sender_id: "peer0".to_owned(),
            sender_nick: "Peer0".to_owned(),
            body: "SHORT_MSG_0".to_owned(),
            timestamp_ms: 1_765_026_000_000,
            is_self: false,
        });
        state.chat_scroll_offset = 50;
        state.unread_below = 3;
        let short = render_to_string(&state, 80, 24);
        assert!(short.contains("SHORT_MSG_0"));
        assert_eq!((state.chat_scroll_offset, state.unread_below), (50, 3));
        assert_eq!(state.layout.get().chat_max_scroll, 0);
        assert!(!short.contains('↓'));

        // Overflowing messages with oversized scroll offset: clamps locally to top & keeps badge.
        for idx in 1..10 {
            state.push_message(RoomMessage {
                sender_id: format!("peer{idx}"),
                sender_nick: format!("Peer{idx}"),
                body: format!("Message {idx}: {}", "wrapping-word ".repeat(12)),
                timestamp_ms: 1_765_026_000_000 + i64::from(idx) * 1_000,
                is_self: false,
            });
        }
        state.chat_scroll_offset = 999;
        state.unread_below = 2;
        let scrolled = render_to_string(&state, 80, 24);
        assert_eq!((state.chat_scroll_offset, state.unread_below), (999, 2));
        let max_scroll = state.layout.get().chat_max_scroll;
        assert!(max_scroll > 0 && max_scroll < 999);
        assert!(scrolled.contains("SHORT_MSG_0"));
        assert!(scrolled.contains("↓ 2"));
    }

    #[test]
    fn lobby_recent_rooms_scrolls_to_keep_selected_item_visible() {
        let rooms = (1..=8).map(|i| format!("room-entry-{i}")).collect();
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), rooms);
        state.lobby_field = crate::state::LobbyField::Recent;
        state.recent_selected = 6;

        let rendered = render_to_string(&state, 80, 24);
        assert!(rendered.contains("room-entry-7"));
        assert!(state.layout.get().lobby_recent_offset > 0);
    }

    #[test]
    fn renders_vu_meters_and_voice_status_at_80x24() {
        use kerm_meet_media::{AudioDeviceStatus, VoiceState};
        use kerm_meet_rt::{ConnectionState, MediaFlags, Participant};

        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.screen = Screen::Room;
        state.active_room = Some("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;
        state.voice_state = VoiceState::Connected { relayed: true };
        state.local_media.audio_muted = false;
        state.audio_status = Some(AudioDeviceStatus::Ready {
            input_name: "USB Mic".to_owned(),
            output_name: "Headphones".to_owned(),
        });
        state.audio_levels.local_level = 0.85;
        state
            .audio_levels
            .remote_levels
            .insert("peer1".to_owned(), 0.55);
        let live_media = MediaFlags {
            audio_muted: false,
            video_muted: true,
            raised_hand: false,
        };
        state.upsert_participant(Participant {
            endpoint_id: "me".to_owned(),
            nick: "Alice".to_owned(),
            media: live_media,
            role: None,
            is_self: true,
        });
        state.upsert_participant(Participant {
            endpoint_id: "peer1".to_owned(),
            nick: "Bob".to_owned(),
            media: live_media,
            role: None,
            is_self: false,
        });

        state.dominant_speaker = Some("peer1".to_owned());
        let rendered = render_to_string(&state, 80, 24);
        assert!(rendered.contains("TURN"));
        assert!(rendered.contains("▁▃▅▇"));
        assert!(rendered.contains("▁▃▅·"));
        assert!(rendered.contains("★ Bob"));
    }

    #[test]
    fn disconnected_room_shows_local_media_off_without_changing_mute_preferences() {
        use kerm_meet_media::{AudioDeviceStatus, CameraDeviceStatus, VoiceState};

        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.begin_room_join("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;
        state.voice_state = VoiceState::Connected { relayed: false };
        state.local_media.audio_muted = false;
        state.local_media.video_muted = false;
        state.audio_status = Some(AudioDeviceStatus::Ready {
            input_name: "USB Mic".to_owned(),
            output_name: "Headphones".to_owned(),
        });
        state.camera_status = CameraDeviceStatus::Active {
            name: "USB Cam".to_owned(),
        };
        state.upsert_participant(Participant {
            endpoint_id: "me".to_owned(),
            nick: "Alice".to_owned(),
            media: state.local_media,
            role: None,
            is_self: true,
        });
        let connected = render_to_string(&state, 80, 24);
        assert!(connected.contains("Mic on") && connected.contains("Cam on"));
        assert!(
            connected.contains("● Alice") && connected.contains(" V "),
            "{connected}"
        );

        state.connection = ConnectionState::Disconnected;
        let disconnected = render_to_string(&state, 80, 24);
        assert!(disconnected.contains("Disconnected"), "{disconnected}");
        assert!(
            disconnected.contains("○ Alice") && !disconnected.contains(" V "),
            "{disconnected}"
        );
        assert!(!state.local_media.audio_muted && !state.local_media.video_muted);
    }

    #[test]
    fn solo_active_camera_shows_cam_on_and_video_badge_until_disconnected() {
        use kerm_meet_media::{CameraDeviceStatus, VoiceState};

        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.begin_room_join("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;
        state.voice_state = VoiceState::Idle;
        state.local_media.video_muted = false;
        state.camera_status = CameraDeviceStatus::Active {
            name: "USB Cam".to_owned(),
        };
        state.upsert_participant(Participant {
            endpoint_id: "me".to_owned(),
            nick: "Alice".to_owned(),
            media: state.local_media,
            role: None,
            is_self: true,
        });
        assert!(!state.effective_local_media().video_muted);
        let solo = render_to_string(&state, 80, 24);
        assert!(solo.contains("Cam on") && solo.contains(" V "), "{solo}");

        state.connection = ConnectionState::Disconnected;
        assert!(state.effective_local_media().video_muted);
        let disconnected = render_to_string(&state, 80, 24);
        assert!(
            disconnected.contains("Disconnected") && !disconnected.contains(" V "),
            "{disconnected}"
        );
    }

    #[test]
    fn renders_audio_picker_modal_at_80x24() {
        use kerm_meet_media::{AudioDeviceInfo, AudioDevices};

        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.screen = Screen::Room;
        let dev = |name: &str| AudioDeviceInfo {
            name: name.to_owned(),
            is_default: true,
        };
        state.overlay = Overlay::AudioPicker(crate::state::AudioPickerState::open(
            AudioDevices {
                inputs: vec![dev("USB Mic")],
                outputs: vec![dev("Headphones")],
            },
            None,
            None,
        ));
        let modal = render_to_string(&state, 80, 24);
        assert!(modal.contains("USB Mic"));
        assert!(modal.contains("Headphones"));
    }

    #[test]
    fn audio_picker_scrolls_to_keep_selected_device_visible() {
        use kerm_meet_media::{AudioDeviceInfo, AudioDevices};

        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.screen = Screen::Room;
        let inputs = (1..=8)
            .map(|i| AudioDeviceInfo {
                name: format!("Device {i}"),
                is_default: i == 1,
            })
            .collect();
        let mut picker = crate::state::AudioPickerState::open(
            AudioDevices {
                inputs,
                outputs: Vec::new(),
            },
            None,
            None,
        );
        picker.input_selected = 7;
        state.overlay = Overlay::AudioPicker(picker);

        let modal = render_to_string(&state, 80, 24);
        assert!(modal.contains("Device 8"));
        assert!(!modal.contains("Device 1"));
    }

    fn connected_halfblocks_room_state() -> AppState {
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
        state.screen = Screen::Room;
        state.active_room = Some("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;
        state
    }

    #[test]
    fn renders_halfblocks_video_stage_waiting_and_collapsed_at_80x24_and_120x36() {
        use kerm_meet_rt::{MediaFlags, Participant};
        use kerm_tui::RgbaFrame;

        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = connected_halfblocks_room_state();
        state.upsert_participant(Participant {
            endpoint_id: "ep-bob".to_owned(),
            nick: "\x1b[31mBob\x1b[0m".to_owned(),
            media: MediaFlags {
                audio_muted: false,
                video_muted: false,
                raised_hand: false,
            },
            role: None,
            is_self: false,
        });

        // Waiting for keyframe state at 80x24
        let waiting = render_to_string(&state, 80, 24);
        assert!(waiting.contains("Bob"));
        assert!(waiting.contains("· Auto"));
        assert!(!waiting.contains("[Auto]"));
        assert!(!waiting.contains('\x1b'));
        assert!(state.layout.get().video_stage_area.height > 0);

        // Live Halfblocks video frame at 120x36 with pinned badge
        state.pinned_video_source =
            Some(crate::state::VideoStageSource::Remote("ep-bob".to_owned()));
        state.set_remote_video_frame(
            "ep-bob".to_owned(),
            RgbaFrame {
                width: 16,
                height: 16,
                rgba: [80, 180, 240, 255].repeat(16 * 16),
            },
        );
        let live = render_to_string(&state, 120, 36);
        assert!(live.contains('▀'));
        assert!(live.contains("16×16 · Halfblocks"));
        assert!(live.contains("PIN"));
        assert!(!live.contains("[PIN]"));
        assert!(live.contains("· Pinned"));
        assert!(!live.contains("[Pinned]"));

        // Minimum terminal size (60x16) preserves chat stream rows instead of crushing chat to 0;
        // in NO_COLOR / transparent 5-row footer mode, video collapses cleanly to 0 height.
        let _narrow = render_to_string(&state, 60, 16);
        assert!(state.layout.get().chat_area.height >= 4);
        state.theme = kerm_tui::Theme::monochrome();
        let _narrow_mono = render_to_string(&state, 60, 16);
        assert!(state.layout.get().chat_area.height >= 4);
        assert_eq!(state.layout.get().video_stage_area.height, 0);
        state.theme = kerm_tui::Theme::from_preset(ThemePreset::Kerm);

        // Disabled video collapses stage cleanly
        state.video_enabled = false;
        let collapsed = render_to_string(&state, 80, 24);
        assert!(!collapsed.contains('▀'));
        assert_eq!(state.layout.get().video_stage_area.height, 0);
    }

    #[test]
    fn renders_local_webcam_preview_at_80x24_and_120x36() {
        use kerm_tui::RgbaFrame;

        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = connected_halfblocks_room_state();
        state.local_media.video_muted = false;
        state.upsert_participant(self_video_participant());

        let starting = render_to_string(&state, 80, 24);
        assert!(starting.contains("Alice"));
        assert!(state.layout.get().video_stage_area.height > 0);

        state.set_local_video_frame(RgbaFrame {
            width: 32,
            height: 18,
            rgba: [40, 200, 120, 255].repeat(32 * 18),
        });
        let preview = render_to_string(&state, 120, 36);
        assert!(preview.contains('▀'));
        assert!(preview.contains("32×18 · Halfblocks"));
        assert!(preview.contains("· Preview"));
        assert!(!preview.contains("[Preview]"));
    }

    #[test]
    fn renders_camera_picker_modal_at_80x24_and_120x36() {
        use kerm_meet_media::CameraDeviceInfo;

        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.screen = Screen::Room;
        state.overlay = Overlay::CameraPicker(crate::state::CameraPickerState::open(
            vec![
                CameraDeviceInfo {
                    name: "Integrated Cam".to_owned(),
                    is_default: true,
                },
                CameraDeviceInfo {
                    name: "\x1b[31mUSB HD Cam\x1b[0m".to_owned(),
                    is_default: false,
                },
            ],
            None,
        ));
        let rendered_small = render_to_string(&state, 80, 24);
        assert!(rendered_small.contains("Integrated Cam"));
        assert!(rendered_small.contains("USB HD Cam"));
        assert!(!rendered_small.contains('\x1b'));

        let rendered_large = render_to_string(&state, 120, 36);
        assert!(rendered_large.contains("WEBCAM"));
    }

    #[test]
    fn footer_reflects_listen_only_and_unavailable_audio_status() {
        use kerm_meet_media::{AudioDeviceStatus, VoiceState};

        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.begin_room_join("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;
        state.voice_state = VoiceState::Connected { relayed: false };
        state.audio_status = Some(AudioDeviceStatus::ListenOnly {
            output_name: "Headphones".to_owned(),
            reason: "mic unplugged".to_owned(),
        });

        let listen_only = render_to_string(&state, 80, 24);
        assert!(
            listen_only.contains("Listen-only") && !listen_only.contains("Mic on"),
            "{listen_only}"
        );

        state.audio_status = Some(AudioDeviceStatus::Unavailable {
            reason: "speakers disconnected".to_owned(),
        });
        let unavailable = render_to_string(&state, 80, 24);
        assert!(
            unavailable.contains("No audio") && !unavailable.contains("Mic on"),
            "{unavailable}"
        );

        state.connection = ConnectionState::Disconnected;
        let disconnected = render_to_string(&state, 80, 24);
        assert!(
            disconnected.contains("Disconnected")
                && !disconnected.contains("No audio")
                && !disconnected.contains("Listen-only"),
            "{disconnected}"
        );
    }

    fn chat_viewport_rows(state: &AppState, width: u16, height: u16) -> Vec<String> {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap_or_else(|_| unreachable!());
        let _ = terminal.draw(|f| draw(f, state));
        let buf = terminal.backend().buffer();
        let chat = state.layout.get().chat_area;
        (chat.y..chat.y.saturating_add(chat.height))
            .map(|y| {
                (chat.x..chat.x.saturating_add(chat.width))
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    fn room_with_wrapped_messages(count: usize) -> AppState {
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.screen = Screen::Room;
        state.active_room = Some("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;
        state.session_generation = 1;
        for idx in 0..count {
            state.push_message(make_wrapped_message(idx, "MSG"));
        }
        state
    }

    fn make_wrapped_message(idx: usize, tag: &str) -> RoomMessage {
        let idx_i64 = i64::try_from(idx).unwrap_or(i64::MAX);
        RoomMessage {
            sender_id: format!("peer{idx}"),
            sender_nick: format!("Peer{idx}"),
            body: format!(
                "{tag}_{idx:02} {}TAIL_{idx:02}",
                "wrapping-segment ".repeat(8)
            ),
            timestamp_ms: 1_765_026_000_000 + idx_i64 * 1_000,
            is_self: false,
        }
    }

    #[test]
    fn scrolled_up_chat_viewport_stays_anchored_when_wrapped_messages_arrive() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        use kerm_meet_rt::MeetEvent;

        use crate::action::{Action, reduce};

        let mut state = room_with_wrapped_messages(12);

        // Initial render at bottom establishes layout & max_scroll.
        let _ = chat_viewport_rows(&state, 80, 24);
        assert!(state.layout.get().chat_max_scroll > 10);

        // Page up twice (10 lines) and capture the top visible line.
        for _ in 0..2 {
            let _ = reduce(
                &mut state,
                Action::Key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE)),
            );
        }
        assert!(state.chat_scroll_offset > 0);
        let before_rows = chat_viewport_rows(&state, 80, 24);
        let anchored_top = before_rows[0].clone();

        // Append multiple wrapped incoming messages while scrolled up.
        for idx in 12..15 {
            let _ = reduce(
                &mut state,
                Action::Meet {
                    generation: 1,
                    event: MeetEvent::MessageReceived(make_wrapped_message(idx, "NEW")),
                },
            );
        }

        let after_rows = chat_viewport_rows(&state, 80, 24);
        assert_eq!(
            after_rows[0], anchored_top,
            "viewport top line shifted when new wrapped messages arrived"
        );
        assert_eq!(state.unread_below, 3);

        // Jumping to bottom via End clears unread badge and resumes bottom-follow.
        let _ = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE)),
        );
        assert_eq!((state.chat_scroll_offset, state.unread_below), (0, 0));

        let _ = reduce(
            &mut state,
            Action::Meet {
                generation: 1,
                event: MeetEvent::MessageReceived(make_wrapped_message(15, "LATEST")),
            },
        );
        let bottom_rows = chat_viewport_rows(&state, 80, 24).join("\n");
        assert!(bottom_rows.contains("TAIL_15"));
        assert_eq!(state.unread_below, 0);
    }

    #[test]
    fn retention_eviction_while_scrolled_up_preserves_anchor_and_clamps_when_evicted() {
        let mut state = room_with_wrapped_messages(10);
        let _ = chat_viewport_rows(&state, 80, 24);

        // Scroll up to anchor on a middle message, then push messages with cap = 10
        // so the oldest entries (0, 1) are evicted while the anchored message remains.
        state.scroll_chat_up(12);
        let anchored_top = chat_viewport_rows(&state, 80, 24)[0].clone();

        for idx in 10..12 {
            state.push_message_with_cap(make_wrapped_message(idx, "CAP"), 10);
        }
        assert_eq!(state.messages.len(), 10);
        assert_eq!(state.first_message_seq, 2);

        let after_evict_top = chat_viewport_rows(&state, 80, 24)[0].clone();
        assert_eq!(after_evict_top, anchored_top);

        // Evict past the anchored message itself: viewport clamps cleanly to the new top.
        for idx in 12..25 {
            state.push_message_with_cap(make_wrapped_message(idx, "CAP"), 10);
        }
        assert_eq!(state.messages.len(), 10);
        assert_eq!(state.first_message_seq, 15);
        let clamped_rows = chat_viewport_rows(&state, 80, 24);
        assert!(
            clamped_rows[0].contains("Peer15"),
            "expected clamped top to show oldest retained message Peer15, got: {}",
            clamped_rows[0]
        );
    }

    #[test]
    fn video_only_redraws_reuse_cached_transcript_layout_without_rebuilding() {
        use kerm_tui::{GraphicsProtocol, RgbaFrame};

        let mut state = room_with_wrapped_messages(15);
        state.graphics_protocol = GraphicsProtocol::Halfblocks;
        state.local_media.video_muted = false;
        state.upsert_participant(self_video_participant());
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

        let _ = render_to_string(&state, 120, 36);
        assert_eq!(state.transcript_cache.borrow().rebuilds, 1);

        // 10 consecutive video-only redraws (remote + local frames) must perform zero rebuilds.
        for frame_idx in 0_u8..10 {
            let color = frame_idx.saturating_mul(20);
            state.set_remote_video_frame(
                "ep-bob".to_owned(),
                RgbaFrame {
                    width: 8,
                    height: 8,
                    rgba: [color, 120, 200, 255].repeat(8 * 8),
                },
            );
            state.set_local_video_frame(RgbaFrame {
                width: 8,
                height: 8,
                rgba: [40, color, 160, 255].repeat(8 * 8),
            });
            let _ = render_to_string(&state, 120, 36);
        }
        assert_eq!(state.transcript_cache.borrow().rebuilds, 1);
    }

    #[test]
    fn transcript_cache_invalidates_on_new_message_theme_change_and_width_resize() {
        let mut state = room_with_wrapped_messages(8);

        let _ = render_to_string(&state, 80, 24);
        assert_eq!(state.transcript_cache.borrow().rebuilds, 1);

        // Identical redraw reuses the cache.
        let _ = render_to_string(&state, 80, 24);
        assert_eq!(state.transcript_cache.borrow().rebuilds, 1);

        // New message invalidates cache.
        state.push_message(make_wrapped_message(8, "NEW"));
        let _ = render_to_string(&state, 80, 24);
        assert_eq!(state.transcript_cache.borrow().rebuilds, 2);

        // Theme change invalidates cache.
        state.apply_theme_name("tokyo-night");
        let _ = render_to_string(&state, 80, 24);
        assert_eq!(state.transcript_cache.borrow().rebuilds, 3);

        // Width resize invalidates cache (while staying anchored if scrolled up).
        state.scroll_chat_up(4);
        let _ = render_to_string(&state, 80, 24);
        assert_eq!(state.transcript_cache.borrow().rebuilds, 3);

        let _ = render_to_string(&state, 100, 24);
        assert_eq!(state.transcript_cache.borrow().rebuilds, 4);
    }

    fn room_with_participants(count: usize) -> AppState {
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.screen = Screen::Room;
        state.room_focus = crate::state::RoomFocus::Controls;
        state.active_room = Some("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;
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
        for idx in 1..count {
            state.upsert_participant(Participant {
                endpoint_id: format!("peer-{idx:02}"),
                nick: format!("Peer{idx:02}"),
                media: MediaFlags {
                    audio_muted: false,
                    video_muted: false,
                    raised_hand: false,
                },
                role: None,
                is_self: false,
            });
        }
        state
    }

    #[test]
    fn sidebar_keyboard_scroll_reveals_25th_attendee_with_scroll_cues() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

        use crate::action::{Action, reduce};

        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = room_with_participants(25);
        for idx in 0..12 {
            state.push_message(make_wrapped_message(idx, "CHAT"));
        }
        let key = |code| Action::Key(KeyEvent::new(code, KeyModifiers::NONE));

        let initial = render_to_string(&state, 80, 24);
        assert!(initial.contains("Alice") && !initial.contains("Peer24"));
        assert!(initial.contains("PARTICIPANTS (25) ↓"));

        let _ = reduce(&mut state, key(KeyCode::Char('j')));
        assert!(render_to_string(&state, 80, 24).contains("PARTICIPANTS (25) ↑↓"));

        for _ in 0..24 {
            let _ = reduce(&mut state, key(KeyCode::Down));
        }
        let bottom = render_to_string(&state, 80, 24);
        assert!(bottom.contains("Peer24") && bottom.contains("PARTICIPANTS (25) ↑"));
        assert!(!bottom.contains("PARTICIPANTS (25) ↑↓"));

        let before_up = state.participants_scroll;
        let _ = reduce(&mut state, key(KeyCode::Char('k')));
        let _ = reduce(&mut state, key(KeyCode::Up));
        assert_eq!(state.participants_scroll, before_up.saturating_sub(2));

        let _ = reduce(&mut state, key(KeyCode::PageUp));
        assert!(state.chat_scroll_offset > 0);
        let _ = reduce(&mut state, key(KeyCode::PageDown));
        assert_eq!(state.chat_scroll_offset, 0);
    }

    #[test]
    fn sidebar_left_click_after_scroll_pins_visible_attendee() {
        use crossterm::event::{
            KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };

        use crate::{
            action::{Action, reduce},
            state::VideoStageSource,
        };

        let mut state = room_with_participants(25);
        let _ = render_to_string(&state, 80, 24);
        for _ in 0..25 {
            let _ = reduce(
                &mut state,
                Action::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
            );
        }
        let scrolled = render_to_string(&state, 80, 24);
        assert!(scrolled.contains("Peer24"));

        let list = state.layout.get().participants_list;
        let last_row_y = list.y + list.height.saturating_sub(1);
        let _ = reduce(
            &mut state,
            Action::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: list.x + 2,
                row: last_row_y,
                modifiers: KeyModifiers::NONE,
            }),
        );
        assert_eq!(
            state.pinned_video_source,
            Some(VideoStageSource::Remote("peer-24".to_owned()))
        );
    }

    #[test]
    fn sidebar_mouse_wheel_routes_by_pane_and_clamps_on_participant_removal() {
        use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

        use crate::action::{Action, reduce};

        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = room_with_participants(25);
        for idx in 0..12 {
            state.push_message(make_wrapped_message(idx, "CHAT"));
        }
        let _ = render_to_string(&state, 80, 24);
        let regions = state.layout.get();
        assert!(regions.participants_max_scroll > 0);
        assert!(regions.chat_max_scroll > 0);

        // Mouse wheel over sidebar scrolls participants, not chat.
        let _ = reduce(
            &mut state,
            Action::Mouse(MouseEvent {
                kind: MouseEventKind::ScrollDown,
                column: regions.sidebar.x + 2,
                row: regions.sidebar.y + 3,
                modifiers: KeyModifiers::NONE,
            }),
        );
        assert_eq!(state.participants_scroll, 3);
        assert_eq!(state.chat_scroll_offset, 0);

        // Mouse wheel over chat_area scrolls chat, not participants.
        let _ = reduce(
            &mut state,
            Action::Mouse(MouseEvent {
                kind: MouseEventKind::ScrollUp,
                column: regions.chat_area.x + 2,
                row: regions.chat_area.y + 1,
                modifiers: KeyModifiers::NONE,
            }),
        );
        assert_eq!(state.participants_scroll, 3);
        assert_eq!(state.chat_scroll_offset, 3);

        // Scroll to the bottom, then remove participants so the list fits without scrolling.
        state.scroll_participants_down(100);
        let _ = render_to_string(&state, 80, 24);
        assert_eq!(
            state.participants_scroll,
            state.layout.get().participants_max_scroll
        );
        for idx in 10..25 {
            state.remove_participant(&format!("peer-{idx:02}"));
        }
        assert_eq!(state.participants_scroll, 0);

        let after_removal = render_to_string(&state, 80, 24);
        assert!(after_removal.contains("Alice"));
        assert!(after_removal.contains("Peer09"));
        assert_eq!(state.layout.get().participants_max_scroll, 0);
        assert_eq!(state.layout.get().participants_scroll_offset, 0);
        assert!(!after_removal.contains("PARTICIPANTS (10) ↑"));
        assert!(!after_removal.contains("PARTICIPANTS (10) ↓"));
    }

    #[test]
    fn room_chat_dst_transition_midnight_messages_render_correct_local_times() -> Result<(), String>
    {
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.screen = Screen::Room;
        state.active_room = Some("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;
        // Europe/Zurich spring-forward boundary around 22:30 UTC:
        // 2026-03-28T22:30:00Z -> 23:30 (CET +01:00)
        // 2026-03-29T22:30:00Z -> 00:30 (CEST +02:00)
        state.push_message(RoomMessage {
            sender_id: "alice".to_owned(),
            sender_nick: "Alice".to_owned(),
            body: "before dst shift".to_owned(),
            timestamp_ms: 1_774_737_000_000,
            is_self: true,
        });
        state.push_message(RoomMessage {
            sender_id: "bob".to_owned(),
            sender_nick: "Bob".to_owned(),
            body: "after dst shift".to_owned(),
            timestamp_ms: 1_774_823_400_000,
            is_self: false,
        });

        let rendered =
            kerm_tui::with_timezone_override("Europe/Zurich", || render_to_string(&state, 80, 24))?;
        let alice_pos = rendered.find("Alice  23:30");
        let bob_pos = rendered.find("Bob  00:30");
        assert!(
            alice_pos.is_some() && bob_pos.is_some() && alice_pos < bob_pos,
            "expected DST-adjusted timestamps 23:30 and 00:30 in room transcript:\n{rendered}"
        );
        Ok(())
    }

    #[test]
    fn lobby_wraps_long_localized_error_banner_at_80x24() {
        let _locale = crate::i18n::TestLocaleGuard::set("fr");
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.set_error_banner(rust_i18n::t!("error.invalid_nick").into_owned());

        let rendered = render_to_string(&state, 80, 24);
        assert!(
            rendered.contains("imprimables"),
            "expected full wrapped French error banner including 'imprimables', got:\n{rendered}"
        );
    }

    #[test]
    fn lobby_help_bar_reflects_custom_random_room_keybinding() {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        let file = kerm_tui::KeymapFile::parse_toml(
            r#"[meet.lobby]
random_room = "Ctrl+R"
"#,
        );
        state.keymap = crate::keymap::MeetKeymap::load(kerm_tui::KeymapPreset::Default, &file);

        let rendered = render_to_string(&state, 80, 24);
        assert!(
            rendered.contains("Ctrl+R Random"),
            "expected custom Ctrl+R hint in lobby help bar:\n{rendered}"
        );
        assert!(
            !rendered.contains("Ctrl+N Random"),
            "hardcoded Ctrl+N Random must not appear when rebound:\n{rendered}"
        );
    }

    #[test]
    fn reduced_motion_renders_static_spinner_glyph_when_connecting() {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.reduced_motion = true;
        state.begin_room_join("standup-dev".to_owned());
        state.connection = ConnectionState::Connecting;

        let rendered = render_to_string(&state, 100, 26);
        assert!(
            rendered.contains(kerm_tui::STATIC_SPINNER_GLYPH),
            "expected static spinner glyph `{}` in reduced-motion connecting room:\n{rendered}",
            kerm_tui::STATIC_SPINNER_GLYPH
        );
    }

    fn self_video_participant() -> Participant {
        Participant {
            endpoint_id: "me".to_owned(),
            nick: "Alice".to_owned(),
            media: MediaFlags {
                audio_muted: true,
                video_muted: false,
                raised_hand: false,
            },
            role: None,
            is_self: true,
        }
    }

    fn draw_buffer(state: &AppState, width: u16, height: u16) -> ratatui::buffer::Buffer {
        let mut terminal =
            Terminal::new(TestBackend::new(width, height)).unwrap_or_else(|_| unreachable!());
        let _ = terminal.draw(|f| draw(f, state));
        terminal.backend().buffer().clone()
    }

    fn assert_elevated_modal_bar(
        buf: &ratatui::buffer::Buffer,
        modal: ratatui::layout::Rect,
        elevated_bg: ratatui::style::Color,
    ) {
        assert!(modal.width > 0 && modal.height > 0);
        for y in modal.y..modal.bottom() {
            assert_eq!(buf[(modal.x, y)].symbol(), "┃");
            assert_eq!(buf[(modal.x, y)].bg, elevated_bg);
        }
    }

    #[test]
    fn lobby_paints_surface_base_and_frameless_inputs_at_80x24() {
        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let state = AppState::new(
            ThemePreset::Kerm,
            "Alice".to_owned(),
            vec!["standup-dev".to_owned()],
        );
        let base_bg = state.theme.surface_base.unwrap_or_else(|| unreachable!());
        let input_bg = state.theme.surface_input.unwrap_or_else(|| unreachable!());

        let buf = draw_buffer(&state, 80, 24);
        assert_eq!(buf[(0, 0)].bg, base_bg);
        assert_eq!(buf[(79, 23)].bg, base_bg);
        let has_glyph = |glyph: &str| {
            buf.content()
                .iter()
                .any(|c| c.bg == input_bg && c.symbol() == glyph)
        };
        assert!(has_glyph("┃"), "expected focused `┃` surface_input");
        assert!(has_glyph("▎"), "expected unfocused `▎` surface_input");
    }

    #[test]
    fn room_paints_tonal_surfaces_without_reset_holes_at_80x24() {
        use ratatui::style::Color;

        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = room_with_wrapped_messages(1);
        state.local_media.video_muted = false;
        state.upsert_participant(self_video_participant());
        let base_bg = state.theme.surface_base.unwrap_or_else(|| unreachable!());
        let panel_bg = state.theme.surface_panel.unwrap_or_else(|| unreachable!());
        let input_bg = state.theme.surface_input.unwrap_or_else(|| unreachable!());

        let buf = draw_buffer(&state, 80, 24);
        let r = state.layout.get();
        assert!(r.video_stage_area.height > 0);
        let header = ratatui::layout::Rect::new(r.chat_area.x, 0, r.chat_area.width, 1);
        for rect in [header, r.video_stage_area, r.chat_area] {
            for y in rect.y..rect.bottom() {
                for x in rect.x..rect.right() {
                    assert_ne!(buf[(x, y)].bg, Color::Reset, "hole at ({x}, {y})");
                }
            }
        }
        assert_eq!(r.chat_area.x, r.sidebar.right());
        assert_eq!(buf[(r.chat_area.x, 0)].bg, input_bg);
        assert_eq!(buf[(r.chat_area.x, r.chat_area.y)].bg, base_bg);
        assert_eq!(buf[(r.sidebar.x, r.sidebar.y)].bg, panel_bg);
        assert_eq!(buf[(0, 23)].bg, base_bg);
        assert_eq!(buf[(r.composer.x, r.composer.y)].bg, input_bg);

        // At 120x36, aligned 3-row headers: sidebar=panel, room header=input, stream=base.
        let wide = draw_buffer(&state, 120, 36);
        let wr = state.layout.get();
        for y in 0..3 {
            assert_eq!(wide[(wr.sidebar.x, y)].bg, panel_bg);
            assert_eq!(wide[(wr.chat_area.x, y)].bg, input_bg);
        }
        assert_eq!(wide[(0, 35)].bg, base_bg);
        assert_eq!(wide[(wr.chat_area.x, 35)].bg, base_bg);

        // --from-chat sidebar header also renders left `┃` focus accent on Controls focus,
        // and drops it when a modal overlay is open.
        state.launch.from_chat = true;
        state.room_focus = crate::state::RoomFocus::Controls;
        let fc_buf = draw_buffer(&state, 120, 36);
        for y in 0..3 {
            assert_eq!(fc_buf[(0, y)].symbol(), "┃");
        }
        state.overlay = Overlay::Help { scroll: 0 };
        let modal_buf = draw_buffer(&state, 120, 36);
        assert_ne!(modal_buf[(0, 1)].symbol(), "┃");
    }

    #[test]
    fn room_modals_paint_surface_elevated_and_accent_bar_at_80x24() {
        use kerm_meet_media::{AudioDeviceInfo, AudioDevices};

        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = room_with_wrapped_messages(1);
        let elevated_bg = state
            .theme
            .surface_elevated
            .unwrap_or_else(|| unreachable!());

        state.open_theme_picker();
        let tp_buf = draw_buffer(&state, 80, 24);
        assert_elevated_modal_bar(&tp_buf, state.layout.get().overlay_modal, elevated_bg);

        let dev = AudioDeviceInfo {
            name: "USB Mic".to_owned(),
            is_default: true,
        };
        state.overlay = Overlay::AudioPicker(crate::state::AudioPickerState::open(
            AudioDevices {
                inputs: vec![dev.clone()],
                outputs: vec![dev],
            },
            None,
            None,
        ));
        let ap_buf = draw_buffer(&state, 80, 24);
        assert_elevated_modal_bar(&ap_buf, state.layout.get().overlay_modal, elevated_bg);
    }

    #[test]
    fn monochrome_room_uses_reset_colors_vertical_divider_and_rounded_modal_fallback() {
        use ratatui::style::Color;

        let _locale = crate::i18n::TestLocaleGuard::set("en");
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.theme = kerm_tui::Theme::monochrome();
        state.apply_theme_name("kerm");
        state.screen = Screen::Room;
        state.active_room = Some("standup-dev".to_owned());
        state.connection = ConnectionState::Connected;
        state.open_theme_picker();

        let buf = draw_buffer(&state, 80, 24);
        for cell in buf.content() {
            assert_eq!(cell.fg, Color::Reset);
            assert_eq!(cell.bg, Color::Reset);
        }
        assert_eq!(buf[(28, 0)].symbol(), "│");
        let modal = state.layout.get().overlay_modal;
        assert_eq!(buf[(modal.x, modal.y)].symbol(), "╭");
        assert_eq!(buf[(modal.x, modal.y + 1)].symbol(), "│");
        assert_eq!(buf[(modal.x, modal.bottom() - 1)].symbol(), "╰");
    }
}
