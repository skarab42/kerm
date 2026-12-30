//! Deterministic `TestBackend` UI tests for `/browse` modal, Public Channel Preview Mode, and
//! Quick Switcher unjoined public channel `Join` rows at `80×24` and `120×36`.

use kerm_chat_api::models::channel::ChannelType;
use kerm_chat_core::channel_lifecycle::BrowseChannelFilter;
use ratatui::{Terminal, backend::TestBackend};

use super::draw;
use crate::{
    action::browse_channels_tests::{fixture_channel, seeded_browse_state},
    state::{AppState, BrowseChannelsModalState, FocusPane, Overlay, QuickSwitcherState},
};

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
fn browse_channels_modal_renders_loading_error_and_empty_states()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_browse_state();

    state.open_overlay(Overlay::BrowseChannels(Box::new(
        BrowseChannelsModalState {
            loading: true,
            ..BrowseChannelsModalState::default()
        },
    )));
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_screen(&state, w, h)?;
        assert!(out.contains("Browse Channels"));
        assert!(out.contains("Loading channels..."));
    }

    state.open_overlay(Overlay::BrowseChannels(Box::new(
        BrowseChannelsModalState {
            error: Some("Network error".to_owned()),
            ..BrowseChannelsModalState::default()
        },
    )));
    for (w, h) in [(80, 24), (120, 36)] {
        assert!(render_screen(&state, w, h)?.contains("Network error"));
    }

    state.open_overlay(Overlay::BrowseChannels(Box::default()));
    for (w, h) in [(80, 24), (120, 36)] {
        assert!(render_screen(&state, w, h)?.contains("No matching channels."));
    }
    Ok(())
}

#[test]
fn browse_channels_modal_renders_filtered_results_and_hide_joined_toggle()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, mut announcements) = seeded_browse_state();
    announcements.purpose = Some("Company updates".to_owned());
    let mut archived = fixture_channel(102, ChannelType::Public, "legacy", "Legacy");
    archived.delete_at = 1_700_000_000_000;

    state.open_overlay(Overlay::BrowseChannels(Box::new(
        BrowseChannelsModalState {
            filter: BrowseChannelFilter::All,
            hide_joined: false,
            channels: vec![general.clone(), announcements.clone(), archived.clone()],
            ..BrowseChannelsModalState::default()
        },
    )));
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_screen(&state, w, h)?;
        assert!(out.contains("Announcements"));
        assert!(out.contains("Company updates"));
        assert!(out.contains("General"));
        assert!(out.contains("Joined"));
        assert!(out.contains("[ ]"));
    }

    state.open_overlay(Overlay::BrowseChannels(Box::new(
        BrowseChannelsModalState {
            filter: BrowseChannelFilter::All,
            hide_joined: true,
            channels: vec![general, announcements, archived],
            ..BrowseChannelsModalState::default()
        },
    )));
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_screen(&state, w, h)?;
        assert!(out.contains("Announcements"));
        assert!(out.contains("[x]"));
        assert!(!out.contains("Joined"));
    }
    Ok(())
}

#[test]
fn public_channel_preview_renders_header_badge_banner_and_joining_spinner()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_browse_state();
    let mut preview = fixture_channel(200, ChannelType::Public, "design-reviews", "Design Reviews");
    preview.header = Some("Weekly critiques".to_owned());
    state.preview_channel = Some(preview.clone());
    state.active_channel_id = Some(preview.id);
    state.focus = FocusPane::Composer;

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_screen(&state, w, h)?;
        assert!(out.contains("Design Reviews"));
        assert!(out.contains("Preview"));
        assert!(out.contains("Previewing #Design Reviews"));
        assert!(out.contains("↵ Join channel"));
        assert!(out.contains("┃"));
    }

    state.joining_channel_id = Some(preview.id);
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_screen(&state, w, h)?;
        assert!(out.contains("Joining #Design Reviews…"));
    }
    Ok(())
}

#[test]
fn quick_switcher_renders_unjoined_public_channel_with_join_tag()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, _) = seeded_browse_state();
    let unjoined = fixture_channel(300, ChannelType::Public, "platform-ops", "Platform Ops");
    state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState {
        query: "plat".to_owned(),
        unjoined_channels: vec![unjoined],
        ..QuickSwitcherState::default()
    }));

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_screen(&state, w, h)?;
        assert!(out.contains("Platform Ops"));
        assert!(out.contains("Join"));
    }
    Ok(())
}

#[test]
fn thread_pane_in_preview_renders_join_banner_at_80x24() -> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, preview) = seeded_browse_state();
    let root: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": uuid::Uuid::from_u128(950),
        "channel_id": preview.id,
        "user_id": uuid::Uuid::from_u128(10),
        "message": "Preview thread root",
        "create_at": 5_000,
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));
    state.preview_channel = Some(preview.clone());
    state.active_channel_id = Some(preview.id);
    state.open_thread(preview.id, root);

    let out = render_screen(&state, 80, 24)?;
    assert!(out.contains("Previewing #Announcements"));
    assert!(out.contains("↵ Join channel"));
    assert!(!out.contains("Reply to thread"));
    Ok(())
}

#[test]
fn preview_banner_and_read_only_toast_reflect_custom_composer_send_override()
-> Result<(), std::convert::Infallible> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _, preview) = seeded_browse_state();
    state.keymap = crate::keymap::ChatKeymap::load(
        kerm_tui::KeymapPreset::Default,
        &kerm_tui::KeymapFile::parse_toml("[chat.composer]\nsend = [\"Ctrl+Enter\"]\n"),
    );
    state.preview_channel = Some(preview.clone());
    state.active_channel_id = Some(preview.id);
    state.focus = FocusPane::Composer;

    let out = render_screen(&state, 100, 24)?;
    assert!(
        out.contains("Ctrl+↵ Join channel"),
        "preview banner must reflect [chat.composer] send override:\n{out}"
    );

    // Triggering a mutating action in preview mode surfaces the read-only toast with Ctrl+↵.
    state.focus = FocusPane::Messages;
    let _ = crate::action::reduce(
        &mut state,
        crate::action::Action::Key(kerm_tui::event::KeyEvent::new(
            kerm_tui::event::KeyCode::Char('r'),
            kerm_tui::event::Modifiers::NONE,
        )),
    );
    let toast_out = render_screen(&state, 100, 24)?;
    assert!(
        toast_out.contains("press Ctrl+↵ to join this channel"),
        "read-only preview toast must reflect [chat.composer] send override:\n{toast_out}"
    );
    Ok(())
}
