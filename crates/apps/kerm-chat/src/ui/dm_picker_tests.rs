//! Deterministic `TestBackend` render tests for `Overlay::DmPicker` and Quick Switcher `New DM`.

use kerm_chat_api::models::user::{PresenceState, User};
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend};
use uuid::Uuid;

use crate::{
    state::{AppState, DmPickerState, LoadStatus, Overlay, QuickSwitcherState},
    ui::draw,
};

fn render_checked_modal(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<String, std::convert::Infallible> {
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| draw(frame, state))?;
    let buf = terminal.backend().buffer();
    let modal = state.layout.get().overlay_modal;
    let right_x = modal.x + modal.width - 1;
    if state.theme.has_elevated_surface()
        && let Some(expected_bg) = state.theme.surface_elevated
    {
        for y in modal.y..modal.bottom() {
            assert_eq!(buf[(modal.x, y)].symbol(), "┃");
            assert_eq!(buf[(modal.x, y)].bg, expected_bg);
            assert_eq!(buf[(right_x, y)].bg, expected_bg);
        }
    } else {
        assert_eq!(buf[(right_x, modal.y)].symbol(), "╮");
        assert_eq!(buf[(right_x, modal.y + modal.height - 1)].symbol(), "╯");
        for y in (modal.y + 1)..(modal.y + modal.height - 1) {
            assert_eq!(buf[(right_x, y)].symbol(), "│");
        }
    }
    let text = (0..height)
        .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(text)
}

fn fixture_user(id: Uuid, username: &str, nick: &str) -> User {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "username": username,
        "nickname": nick
    }))
    .unwrap_or_else(|e| unreachable!("{e}"))
}

fn sample_state() -> AppState {
    let mut state = AppState::new(ThemePreset::Charm);
    let (me_id, alice_id, bob_id) = (
        Uuid::from_u128(10),
        Uuid::from_u128(11),
        Uuid::from_u128(12),
    );
    state.load_status = LoadStatus::Ready;
    let me_json = format!(r#"{{"id":"{me_id}","user_id":1,"username":"me"}}"#);
    state.me = Some(serde_json::from_str(&me_json).unwrap_or_else(|e| unreachable!("{e}")));
    let ch_id = Uuid::from_u128(100);
    let team_id = Uuid::from_u128(1);
    let dm_json = format!(
        r#"{{"id":"{ch_id}","team_id":"{team_id}","type":"D","display_name":"","name":"{me_id}__{alice_id}"}}"#
    );
    state.channels = vec![serde_json::from_str(&dm_json).unwrap_or_else(|e| unreachable!("{e}"))];
    state.insert_users([
        fixture_user(alice_id, "alice", "Alice Martin"),
        fixture_user(bob_id, "bob", "\x1b]52;c;ZGF0YQ==\x07Bob Ross"),
    ]);
    state.statuses.insert(alice_id, PresenceState::Online);
    state.statuses.insert(bob_id, PresenceState::Away);
    state.rebuild_sidebar();
    state
}

fn open_dm_picker(state: &mut AppState, query: &str, loading: bool, request_id: u64) {
    state.open_overlay(Overlay::DmPicker(Box::new(DmPickerState {
        query: query.to_owned(),
        loading,
        request_id,
        ..DmPickerState::default()
    })));
}

#[test]
fn dm_picker_renders_loading_and_empty_states_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = sample_state();
    state.users.clear();

    open_dm_picker(&mut state, "", true, 1);
    for (w, h) in [(80, 24), (120, 36)] {
        let rendered = render_checked_modal(&state, w, h)?;
        assert!(
            rendered.contains("Searching users"),
            "missing loading at {w}x{h}"
        );
    }

    open_dm_picker(&mut state, "zzz", false, 2);
    for (w, h) in [(80, 24), (120, 36)] {
        let rendered = render_checked_modal(&state, w, h)?;
        assert!(
            rendered.contains("No matching user"),
            "missing empty at {w}x{h}"
        );
    }
    Ok(())
}

#[test]
fn dm_picker_renders_populated_sanitized_rows_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = sample_state();
    open_dm_picker(&mut state, "", false, 3);
    for (w, h) in [(80, 24), (120, 36)] {
        let rendered = render_checked_modal(&state, w, h)?;
        assert!(rendered.contains("Alice"));
        assert!(rendered.contains("Bob"));
        assert!(rendered.contains("New DM"));
        assert!(!rendered.contains('\x1b'));
        assert!(!rendered.contains('\x07'));
    }
    Ok(())
}

#[test]
fn quick_switcher_renders_new_dm_badge_at_80x24_and_120x36() -> Result<(), std::convert::Infallible>
{
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = sample_state();
    state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState {
        query: "bob".to_owned(),
        ..QuickSwitcherState::default()
    }));
    for (w, h) in [(80, 24), (120, 36)] {
        let rendered = render_checked_modal(&state, w, h)?;
        assert!(rendered.contains("Bob"));
        assert!(rendered.contains("New DM"));
    }
    Ok(())
}

fn render_screen(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<String, std::convert::Infallible> {
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| draw(frame, state))?;
    let buf = terminal.backend().buffer();
    Ok((0..height)
        .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n"))
}

#[test]
fn self_dm_renders_localized_suffix_in_sidebar_header_switcher_and_dm_picker()
-> Result<(), std::convert::Infallible> {
    let mut state = sample_state();
    let me_id = Uuid::from_u128(10);
    let self_dm_id = Uuid::from_u128(105);
    let team_id = Uuid::from_u128(1);
    let self_dm_json = format!(
        r#"{{"id":"{self_dm_id}","team_id":"{team_id}","type":"D","display_name":"","name":"{me_id}__{me_id}"}}"#
    );
    state
        .channels
        .push(serde_json::from_str(&self_dm_json).unwrap_or_else(|e| unreachable!("{e}")));
    state.insert_users([fixture_user(me_id, "me", "Me")]);
    state.active_channel_id = Some(self_dm_id);
    state.rebuild_sidebar();

    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let screen = render_screen(&state, 120, 36)?;
    assert!(
        screen.contains("Me (you)"),
        "expected Self-DM suffix (you) in sidebar/header"
    );

    state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState {
        query: "me".to_owned(),
        ..QuickSwitcherState::default()
    }));
    let sw = render_checked_modal(&state, 80, 24)?;
    assert!(sw.contains("(you)"), "missing (you) in switcher");

    open_dm_picker(&mut state, "me", false, 9);
    let picker = render_checked_modal(&state, 80, 24)?;
    assert!(picker.contains("(you)"), "missing (you) in dm picker");
    state.dismiss_overlay();
    Ok(())
}

#[test]
fn deactivated_dm_renders_read_only_indicator_in_channel_and_thread_composers()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = sample_state();
    let me_id = Uuid::from_u128(10);
    let gone_id = Uuid::from_u128(44);
    let dm_gone_id = Uuid::from_u128(144);
    let team_id = Uuid::from_u128(1);
    let dm_json = format!(
        r#"{{"id":"{dm_gone_id}","team_id":"{team_id}","type":"D","display_name":"","name":"{me_id}__{gone_id}"}}"#
    );
    let gone_user: User = serde_json::from_value(serde_json::json!({
        "id": gone_id,
        "username": "gone",
        "nickname": "Gone User",
        "delete_at": 1_700_000_000_000_u64,
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));
    state
        .channels
        .push(serde_json::from_str(&dm_json).unwrap_or_else(|e| unreachable!("{e}")));
    state.insert_users([gone_user]);
    state.active_channel_id = Some(dm_gone_id);
    state.rebuild_sidebar();
    state.sync_composer_placeholder();

    let channel_screen = render_screen(&state, 120, 36)?;
    assert!(channel_screen.contains("Read-only"));
    assert!(channel_screen.contains("Messaging disabled"));

    let root: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(601),
        "channel_id": dm_gone_id,
        "user_id": gone_id,
        "message": "goodbye",
        "create_at": 1_000_u64,
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));
    state.open_thread(dm_gone_id, root);

    let thread_screen = render_screen(&state, 120, 36)?;
    assert!(thread_screen.matches("Read-only").count() >= 2);
    Ok(())
}

#[test]
fn dm_picker_renders_group_rows_multi_select_chips_and_limit_notice_at_80x24_and_120x36()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = sample_state();
    let (alice_id, bob_id) = (Uuid::from_u128(11), Uuid::from_u128(12));
    let gm_id = Uuid::from_u128(200);
    let team_id = Uuid::from_u128(1);
    let gm_json = format!(
        r#"{{"id":"{gm_id}","team_id":"{team_id}","type":"G","display_name":"alice, bob","name":"gm-hash","last_post_at":500}}"#
    );
    state
        .channels
        .push(serde_json::from_str(&gm_json).unwrap_or_else(|e| unreachable!("{e}")));
    state.rebuild_sidebar();

    // 0-selected: shows users + existing GM row with Group tag.
    open_dm_picker(&mut state, "", false, 10);
    for (w, h) in [(80, 24), (120, 36)] {
        let rendered = render_checked_modal(&state, w, h)?;
        assert!(
            rendered.contains("Direct / Group Message"),
            "title at {w}x{h}"
        );
        assert!(rendered.contains("alice, bob"), "GM row at {w}x{h}");
        assert!(rendered.contains("Group"), "Group tag at {w}x{h}");
    }

    // 2 selected peers + inline limit notice: chip bar, (2/7) title, Create GM (3) footer, notice.
    state.open_overlay(Overlay::DmPicker(Box::new(DmPickerState {
        selected_peers: vec![alice_id, bob_id],
        limit_notice: Some("Maximum 7 other users in a group message.".to_owned()),
        ..DmPickerState::default()
    })));
    for (w, h) in [(80, 24), (120, 36)] {
        let rendered = render_checked_modal(&state, w, h)?;
        assert!(rendered.contains("(2/7)"), "title count at {w}x{h}");
        assert!(rendered.contains("[× alice]"), "alice chip at {w}x{h}");
        assert!(rendered.contains("[× bob]"), "bob chip at {w}x{h}");
        assert!(rendered.contains("✓"), "checked badge at {w}x{h}");
        assert!(rendered.contains("Create GM (3)"), "GM footer at {w}x{h}");
        assert!(rendered.contains("Maximum 7"), "limit notice at {w}x{h}");
    }
    Ok(())
}
