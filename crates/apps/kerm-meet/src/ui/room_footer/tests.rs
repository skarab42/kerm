use kerm_meet_rt::ConnectionState;
use kerm_tui::{
    ChordEventExt, DispatchOutcome, KeymapPreset, ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers},
};
use ratatui::{Terminal, backend::TestBackend, layout::Rect};

use super::{build_status_strip_line, render_status_strip};
use crate::{
    i18n::TestLocaleGuard,
    keymap::MeetKeymap,
    state::{AppState, Screen},
    ui::draw,
};

fn busy_room_state(room: &str, connection: ConnectionState) -> AppState {
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.screen = Screen::Room;
    state.active_room = Some(room.to_owned());
    state.connection = connection;
    state.local_media.audio_muted = true;
    state.local_media.video_muted = true;
    state.local_media.raised_hand = true;
    state.video_enabled = false;
    state.keymap = MeetKeymap::from_preset(KeymapPreset::Vim);
    // Feed the first key of Vim's `g g` chord so `pending_prefix()` returns `Some("g")`.
    assert_eq!(
        state.keymap.common.chord.dispatch_key(
            &state.keymap.controls,
            KeyEvent::new(KeyCode::Char('g'), Modifiers::NONE)
        ),
        DispatchOutcome::Pending("g".to_owned())
    );
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    state
}

fn render_full_frame_row(state: &AppState, width: u16, height: u16, row: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).unwrap_or_else(|_| unreachable!());
    let _ = terminal.draw(|f| draw(f, state));
    let buf = terminal.backend().buffer();
    (0..width).map(|x| buf[(x, row)].symbol()).collect()
}

fn render_strip_only(state: &AppState, width: u16) -> String {
    let backend = TestBackend::new(width, 1);
    let mut terminal = Terminal::new(backend).unwrap_or_else(|_| unreachable!());
    let _ = terminal.draw(|f| render_status_strip(f, Rect::new(0, 0, width, 1), state));
    let buf = terminal.backend().buffer();
    (0..width).map(|x| buf[(x, 0)].symbol()).collect()
}

fn assert_in_order(row: &str, tokens: &[&str]) {
    let mut prev_end = 0;
    for &token in tokens {
        let found = row[prev_end..].find(token);
        assert!(
            found.is_some(),
            "expected {token:?} after byte offset {prev_end} in {row:?}"
        );
        if let Some(rel) = found {
            prev_end += rel + token.len();
        }
    }
}

#[test]
fn french_80x24_prunes_low_priority_suffix_and_preserves_pending_chord() {
    let _locale = TestLocaleGuard::set("fr");
    let state = busy_room_state(
        "reunion-hebdomadaire-architecture-plateforme-infomaniak",
        ConnectionState::Connected,
    );

    let line = build_status_strip_line(&state, 80);
    assert!(
        line.width() <= 80,
        "status strip width {} exceeded 80 cells: {line}",
        line.width()
    );

    // Full-width status strip (`render_strip_only` / transparent fallback) prunes lowest-priority badge.
    let row = render_strip_only(&state, 80);
    assert_in_order(
        &row,
        &[
            "●",
            "# ",
            "Micro coupé",
            "Cam coupée",
            "Main levée",
            "Touches : g…",
        ],
    );
    assert!(
        !row.contains("Vidéo masquée"),
        "expected lowest-priority video_paused badge to be pruned at 80 cols: {row:?}"
    );
    // Surface-enabled 80x24 bottom bar (row 23) prioritizes pending chord in compact 28-col slot.
    let compact_row = render_full_frame_row(&state, 80, 24, 23);
    assert!(
        compact_row.contains("Touches : g…"),
        "missing pending chord in compact 80x24 bottom bar: {compact_row:?}"
    );
}

#[test]
fn french_narrow_60_and_36_cols_preserve_connection_and_pending_chord() {
    let _locale = TestLocaleGuard::set("fr");
    let state = busy_room_state(
        "reunion-hebdomadaire-architecture-plateforme-infomaniak",
        ConnectionState::Disconnected,
    );

    // Minimum supported terminal size (60x16): full-width strip (transparent/NO_COLOR) & compact surface bar.
    let line_60 = build_status_strip_line(&state, 60);
    assert!(
        line_60.width() <= 60,
        "width {} exceeded 60 cells",
        line_60.width()
    );
    let strip_60 = render_strip_only(&state, 60);
    assert!(
        strip_60.contains('○'),
        "missing disconnected dot: {strip_60:?}"
    );
    assert!(
        strip_60.contains("Déconnecté"),
        "missing connection label at 60 cols: {strip_60:?}"
    );
    assert!(
        strip_60.contains("Touches : g…"),
        "pending chord clipped at 60 cols: {strip_60:?}"
    );
    let compact_60 = render_full_frame_row(&state, 60, 16, 15);
    assert!(
        compact_60.contains('○') && compact_60.contains("Touches : g…"),
        "compact 60x16 bottom bar missing dot or pending chord: {compact_60:?}"
    );

    // Extreme narrow strip (36 cols): critical badges encroach on room reservation without overflow.
    let line_36 = build_status_strip_line(&state, 36);
    assert!(
        line_36.width() <= 36,
        "width {} exceeded 36 cells",
        line_36.width()
    );
    let strip_36 = render_strip_only(&state, 36);
    assert!(
        strip_36.contains("Déconnecté"),
        "missing connection label at 36 cols: {strip_36:?}"
    );
    assert!(
        strip_36.contains("Touches : g…"),
        "pending chord clipped at 36 cols: {strip_36:?}"
    );
}

#[test]
fn wide_120_cols_keeps_all_french_badges_visible() {
    let _locale = TestLocaleGuard::set("fr");
    let state = busy_room_state(
        "reunion-hebdomadaire-architecture-plateforme",
        ConnectionState::Connected,
    );

    let line = build_status_strip_line(&state, 120);
    assert!(
        line.width() <= 120,
        "width {} exceeded 120 cells",
        line.width()
    );

    let row = render_strip_only(&state, 120);
    assert_in_order(
        &row,
        &[
            "●",
            "# reunion-",
            "Micro coupé",
            "Cam coupée",
            "Main levée",
            "Vidéo masquée",
            "Touches : g…",
        ],
    );
}

#[test]
fn unicode_and_emoji_room_name_respects_display_width_at_80_cols() {
    let _locale = TestLocaleGuard::set("fr");
    let state = busy_room_state(
        "🚀-réunion-équipe-🎉-standup-hebdomadaire-très-long",
        ConnectionState::Connected,
    );

    let line = build_status_strip_line(&state, 80);
    assert!(
        line.width() <= 80,
        "emoji room strip width {} exceeded 80 cells",
        line.width()
    );
    let strip = render_strip_only(&state, 80);
    assert!(
        strip.contains("Touches : g…"),
        "pending chord clipped with emoji room name: {strip:?}"
    );
    assert!(strip.contains('🚀'), "missing room prefix emoji: {strip:?}");
}

#[test]
fn subject_and_from_chat_render_cleanly_at_80x24() -> Result<(), Box<dyn std::error::Error>> {
    use ratatui::{Terminal, backend::TestBackend};

    let _locale = TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
    state.launch.initial_subject = Some("#equipe".to_owned());
    state.launch.from_chat = true;
    state.begin_room_join("opaque-room-slug-123".to_owned());
    state.connection = ConnectionState::Connected;

    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;
    terminal.draw(|frame| crate::ui::room::render(frame, frame.area(), &state))?;
    let buf = terminal.backend().buffer();
    let mut rendered = String::new();
    for y in 0..24 {
        for x in 0..80 {
            rendered.push_str(buf[(x, y)].symbol());
        }
        rendered.push('\n');
    }
    assert!(
        rendered.contains("#equipe"),
        "expected --subject title in room header/footer:\n{rendered}"
    );
    assert!(
        !rendered.contains("# #equipe"),
        "must not double-prefix # on subject:\n{rendered}"
    );
    assert!(
        rendered.contains("← kerm-chat"),
        "expected --from-chat badge at 80x24:\n{rendered}"
    );

    // Leaving the room clears the one-shot subject for subsequent joins.
    state.reset_room();
    state.begin_room_join("standup-dev".to_owned());
    assert_eq!(state.room_display_title("—"), "standup-dev");
    assert_eq!(state.room_header_label("—"), "# standup-dev");
    Ok(())
}

fn assert_from_chat_frame(
    state: &AppState,
    size: (u16, u16),
    locale: &str,
    expected: (&str, &str, &str),
) {
    let (width, height) = size;
    let (expected_hint, expected_help, unexpected_quit) = expected;
    let header_y = kerm_tui::header_height(height, &state.theme) / 2;
    let top_row = render_full_frame_row(state, width, height, header_y);
    let bottom_row = render_full_frame_row(state, width, height, height - 1);

    assert!(
        top_row.contains("← kerm-chat"),
        "[{locale} {width}x{height}] expected ← kerm-chat in top-left header: {top_row:?}"
    );
    assert!(
        !top_row.contains("01a24c51") && !bottom_row.contains("01a24c51"),
        "[{locale} {width}x{height}] raw UUID leaked: {top_row:?} | {bottom_row:?}"
    );
    assert!(
        top_row.contains("Sébastien Mischler"),
        "[{locale} {width}x{height}] expected subject in room header: {top_row:?}"
    );
    assert!(
        !top_row.contains("# Sébastien") && !bottom_row.contains("# Sébastien"),
        "[{locale} {width}x{height}] must not prepend `# ` to --subject: {top_row:?} | {bottom_row:?}"
    );
    assert!(
        top_row.contains(expected_hint),
        "[{locale} {width}x{height}] expected return hint {expected_hint:?}: {top_row:?}"
    );
    assert!(
        bottom_row.contains(expected_help) && !bottom_row.contains(unexpected_quit),
        "[{locale} {width}x{height}] expected {expected_help:?} (not {unexpected_quit:?}): {bottom_row:?}"
    );
}

#[test]
fn from_chat_dm_subject_hides_uuid_and_shows_return_hints_at_80x24_and_120x36() {
    const UUID_ROOM: &str = "01a24c51-8001-717c-9d46-f1514a028b70";

    for (locale, expected) in [
        (
            "en",
            (
                "← Back to kerm-chat (Ctrl+C)",
                "Ctrl+C Back to kerm-chat",
                "Ctrl+C Quit",
            ),
        ),
        (
            "fr",
            (
                "← Retour kerm-chat (Ctrl+C)",
                "Ctrl+C Retour kerm-chat",
                "Ctrl+C Quitter",
            ),
        ),
    ] {
        let _locale = TestLocaleGuard::set(locale);
        let mut state = AppState::new(ThemePreset::Kerm, "Alice".to_owned(), Vec::new());
        state.launch.initial_subject = Some("Sébastien Mischler".to_owned());
        state.launch.from_chat = true;
        let _ = state.begin_room_join(UUID_ROOM.to_owned());
        state.connection = ConnectionState::Connected;

        assert_from_chat_frame(&state, (80, 24), locale, expected);
        assert_from_chat_frame(&state, (120, 36), locale, expected);
    }
}
