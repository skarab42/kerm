//! Unit tests for `/update`, interactive update modal, "What's new" modal, and status badge.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use kerm_core::{
    InstallOrigin, ReleaseInfo, UpdateCheckFrequency, UpdateCheckOutcome, UpdateEvent,
};
use kerm_tui::{ThemePreset, UpdateModalPhase, WhatsNewModalState};
use ratatui::{Terminal, backend::TestBackend};

use super::{Action, Effect, SessionEffect, WorkspaceAction, reduce};
use crate::{
    state::{AppState, BannerKind, FocusPane, LoadStatus, Overlay, Screen},
    ui,
};

const fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn sample_release(version: &str) -> ReleaseInfo {
    ReleaseInfo {
        version: version.to_owned(),
        tag_name: format!("v{version}"),
        html_url: format!("https://github.com/skarab42/kerm/releases/tag/v{version}"),
        body: "## Highlights\n\n- Added `/update`\n".repeat(12),
        asset_name: "kerm-chat-x86_64-unknown-linux-gnu.tar.xz".to_owned(),
        asset_url: "https://github.com/skarab42/kerm/releases/download/v0.2.0/kerm-chat.tar.xz"
            .to_owned(),
        checksum_url:
            "https://github.com/skarab42/kerm/releases/download/v0.2.0/kerm-chat.tar.xz.sha256"
                .to_owned(),
    }
}

fn ready_chat_state() -> AppState {
    let mut state = AppState::new(ThemePreset::Charm);
    state.screen = Screen::Chat;
    state.load_status = LoadStatus::Ready;
    state.focus = FocusPane::Composer;
    state
}

fn submit_command(state: &mut AppState, cmd: &str) -> Vec<Effect> {
    state.focus = FocusPane::Composer;
    state.replace_composer_text(cmd);
    reduce(state, Action::Key(key(KeyCode::Enter)))
}

#[test]
fn update_frequency_command_persists_clears_badge_on_off_and_rejects_invalid() {
    let mut state = ready_chat_state();
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Update(UpdateEvent::PassiveAvailable(
            "0.2.0".to_owned(),
        ))),
    );
    assert_eq!(state.available_update_version.as_deref(), Some("0.2.0"));

    for (arg, expected) in [
        ("weekly", UpdateCheckFrequency::Weekly),
        ("startup", UpdateCheckFrequency::Startup),
        ("daily", UpdateCheckFrequency::Daily),
    ] {
        let effects = submit_command(&mut state, &format!("/update {arg}"));
        assert_eq!(state.update_check, expected);
        assert!(effects.contains(&Effect::Session(SessionEffect::SaveUpdateCheck(expected))));
        assert_eq!(
            state.banner.as_ref().map(|b| b.kind),
            Some(BannerKind::Info)
        );
    }

    let off_effects = submit_command(&mut state, "/update off");
    assert_eq!(state.update_check, UpdateCheckFrequency::Off);
    assert_eq!(state.available_update_version, None);
    assert!(
        off_effects.contains(&Effect::Session(SessionEffect::SaveUpdateCheck(
            UpdateCheckFrequency::Off
        )))
    );

    let bad_effects = submit_command(&mut state, "/update hourly");
    assert!(!bad_effects.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::SaveUpdateCheck(_) | SessionEffect::CheckForUpdate)
    )));
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
}

#[test]
fn update_modal_install_lifecycle_and_needs_tick() {
    let mut state = ready_chat_state();
    state.update_check = UpdateCheckFrequency::Off;
    assert!(!state.needs_tick());

    let effects = submit_command(&mut state, "/update");
    assert!(effects.contains(&Effect::Session(SessionEffect::CheckForUpdate)));
    assert!(matches!(
        state.overlay,
        Overlay::Update(ref m) if m.phase == UpdateModalPhase::Checking
    ));
    assert!(state.needs_tick());

    let release = sample_release("0.2.0");
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Update(UpdateEvent::CheckCompleted(Ok(
            UpdateCheckOutcome::Available {
                current: "0.1.5".to_owned(),
                release: Box::new(release.clone()),
                origin: InstallOrigin::CargoDist,
            },
        )))),
    );
    assert!(!state.needs_tick());
    assert_eq!(state.available_update_version.as_deref(), Some("0.2.0"));

    let install_effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(
        install_effects,
        vec![Effect::Session(SessionEffect::InstallUpdate(Box::new(
            release
        )))]
    );
    assert!(state.needs_tick());

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Update(UpdateEvent::InstallCompleted(Ok(
            "0.2.0".to_owned(),
        )))),
    );
    assert!(!state.needs_tick());
    assert_eq!(state.available_update_version, None);
    assert!(matches!(
        state.overlay,
        Overlay::Update(ref m) if matches!(m.phase, UpdateModalPhase::Installed { .. })
    ));
}

#[test]
fn update_modal_handles_up_to_date_and_error_phases() {
    let mut state = ready_chat_state();
    state.available_update_version = Some("0.2.0".to_owned());
    let _ = submit_command(&mut state, "/update");

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Update(UpdateEvent::CheckCompleted(Ok(
            UpdateCheckOutcome::UpToDate {
                current: "0.2.0".to_owned(),
            },
        )))),
    );
    assert_eq!(state.available_update_version, None);
    assert!(matches!(
        state.overlay,
        Overlay::Update(ref m) if matches!(m.phase, UpdateModalPhase::UpToDate { .. })
    ));

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Update(UpdateEvent::CheckCompleted(Err(
            "network timeout".to_owned(),
        )))),
    );
    assert!(matches!(
        state.overlay,
        Overlay::Update(ref m) if matches!(m.phase, UpdateModalPhase::Error { .. })
    ));
}

#[test]
fn whats_new_modal_scrolls_and_closes_cleanly() {
    let mut state = ready_chat_state();
    let long_body = (1..=40)
        .map(|i| format!("- Changelog item {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    state.open_overlay(Overlay::WhatsNew(WhatsNewModalState::new(
        "0.2.0", long_body,
    )));

    let backend = TestBackend::new(80, 24);
    let mut terminal = Terminal::new(backend).unwrap_or_else(|_| unreachable!());
    let _ = terminal.draw(|f| ui::draw(f, &state));
    assert!(state.layout.get().overlay_max_scroll > 0);

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    assert!(matches!(state.overlay, Overlay::WhatsNew(ref m) if m.scroll > 0));

    let wheel_down = MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: 40,
        row: 12,
        modifiers: KeyModifiers::NONE,
    };
    let _ = reduce(&mut state, Action::Mouse(wheel_down));
    assert!(matches!(state.overlay, Overlay::WhatsNew(ref m) if m.scroll > 1));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Esc)));
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn status_strip_renders_update_badge_cleanly_at_80x24() {
    let mut state = ready_chat_state();
    state.available_update_version = Some("0.2.0".to_owned());

    let backend = TestBackend::new(80, 24);
    let mut terminal = Terminal::new(backend).unwrap_or_else(|_| unreachable!());
    let _ = terminal.draw(|f| ui::draw(f, &state));
    let buf = terminal.backend().buffer();
    let full_text: String = (0..24)
        .map(|y| (0..80).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        full_text.contains("↑ v0.2.0"),
        "expected update badge in 80x24 footer, got:\n{full_text}"
    );
}
