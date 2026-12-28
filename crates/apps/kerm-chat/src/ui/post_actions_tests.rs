//! Deterministic `TestBackend` UI tests for post-action help bar hints and `/help` modal.

use kerm_chat_api::models::{
    channel::Channel,
    post::{EPHEMERAL_POST_TYPE, Post},
};
use kerm_tui::ThemePreset;
use serde_json::json;
use uuid::Uuid;

use crate::{
    state::{AppState, FocusPane, LoadStatus, MainView, Overlay},
    test_helpers::render_app_to_string as render_to_string,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn seeded_state() -> Result<(AppState, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"general","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    Ok((state, ch_id))
}

#[test]
fn help_bar_shows_unread_and_link_only_for_regular_posts_and_threads_list() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id) = seeded_state()?;
    let regular: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(1),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(10),
        "message": "Regular post",
        "create_at": 1_765_026_000_000_u64,
    }))?;
    let ephemeral: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(2),
        "channel_id": ch_id,
        "user_id": Uuid::nil(),
        "message": "Ephemeral notice",
        "type": EPHEMERAL_POST_TYPE,
        "create_at": 1_765_026_060_000_u64,
    }))?;
    state.stream.buffer.posts = vec![regular.clone(), ephemeral.clone()];
    state.focus = FocusPane::Messages;

    state.stream.selected_post_id = Some(regular.id);
    let regular_120 = render_to_string(&state, 120, 36)?;
    let help_120 = regular_120.lines().last().unwrap_or("");
    assert!(
        help_120.contains("U Unread"),
        "missing U Unread: {help_120}"
    );
    assert!(help_120.contains("K Link"), "missing K Link: {help_120}");
    assert!(
        !help_120.contains("I ID"),
        "CopyPostId should stay out of compact bottom help bar: {help_120}"
    );
    let regular_80 = render_to_string(&state, 80, 24)?;
    let help_80 = regular_80.lines().last().unwrap_or("");
    assert!(
        help_80.contains("/?"),
        "80x24 help bar must keep /?: {help_80}"
    );

    state.stream.selected_post_id = Some(ephemeral.id);
    let eph_120 = render_to_string(&state, 120, 36)?;
    let eph_help = eph_120.lines().last().unwrap_or("");
    assert!(
        !eph_help.contains("U Unread") && !eph_help.contains("K Link"),
        "ephemeral post must hide U/K hints: {eph_help}"
    );
    Ok(())
}

#[test]
fn threads_list_help_bar_shows_copy_link_hint() -> TestResult {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _ch_id) = seeded_state()?;
    state.main_view = MainView::Threads;
    state.focus = FocusPane::ThreadsList;
    let threads_120 = render_to_string(&state, 120, 36)?;
    let threads_help = threads_120.lines().last().unwrap_or("");
    assert!(
        threads_help.contains("K Link"),
        "ThreadsList help bar must show K Link: {threads_help}"
    );
    Ok(())
}

#[test]
fn help_modal_shows_mark_unread_permalink_and_post_id_at_80x24() -> TestResult {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state.overlay = Overlay::Help;

    for (locale, msg_label, extra_label) in [
        (
            "en",
            "Thread·Edit/Del/React/Copy/Save/Pin/Rem/Ack",
            "Fwd/Mv/Jmp/Unr/Lnk/ID/V·DM·?",
        ),
        (
            "fr",
            "Thread·Édit/Supp/Réag/Cop/Sauv/Ép/Rap/Ack",
            "Tf/Dp/Alr/NL/Lien/ID/V·DM·?",
        ),
    ] {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        let out = render_to_string(&state, 80, 24)?;
        assert!(
            out.contains("e/d/r/y/b/P/m") && out.contains(msg_label),
            "missing primary message actions row in /help modal ({locale}):\n{out}"
        );
        assert!(
            out.contains("F/W/g/U/K/I") && out.contains(extra_label),
            "missing F/W/g/U/K/I row in /help modal ({locale}):\n{out}"
        );
        state.help_scroll = state.layout.get().overlay_max_scroll;
        let bottom = render_to_string(&state, 80, 24)?;
        state.help_scroll = 0;
        assert!(
            bottom.contains("/quit | /q"),
            "missing /quit | /q in /help modal ({locale}):\n{bottom}"
        );
    }
    Ok(())
}
