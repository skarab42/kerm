//! Deterministic TEA reducer, mouse, and 80×24 UI tests for `Alt+Esc` mark-all-read.

use kerm_chat_api::models::{
    channel::{Channel, ChannelMember},
    server::Server,
};
use kerm_tui::{
    BannerKind, KeymapFile, ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::{Terminal, backend::TestBackend, buffer::Cell};
use serde_json::json;
use uuid::Uuid;

use super::{Action, Effect, PostAction, PostEffect, QueryEffect, SessionEffect, reduce};
use crate::{
    state::{AppState, MainView, MarkAllReadConfirmState, Overlay},
    ui,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn send_key(state: &mut AppState, code: KeyCode, modifiers: Modifiers) -> Vec<Effect> {
    reduce(state, Action::Key(KeyEvent::new(code, modifiers)))
}

fn left_click(state: &mut AppState, column: u16, row: u16) -> Vec<Effect> {
    let ev = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: Modifiers::NONE,
    };
    reduce(state, Action::Mouse(ev))
}

fn make_channel(id: u128, name: &str, total_msg_count: u64) -> Result<Channel, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "name": name,
        "display_name": name,
        "type": "O",
        "total_msg_count": total_msg_count,
        "total_msg_count_root": total_msg_count,
    }))
}

fn make_member(channel_id: Uuid, msg_count: u64) -> Result<ChannelMember, serde_json::Error> {
    serde_json::from_value(json!({
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(99),
        "msg_count": msg_count,
        "msg_count_root": msg_count,
        "mention_count": 0,
        "mention_count_root": 0,
    }))
}

fn seeded_state(
    unread_channels: usize,
    unread_threads: u64,
) -> Result<AppState, serde_json::Error> {
    let mut state = AppState::new(ThemePreset::default());
    let srv: Server = serde_json::from_str(
        r#"{"id":"00000000-0000-0000-0000-000000000001","name":"acme","display_name":"Acme","team_id":"00000000-0000-0000-0000-000000000001"}"#,
    )?;
    state.servers = vec![srv];

    let read_ch = make_channel(100, "read-channel", 10)?;
    let read_id = read_ch.id;
    state.channels.push(read_ch);
    state.members.insert(read_id, make_member(read_id, 10)?);

    for idx in 0..unread_channels {
        let ch = make_channel(200 + idx as u128, &format!("unread-{idx}"), 10)?;
        let ch_id = ch.id;
        state.channels.push(ch);
        state.members.insert(ch_id, make_member(ch_id, 5)?);
    }
    state.active_channel_id = Some(read_id);
    state.threads_view.inbox.unread_threads_count = unread_threads;
    state.rebuild_sidebar();
    Ok(state)
}

fn frame_text(terminal: &Terminal<TestBackend>) -> String {
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(Cell::symbol)
        .collect()
}

fn assert_refreshes_channels_and_threads(effects: &[Effect]) {
    let has_channels = effects
        .iter()
        .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })));
    let has_threads = effects
        .iter()
        .any(|e| matches!(e, Effect::Query(QueryEffect::LoadThreadsList(_))));
    assert!(
        has_channels && has_threads,
        "missing refresh effects: {effects:?}"
    );
}

#[test]
fn alt_esc_when_everything_read_shows_quiet_info_banner_without_modal() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = seeded_state(0, 0)?;

    let effects = send_key(&mut state, KeyCode::Escape, Modifiers::ALT);
    assert_eq!(effects, Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text.contains("already read"))
    );
    Ok(())
}

#[test]
fn alt_esc_collects_unread_channels_and_threads_and_handles_confirm_cancel_keys() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = seeded_state(2, 3)?;
    let expected_ids = vec![Uuid::from_u128(200), Uuid::from_u128(201)];

    let effects = send_key(&mut state, KeyCode::Escape, Modifiers::ALT);
    assert_eq!(effects, Vec::new());
    assert_eq!(
        state.overlay,
        Overlay::MarkAllReadConfirm(MarkAllReadConfirmState {
            channel_ids: expected_ids.clone(),
            include_threads: true,
        })
    );

    for cancel_key in [KeyCode::Escape, KeyCode::Char('n'), KeyCode::Char('N')] {
        state.open_overlay(Overlay::MarkAllReadConfirm(MarkAllReadConfirmState {
            channel_ids: expected_ids.clone(),
            include_threads: true,
        }));
        let effects = send_key(&mut state, cancel_key, Modifiers::NONE);
        assert_eq!(effects, Vec::new());
        assert_eq!(state.overlay, Overlay::None);
    }

    // In Vim preset, `q` also cancels the confirm modal.
    state.apply_keymap(kerm_tui::KeymapPreset::Vim);
    state.open_overlay(Overlay::MarkAllReadConfirm(MarkAllReadConfirmState {
        channel_ids: expected_ids.clone(),
        include_threads: true,
    }));
    let effects = send_key(&mut state, KeyCode::Char('q'), Modifiers::NONE);
    assert_eq!(effects, Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    state.apply_keymap(kerm_tui::KeymapPreset::Default);

    for confirm_key in [KeyCode::Enter, KeyCode::Char('y'), KeyCode::Char('Y')] {
        state.open_overlay(Overlay::MarkAllReadConfirm(MarkAllReadConfirmState {
            channel_ids: expected_ids.clone(),
            include_threads: true,
        }));
        let effects = send_key(&mut state, confirm_key, Modifiers::NONE);
        assert_eq!(state.overlay, Overlay::None);
        assert!(effects.iter().any(|e| matches!(
            e,
            Effect::Post(PostEffect::MarkAllRead(p))
                if p.generation == state.workspace_generation
                    && p.channel_ids == expected_ids
                    && p.include_threads
        )));
    }
    Ok(())
}

#[test]
fn alt_esc_opens_modal_for_threads_only_when_no_unread_channels() -> TestResult {
    let mut state = seeded_state(0, 0)?;
    state.threads_view.inbox.unread_threads_mentions = 2;

    let effects = send_key(&mut state, KeyCode::Escape, Modifiers::ALT);
    assert_eq!(effects, Vec::new());
    assert_eq!(
        state.overlay,
        Overlay::MarkAllReadConfirm(MarkAllReadConfirmState {
            channel_ids: Vec::new(),
            include_threads: true,
        })
    );
    Ok(())
}

#[test]
fn mouse_clicks_confirm_cancel_and_outside_modal_work_at_80x24() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = seeded_state(1, 0)?;
    let _ = send_key(&mut state, KeyCode::Escape, Modifiers::ALT);
    assert!(matches!(state.overlay, Overlay::MarkAllReadConfirm(_)));

    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    let regions = state.layout.get();

    assert_eq!(left_click(&mut state, 0, 0), Vec::new());
    assert_eq!(state.overlay, Overlay::None);

    let _ = send_key(&mut state, KeyCode::Escape, Modifiers::ALT);
    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    let cancel_btn = state.layout.get().modal_cancel_btn;
    assert_eq!(
        left_click(&mut state, cancel_btn.x, cancel_btn.y),
        Vec::new()
    );
    assert_eq!(state.overlay, Overlay::None);

    let _ = send_key(&mut state, KeyCode::Escape, Modifiers::ALT);
    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    let confirm_btn = state.layout.get().modal_confirm_btn;
    assert!(
        regions
            .overlay_modal
            .contains((confirm_btn.x, confirm_btn.y).into())
    );
    let effects = left_click(&mut state, confirm_btn.x, confirm_btn.y);
    assert_eq!(state.overlay, Overlay::None);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::MarkAllRead(_))))
    );
    Ok(())
}

#[test]
fn mark_all_read_completed_fences_stale_generation_and_handles_partial_failure() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = seeded_state(1, 1)?;
    state.unread_divider_at = Some(1234);
    state.main_view = MainView::Threads;
    let generation = state.workspace_generation;

    let ignored = reduce(
        &mut state,
        Action::Post(PostAction::MarkAllReadCompleted {
            generation: generation + 99,
            failed_count: 0,
        }),
    );
    assert_eq!(ignored, Vec::new());
    assert_eq!(state.unread_divider_at, Some(1234));
    assert!(state.banner.is_none());

    let partial = reduce(
        &mut state,
        Action::Post(PostAction::MarkAllReadCompleted {
            generation,
            failed_count: 2,
        }),
    );
    assert_eq!(state.unread_divider_at, Some(1234));
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    assert_refreshes_channels_and_threads(&partial);
    Ok(())
}

#[test]
fn mark_all_read_completed_success_clears_divider_and_refreshes() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = seeded_state(1, 1)?;
    state.unread_divider_at = Some(1234);
    state.main_view = MainView::Threads;
    state.last_window_title = None;
    let generation = state.workspace_generation;

    let effects = reduce(
        &mut state,
        Action::Post(PostAction::MarkAllReadCompleted {
            generation,
            failed_count: 0,
        }),
    );
    assert_eq!(state.unread_divider_at, None);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );
    assert_refreshes_channels_and_threads(&effects);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::SetWindowTitle(_))))
    );
    Ok(())
}

#[test]
fn confirm_modal_renders_all_variants_at_80x24() -> TestResult {
    let variants = [
        (vec![Uuid::from_u128(1)], false),
        (vec![Uuid::from_u128(1), Uuid::from_u128(2)], false),
        (Vec::new(), true),
        (vec![Uuid::from_u128(1)], true),
        (vec![Uuid::from_u128(1), Uuid::from_u128(2)], true),
    ];

    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = seeded_state(2, 1)?;
    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;

    for (channel_ids, include_threads) in &variants {
        state.open_overlay(Overlay::MarkAllReadConfirm(MarkAllReadConfirmState {
            channel_ids: channel_ids.clone(),
            include_threads: *include_threads,
        }));
        let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
        let text = frame_text(&terminal);
        assert!(!text.contains("mark_all_read."));
        assert!(!text.contains("%{"));
        assert!(text.contains("Esc Cancel"));
    }
    Ok(())
}

#[test]
fn help_modal_renders_mark_all_read_dynamically_at_80x24() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = seeded_state(2, 1)?;
    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
    state.open_overlay(Overlay::Help);

    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    let default_help = frame_text(&terminal);
    assert!(default_help.contains("Alt+Esc"));
    assert!(!default_help.contains("help_modal."));

    state.reload_keymap(&KeymapFile::parse_toml(
        "[chat.global]\nmark_all_read = \"Ctrl+Alt+R\"\n",
    ));
    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    assert!(frame_text(&terminal).contains("Ctrl+Alt+R"));
    Ok(())
}
