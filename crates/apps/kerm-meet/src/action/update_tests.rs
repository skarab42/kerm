//! Unit tests for `/update`, interactive update modal, "What's new" modal, and status badge.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use kerm_core::{
    InstallOrigin, ReleaseInfo, UpdateCheckFrequency, UpdateCheckOutcome, UpdateEvent,
};
use kerm_meet_rt::ConnectionState;
use kerm_tui::{BannerKind, ThemePreset, UpdateModalPhase, WhatsNewModalState};
use ratatui::{Terminal, backend::TestBackend};

use super::{Action, Effect, reduce};
use crate::{
    state::{AppState, Overlay, RoomFocus, Screen},
    ui,
};

const fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn meet_release(version: &str) -> ReleaseInfo {
    ReleaseInfo {
        version: version.to_owned(),
        tag_name: format!("v{version}"),
        html_url: format!("https://github.com/skarab42/kerm/releases/tag/v{version}"),
        body: "## Release\n\n- Self-update in `kerm-meet`\n".repeat(10),
        asset_name: "kerm-meet-x86_64-unknown-linux-gnu.tar.xz".to_owned(),
        asset_url: "https://github.com/skarab42/kerm/releases/download/v0.2.0/kerm-meet.tar.xz"
            .to_owned(),
        checksum_url:
            "https://github.com/skarab42/kerm/releases/download/v0.2.0/kerm-meet.tar.xz.sha256"
                .to_owned(),
    }
}

fn room_chat_state() -> AppState {
    let mut state = AppState::new(ThemePreset::Charm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.active_room = Some("standup".to_owned());
    state.connection = ConnectionState::Connected;
    state.room_focus = RoomFocus::Chat;
    state
}

fn run_slash(state: &mut AppState, cmd: &str) -> Vec<Effect> {
    state.room_focus = RoomFocus::Chat;
    state.replace_composer_text(cmd);
    reduce(state, Action::Key(key(KeyCode::Enter)))
}

#[test]
fn meet_update_frequency_persists_clears_badge_on_off_and_rejects_invalid() {
    let mut state = room_chat_state();
    let _ = reduce(
        &mut state,
        Action::Update(UpdateEvent::PassiveAvailable("0.3.0".to_owned())),
    );
    assert_eq!(state.available_update_version.as_deref(), Some("0.3.0"));

    for (arg, expected) in [
        ("startup", UpdateCheckFrequency::Startup),
        ("weekly", UpdateCheckFrequency::Weekly),
        ("daily", UpdateCheckFrequency::Daily),
    ] {
        let effects = run_slash(&mut state, &format!("/update {arg}"));
        assert_eq!(state.update_check, expected);
        assert_eq!(effects, vec![Effect::SaveUpdateCheck(expected)]);
        assert_eq!(state.banner_kind, BannerKind::Info);
    }

    let off = run_slash(&mut state, "/update off");
    assert_eq!(state.update_check, UpdateCheckFrequency::Off);
    assert_eq!(state.available_update_version, None);
    assert_eq!(
        off,
        vec![Effect::SaveUpdateCheck(UpdateCheckFrequency::Off)]
    );

    let bad = run_slash(&mut state, "/update never");
    assert_eq!(bad, Vec::new());
    assert_eq!(state.banner_kind, BannerKind::Error);
}

#[test]
fn meet_update_modal_install_lifecycle_and_needs_tick() {
    let mut state = room_chat_state();
    state.update_check = UpdateCheckFrequency::Off;
    assert!(!state.needs_tick());

    assert_eq!(
        run_slash(&mut state, "/update"),
        vec![Effect::CheckForUpdate]
    );
    assert!(state.needs_tick());

    let release = meet_release("0.3.0");
    let _ = reduce(
        &mut state,
        Action::Update(UpdateEvent::CheckCompleted(Ok(
            UpdateCheckOutcome::Available {
                current: "0.1.5".to_owned(),
                release: Box::new(release.clone()),
                origin: InstallOrigin::Standalone,
            },
        ))),
    );
    assert!(!state.needs_tick());
    assert_eq!(state.available_update_version.as_deref(), Some("0.3.0"));

    assert_eq!(
        reduce(&mut state, Action::Key(key(KeyCode::Enter))),
        vec![Effect::InstallUpdate(Box::new(release))]
    );
    assert!(state.needs_tick());

    let _ = reduce(
        &mut state,
        Action::Update(UpdateEvent::InstallCompleted(Ok("0.3.0".to_owned()))),
    );
    assert!(!state.needs_tick());
    assert_eq!(state.available_update_version, None);
    assert!(matches!(
        state.overlay,
        Overlay::Update(ref m) if matches!(m.phase, UpdateModalPhase::Installed { .. })
    ));
}

#[test]
fn meet_update_modal_up_to_date_and_error_phases() {
    let mut state = room_chat_state();
    state.available_update_version = Some("0.3.0".to_owned());
    let _ = run_slash(&mut state, "/update");

    let _ = reduce(
        &mut state,
        Action::Update(UpdateEvent::CheckCompleted(Ok(
            UpdateCheckOutcome::UpToDate {
                current: "0.3.0".to_owned(),
            },
        ))),
    );
    assert_eq!(state.available_update_version, None);
    assert!(matches!(
        state.overlay,
        Overlay::Update(ref m) if matches!(m.phase, UpdateModalPhase::UpToDate { .. })
    ));

    let _ = reduce(
        &mut state,
        Action::Update(UpdateEvent::CheckCompleted(Err("offline".to_owned()))),
    );
    assert!(matches!(
        state.overlay,
        Overlay::Update(ref m) if matches!(m.phase, UpdateModalPhase::Error { .. })
    ));
}

#[test]
fn meet_whats_new_modal_scrolls_and_closes_cleanly() {
    let mut state = room_chat_state();
    let notes = "- Meet feature\n".repeat(40);
    state.overlay = Overlay::WhatsNew(WhatsNewModalState::new("0.3.0", notes));

    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap_or_else(|_| unreachable!());
    let _ = terminal.draw(|f| ui::draw(f, &state));
    assert!(state.layout.get().overlay_max_scroll > 0);

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let _ = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 40,
            row: 12,
            modifiers: KeyModifiers::NONE,
        }),
    );
    assert!(matches!(state.overlay, Overlay::WhatsNew(ref m) if m.scroll >= 4));

    let _ = reduce(&mut state, Action::Key(key(KeyCode::Esc)));
    assert_eq!(state.overlay, Overlay::None);
}

#[test]
fn meet_room_footer_renders_update_badge_cleanly_at_80x24() {
    let mut state = room_chat_state();
    state.available_update_version = Some("0.3.0".to_owned());

    let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap_or_else(|_| unreachable!());
    let _ = terminal.draw(|f| ui::draw(f, &state));
    let buf = terminal.backend().buffer();
    let row: String = (0..80).map(|x| buf[(x, 23)].symbol()).collect();
    assert!(
        row.contains("↑ v0.3.0"),
        "expected update badge in 80x24 meet footer row, got: {row:?}"
    );

    // Wide French mic label (`Micro coupé`) truncates cleanly to preserve the update badge.
    let _fr = crate::i18n::TestLocaleGuard::set("fr");
    state.local_media.audio_muted = true;
    let _ = terminal.draw(|f| ui::draw(f, &state));
    let fr_strip: String = (0..28)
        .map(|x| terminal.backend().buffer()[(x, 23)].symbol())
        .collect();
    assert!(
        fr_strip.contains("↑ v0.3.0"),
        "expected update badge with French mic label in compact 28-col strip, got: {fr_strip:?}"
    );
}
