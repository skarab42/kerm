//! Deterministic `TestBackend` UI tests for the Drafts & Scheduled view and Schedule modal.

use std::collections::BTreeMap;

use kerm_chat_api::models::channel::Channel;
use kerm_chat_core::scheduled::{SchedulePreset, SchedulePresetKind, ScheduledPostEntry};
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend};
use uuid::Uuid;

use crate::{
    i18n::TestLocaleGuard,
    state::{
        AppState, DraftsTab, FocusPane, MainView, Overlay, ScheduleModalFocus, ScheduleModalMode,
        ScheduleModalState, ScheduleSource,
    },
};

fn render_to_string(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<String, std::convert::Infallible> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| super::draw(frame, state))?;
    let buf = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    Ok(out)
}

fn setup_state() -> Result<(AppState, Uuid), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Charm);
    let ch_id = Uuid::from_u128(101);
    let team_id = Uuid::from_u128(100);
    let ch: Channel = serde_json::from_value(serde_json::json!({
        "id": ch_id,
        "team_id": team_id,
        "type": "O",
        "display_name": "Engineering",
        "name": "engineering"
    }))?;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.rebuild_sidebar();
    Ok((state, ch_id))
}

fn sample_scheduled(
    id: u128,
    channel_id: Uuid,
    message: &str,
    error_code: &str,
    file_ids: Vec<String>,
) -> ScheduledPostEntry {
    ScheduledPostEntry {
        id: Uuid::from_u128(id),
        channel_id,
        root_id: None,
        message: message.to_owned(),
        file_ids,
        props: BTreeMap::new(),
        priority: None,
        scheduled_at: 1_797_670_800_000,
        update_at: 1_797_600_000_000,
        processed_at: 0,
        error_code: error_code.to_owned(),
    }
}

#[test]
fn drafts_view_empty_states_render_cleanly_at_80x24_and_120x36()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, _) = setup_state()?;
    state.main_view = MainView::Drafts;
    state.focus = FocusPane::DraftsList;

    for (w, h) in [(80, 24), (120, 36)] {
        state.drafts_view.tab = DraftsTab::Drafts;
        let out_drafts = render_to_string(&state, w, h)?;
        assert!(
            out_drafts.contains("No drafts yet"),
            "at {w}x{h}:\n{out_drafts}"
        );
        assert!(
            out_drafts.contains("threads appear here."),
            "empty drafts tail clipped at {w}x{h}:\n{out_drafts}"
        );
        assert!(
            !out_drafts.contains("DRAFTS"),
            "legacy section leaked:\n{out_drafts}"
        );

        state.drafts_view.tab = DraftsTab::Scheduled;
        let out_sched = render_to_string(&state, w, h)?;
        assert!(
            out_sched.contains("No scheduled messages"),
            "at {w}x{h}:\n{out_sched}"
        );
        assert!(
            out_sched.contains("/schedule."),
            "empty scheduled tail clipped at {w}x{h}:\n{out_sched}"
        );
    }
    Ok(())
}

#[test]
fn drafts_view_populated_rows_badges_and_sidebar_count_render_at_80x24_and_120x36()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, ch_id) = setup_state()?;
    state.main_view = MainView::Drafts;
    state.focus = FocusPane::DraftsList;
    state.upsert_local_draft(ch_id, None, "Draft body text".to_owned());
    state.scheduled.upsert(sample_scheduled(
        201,
        ch_id,
        "Deploy release",
        "\x1b[31munable_to_send\x07",
        vec!["f1".to_owned()],
    ));
    state.rebuild_sidebar();

    for (w, h) in [(80, 24), (120, 36)] {
        state.drafts_view.tab = DraftsTab::Drafts;
        let out_d = render_to_string(&state, w, h)?;
        assert!(
            out_d.contains("✎ Drafts"),
            "pinned sidebar row missing:\n{out_d}"
        );
        assert!(out_d.contains("Drafts (1)"), "tab count missing:\n{out_d}");
        assert!(
            out_d.contains("Scheduled (1)"),
            "scheduled tab count missing:\n{out_d}"
        );
        assert!(
            out_d.contains("Draft body text"),
            "draft preview missing:\n{out_d}"
        );

        state.drafts_view.tab = DraftsTab::Scheduled;
        let out_s = render_to_string(&state, w, h)?;
        assert!(
            out_s.contains("Deploy release"),
            "scheduled preview missing:\n{out_s}"
        );
        assert!(
            out_s.contains("unable_to_send"),
            "error badge missing:\n{out_s}"
        );
        assert!(
            out_s.contains("📎"),
            "attachment indicator missing:\n{out_s}"
        );
    }
    Ok(())
}

#[test]
fn schedule_modal_renders_presets_custom_input_and_validation_error_at_80x24_and_120x36()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, ch_id) = setup_state()?;
    let presets = [
        (SchedulePresetKind::In30Minutes, 1_797_670_800_000),
        (SchedulePresetKind::In1Hour, 1_797_672_600_000),
        (SchedulePresetKind::TomorrowMorning, 1_797_757_200_000),
    ]
    .map(|(kind, scheduled_at_ms)| SchedulePreset {
        kind,
        scheduled_at_ms,
    })
    .to_vec();
    let mut modal = ScheduleModalState::with_presets(
        ScheduleModalMode::Create {
            channel_id: ch_id,
            root_id: None,
            message: "Ship v0.2".to_owned(),
            attachments: Vec::new(),
            priority: None,
            source: ScheduleSource::ChannelComposer,
        },
        presets,
    );
    state.open_overlay(Overlay::ScheduleModal(Box::new(modal.clone())));

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_to_string(&state, w, h)?;
        for expected in [
            "Schedule Message",
            "In 30 minutes",
            "Tomorrow at 09:00",
            "2026-12-20 09:00",
        ] {
            assert!(
                out.contains(expected),
                "missing {expected} at {w}x{h}:\n{out}"
            );
        }
    }

    // Switch to custom input with full invalid-time validation error
    modal.focus = ScheduleModalFocus::CustomInput;
    modal.custom_input = "not-a-date".to_owned();
    modal.error = Some(rust_i18n::t!("scheduled.error_invalid_time").into_owned());
    state.open_overlay(Overlay::ScheduleModal(Box::new(modal)));
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_to_string(&state, w, h)?;
        assert!(
            out.contains("not-a-date") && out.contains("YYYY-MM-DD HH:MM."),
            "at {w}x{h}:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn help_modal_includes_drafts_schedule_and_alt_s() -> Result<(), Box<dyn std::error::Error>> {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, _) = setup_state()?;
    state.open_overlay(Overlay::Help);
    // Scroll down to cover both keybindings and slash commands sections in 80x24.
    let top = render_to_string(&state, 80, 24)?;
    state.help_scroll = 20;
    let bottom = render_to_string(&state, 80, 24)?;
    let combined = format!("{top}\n{bottom}");
    assert!(combined.contains("Alt+s"), "missing Alt+s:\n{combined}");
    assert!(combined.contains("/drafts"), "missing /drafts:\n{combined}");
    assert!(
        combined.contains("/schedule"),
        "missing /schedule:\n{combined}"
    );
    Ok(())
}

#[test]
fn editing_scheduled_banner_preserves_save_and_cancel_at_80x24_en_and_fr()
-> Result<(), Box<dyn std::error::Error>> {
    for locale in ["en", "fr"] {
        let _guard = TestLocaleGuard::set(locale);
        let (mut state, ch_id) = setup_state()?;
        let entry = ScheduledPostEntry::from_api(serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(901), "user_id": Uuid::from_u128(30),
            "channel_id": ch_id, "message": "Draft", "scheduled_at": 1_797_757_200_000_u64
        }))?);
        state.editing_scheduled = Some(entry);
        let out = render_to_string(&state, 80, 24)?;
        assert!(out.contains("[↵]"), "missing [↵] in {locale}:\n{out}");
        assert!(out.contains("[Esc]"), "missing [Esc] in {locale}:\n{out}");
    }
    Ok(())
}

#[test]
fn empty_scheduled_and_cmd_usage_interpolate_custom_schedule_key()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = TestLocaleGuard::set("en");
    let (mut state, _) = setup_state()?;
    let custom = kerm_tui::KeymapFile::parse_toml(
        r#"[chat.composer]
schedule_message = ["Ctrl+Alt+s"]
"#,
    );
    state.reload_keymap(&custom);
    state.main_view = MainView::Drafts;
    state.drafts_view.tab = DraftsTab::Scheduled;
    let out = render_to_string(&state, 100, 24)?;
    assert!(
        out.contains("Ctrl+Alt+S"),
        "empty state missed custom key:\n{out}"
    );

    let _ = crate::action::reduce(
        &mut state,
        crate::action::Action::Key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Esc,
            crossterm::event::KeyModifiers::NONE,
        )),
    );
    state.replace_composer_text("/schedule");
    let _ = crate::action::reduce(
        &mut state,
        crate::action::Action::Key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE,
        )),
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text.contains("Ctrl+Alt+S"))
    );
    Ok(())
}

#[test]
fn odd_height_drafts_list_trailing_blank_row_click_is_noop()
-> Result<(), Box<dyn std::error::Error>> {
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

    let (mut state, ch_id) = setup_state()?;
    state.main_view = MainView::Drafts;
    state.focus = FocusPane::DraftsList;
    state.drafts_view.tab = DraftsTab::Scheduled;
    for i in 0..10_u128 {
        state.scheduled.upsert(sample_scheduled(
            300 + i,
            ch_id,
            &format!("Scheduled {i}"),
            "",
            Vec::new(),
        ));
    }
    state.drafts_view.selected_index = 0;

    let _ = render_to_string(&state, 80, 24)?;
    let list = state.layout.get().drafts_list;
    assert_eq!(
        list.height, 16,
        "8 rendered 2-row items in the 17-row odd body at 80x24 should occupy 16 rows"
    );

    let fx = crate::action::reduce(
        &mut state,
        crate::action::Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: list.x + 1,
            row: list.y + list.height,
            modifiers: KeyModifiers::NONE,
        }),
    );
    assert_eq!(fx.len(), 0);
    assert_eq!(state.drafts_view.selected_index, 0);
    assert_eq!(state.main_view, MainView::Drafts);
    assert!(state.editing_scheduled.is_none());
    Ok(())
}

#[test]
fn drafts_and_scheduled_rows_render_priority_badges_and_ack_at_80x24_and_no_color()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::models::post::{PostPriority, PostPriorityLevel};
    use kerm_chat_core::messages::ComposerPriority;
    use kerm_tui::Theme;

    let _guard = TestLocaleGuard::set("en");
    let (mut state, ch_id) = setup_state()?;
    state.main_view = MainView::Drafts;
    state.focus = FocusPane::DraftsList;

    let important_ack = PostPriority {
        priority: PostPriorityLevel::Important,
        requested_ack: true,
        persistent_notifications: false,
    };
    let urgent_ack = PostPriority {
        priority: PostPriorityLevel::Urgent,
        requested_ack: true,
        persistent_notifications: true,
    };
    state.drafts.upsert_local(
        ch_id,
        None,
        "Important draft body".to_owned(),
        Some(important_ack),
    );
    let mut sched = sample_scheduled(205, ch_id, "Urgent scheduled body", "", Vec::new());
    sched.priority = Some(urgent_ack.clone());
    state.scheduled.upsert(sched.clone());
    state.rebuild_sidebar();

    for theme in [Theme::from_preset(ThemePreset::Charm), Theme::monochrome()] {
        state.theme = theme;
        state.drafts_view.tab = DraftsTab::Drafts;
        let out_d = render_to_string(&state, 80, 24)?;
        assert!(out_d.contains("IMPORTANT"), "missing IMPORTANT:\n{out_d}");
        assert!(out_d.contains('✓'), "missing ack marker:\n{out_d}");

        state.drafts_view.tab = DraftsTab::Scheduled;
        let out_s = render_to_string(&state, 80, 24)?;
        assert!(out_s.contains("URGENT"), "missing URGENT:\n{out_s}");
        assert!(out_s.contains('✓'), "missing ack marker:\n{out_s}");
    }

    // Editing a root scheduled post with priority shows priority badge + [↵]/[Esc] at 80x24.
    state.main_view = MainView::Channel;
    state.focus = FocusPane::Composer;
    state.editing_scheduled = Some(sched);
    state.composer_priority = ComposerPriority::from_api_priority(Some(&urgent_ack));
    let out_edit = render_to_string(&state, 80, 24)?;
    assert!(out_edit.contains("URGENT"), "missing URGENT:\n{out_edit}");
    assert!(out_edit.contains("[↵]"), "missing [↵]:\n{out_edit}");
    assert!(out_edit.contains("[Esc]"), "missing [Esc]:\n{out_edit}");
    Ok(())
}
