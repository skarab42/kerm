//! `TestBackend` rendering tests for the `kerm-chat` TUI.

use kerm_chat_api::models::{channel::Channel, post::Post};
use kerm_tui::ThemePreset;
use ratatui::{Terminal, backend::TestBackend};
use uuid::Uuid;

use super::draw;
use crate::state::{AppState, FocusPane, LoadStatus, Overlay, PaginationState, QuickSwitcherState};

fn render_to_string(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<String, std::convert::Infallible> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| draw(frame, state))?;
    Ok((0..height)
        .map(|y| {
            (0..width)
                .map(|x| terminal.backend().buffer()[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn make_post(
    id: u128,
    channel_id: Uuid,
    message: &str,
    create_at: u64,
) -> Result<Post, serde_json::Error> {
    let json = serde_json::json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(99),
        "message": message,
        "create_at": create_at,
    });
    serde_json::from_value(json)
}

#[test]
fn wrapped_messages_keep_newest_tail_visible_and_strip_ansi_escapes()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"general\u001b[2J","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();

    let long_body = "word ".repeat(45);
    state.stream.buffer.posts = vec![
        make_post(1, ch_id, &long_body, 1_765_026_000_000)?,
        make_post(2, ch_id, &long_body, 1_765_026_010_000)?,
        make_post(3, ch_id, &long_body, 1_765_026_020_000)?,
        make_post(
            4,
            ch_id,
            &format!("\x1b]52;c;ZGF0YQ==\x07{long_body}FINAL_TAIL_MARKER"),
            1_765_026_030_000,
        )?,
    ];
    state.stream.posts_revision = 2;

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("FINAL_TAIL_MARKER"));
    assert!(!out.contains('\x1b'));
    assert!(!out.contains('\x07'));
    assert!(state.stream.last_max_scroll.get() > 0);
    Ok(())
}

#[test]
fn error_toast_wraps_and_help_bar_is_pane_aware_on_80x24() -> Result<(), Box<dyn std::error::Error>>
{
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state.set_error("Network error: unable to reach kchat.infomaniak.com.".to_owned());
    state.focus = FocusPane::Sidebar;

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("kchat.infomaniak.com"));
    assert!(out.contains("Esc Dismiss"));
    assert!(out.contains("Ctrl+K"));
    assert!(out.contains("↑/↓"));
    assert!(out.contains("/?"));
    assert!(!out.contains("Shift+↵"));
    Ok(())
}

#[test]
fn help_and_quick_switcher_modals_render_cleanly_on_80x24() -> Result<(), Box<dyn std::error::Error>>
{
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    state.channels = vec![ch];
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();

    state.overlay = Overlay::Help;
    let help_out = crate::test_helpers::render_full_help_modal(&mut state, 80, 24)?;
    assert!(help_out.contains("/join"));
    assert!(help_out.contains("Ctrl+K"));

    state.overlay = Overlay::QuickSwitcher(QuickSwitcherState {
        query: "gen".to_owned(),
        ..QuickSwitcherState::default()
    });
    let sw_out = render_to_string(&state, 80, 24)?;
    assert!(sw_out.contains("Quick Switcher"));
    assert!(sw_out.contains("General"));

    state.overlay = Overlay::ThemePicker(crate::state::ThemePickerState::open(
        "kerm",
        &state.theme_registry,
    ));
    let theme_out = render_to_string(&state, 80, 24)?;
    assert!(theme_out.contains("kerm"));
    assert!(theme_out.contains("kerm-light"));
    assert!(theme_out.contains("laurent"));
    assert!(theme_out.contains("(dark)"));
    assert!(theme_out.contains("(light)"));

    state.overlay = Overlay::ThemePicker(crate::state::ThemePickerState::open(
        "catppuccin-mocha",
        &state.theme_registry,
    ));
    let catppuccin_out = render_to_string(&state, 80, 24)?;
    assert!(catppuccin_out.contains("catppuccin-mocha"));
    assert!(catppuccin_out.contains("catppuccin-latte"));

    state.overlay = Overlay::StatusPicker(crate::state::StatusPickerState::open(None));
    let status_out = render_to_string(&state, 80, 24)?;
    assert!(status_out.contains("●"));
    assert!(status_out.contains("◐"));
    assert!(status_out.contains("○"));
    Ok(())
}

#[test]
fn messages_focus_highlights_header_rule() -> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    state.stream.buffer.posts = vec![make_post(1, ch_id, "hello", 1_765_026_000_000)?];
    state.stream.posts_revision = 2;

    state.focus = FocusPane::Messages;
    // Surface-enabled themes omit horizontal header rules (relying on surface_input + accent title).
    let surface_out = render_to_string(&state, 80, 24)?;
    assert!(!surface_out.contains('━'));

    // Transparent / NO_COLOR fallback keeps the focused `━` header rule.
    state.theme = kerm_tui::Theme::monochrome();
    let mono_out = render_to_string(&state, 80, 24)?;
    assert!(mono_out.contains('━'));
    Ok(())
}

#[test]
fn top_stream_divider_shows_loading_older_and_plan_limit_when_exhausted()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    state.stream.buffer.posts = vec![make_post(1, ch_id, "hello", 1_765_026_000_000)?];

    state.has_limitation = true;
    state.pagination = PaginationState::Loading;
    state.stream.posts_revision = 2;
    let loading_out = render_to_string(&state, 80, 24)?;
    assert!(loading_out.contains("older") || loading_out.contains("précédents"));

    state.pagination = PaginationState::Exhausted;
    state.stream.posts_revision = 3;
    let limit_out = render_to_string(&state, 80, 24)?;
    assert!(limit_out.contains("kSuite"));
    Ok(())
}

#[test]
fn composer_placeholder_and_slash_autocomplete_strip_escape_sequences()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"\u001b]52;c;ZGF0YQ==\u0007evil","name":"chan\u001b[2J"}"#,
    )?;
    state.active_channel_id = Some(ch.id);
    state.channels = vec![ch];
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    state.sync_composer_placeholder();

    let out = render_to_string(&state, 80, 24)?;
    assert!(!out.contains('\x1b'));
    assert!(!out.contains('\x07'));

    state.replace_composer_text("/join ");
    let completions = state.slash_completions_for(&state.composer);
    assert_eq!(completions.len(), 1);
    assert!(completions.iter().all(|c| !c.insert.contains('\x1b')));
    Ok(())
}

#[test]
fn help_modal_fits_all_commands_on_80x24_in_en_and_fr() -> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state.overlay = Overlay::Help;

    for locale in ["en", "fr"] {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        let combined = crate::test_helpers::render_full_help_modal(&mut state, 80, 24)?;
        assert!(
            combined.contains("/mute | /unmute"),
            "missing /mute | /unmute in locale {locale}"
        );
        assert!(
            combined.contains("Esc Close") || combined.contains("Esc Fermer"),
            "missing close footer in locale {locale}"
        );
        assert!(
            combined.contains("/help | /?"),
            "missing /help in locale {locale}"
        );
        assert!(
            combined.contains("/quit | /q"),
            "missing /quit after scroll in locale {locale}"
        );
        state.help_scroll = 0;
        let _ = render_to_string(&state, 120, 36)?;
        state.help_scroll = state.layout.get().overlay_max_scroll;
        let wide = render_to_string(&state, 120, 36)?;
        assert!(
            wide.contains("/quit | /q"),
            "missing /quit at 120x36 in locale {locale}"
        );
    }
    Ok(())
}

#[test]
fn sidebar_and_quick_switcher_preserve_badges_on_long_names_and_root_counts()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"engineering-announcements-very-long","name":"eng","total_msg_count":10,"total_msg_count_root":5}"#,
    )?;
    let member: kerm_chat_api::models::channel::ChannelMember = serde_json::from_str(
        r#"{"channel_id":"550e8400-e29b-41d4-a716-446655440001","user_id":"550e8400-e29b-41d4-a716-446655440099","msg_count":10,"mention_count":0,"msg_count_root":2,"mention_count_root":3}"#,
    )?;
    state.members.insert(ch.id, member);
    state.channels = vec![ch];
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();

    let sidebar_out = render_to_string(&state, 80, 24)?;
    assert!(sidebar_out.contains("@3"));

    state.overlay = Overlay::QuickSwitcher(QuickSwitcherState::default());
    let switcher_out = render_to_string(&state, 80, 24)?;
    assert!(switcher_out.contains("@3"));
    Ok(())
}

#[test]
fn sidebar_and_switcher_ignore_thread_reply_only_unreads() -> Result<(), Box<dyn std::error::Error>>
{
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"Threads","name":"threads","total_msg_count":15,"total_msg_count_root":10}"#,
    )?;
    let member: kerm_chat_api::models::channel::ChannelMember = serde_json::from_str(
        r#"{"channel_id":"550e8400-e29b-41d4-a716-446655440001","user_id":"550e8400-e29b-41d4-a716-446655440099","last_viewed_at":1700000000000,"msg_count":10,"mention_count":2,"msg_count_root":10,"mention_count_root":0,"urgent_mention_count":0}"#,
    )?;
    state.members.insert(ch.id, member);
    state.channels = vec![ch];
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();

    assert!(!state.channel_entries[0].unread.has_unread);
    let sidebar_out = render_to_string(&state, 80, 24)?;
    assert!(
        !sidebar_out.contains("@2"),
        "unexpected mention badge: {sidebar_out}"
    );
    assert!(
        !sidebar_out
            .lines()
            .any(|line| line.contains("Threads") && line.contains('5')),
        "unexpected unread count badge on Threads row: {sidebar_out}"
    );

    state.overlay = Overlay::QuickSwitcher(QuickSwitcherState::default());
    let switcher_out = render_to_string(&state, 80, 24)?;
    assert!(
        !switcher_out.contains("@2"),
        "unexpected switcher mention badge: {switcher_out}"
    );
    assert!(
        !switcher_out
            .lines()
            .any(|line| line.contains("Threads") && line.contains('5')),
        "unexpected switcher unread count badge: {switcher_out}"
    );
    Ok(())
}

#[test]
fn connection_status_uses_distinct_glyph_and_localized_label_when_offline_or_reconnecting()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;

    state.connection_state = kerm_chat_rt::ConnectionState::Disconnected;
    let offline_out = render_to_string(&state, 80, 24)?;
    assert!(offline_out.contains('○'));
    assert!(offline_out.contains("Offline") || offline_out.contains("Hors ligne"));

    state.connection_state = kerm_chat_rt::ConnectionState::Reconnecting {
        attempt: 2,
        delay_secs: 4,
    };
    let reconn_out = render_to_string(&state, 80, 24)?;
    assert!(reconn_out.contains('◐'));
    assert!(reconn_out.contains("#2"));
    Ok(())
}

#[test]
fn inserting_missing_author_invalidates_render_cache() -> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    state.stream.buffer.posts = vec![make_post(1, ch_id, "hello", 1_765_026_000_000)?];
    state.stream.posts_revision = 2;

    let before = render_to_string(&state, 80, 24)?;
    assert!(!before.contains("Alice"));

    let alice: kerm_chat_api::models::user::User = serde_json::from_str(
        r#"{"id":"00000000-0000-0000-0000-000000000063","username":"alice","nickname":"Alice"}"#,
    )?;
    state.insert_users([alice]);

    let after = render_to_string(&state, 80, 24)?;
    assert!(after.contains("Alice"));
    Ok(())
}

#[test]
fn small_terminal_shows_resize_notice_in_en_and_fr() -> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;

    for (locale, expected) in [("en", "Terminal too small"), ("fr", "Terminal trop petit")] {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        let out = render_to_string(&state, 40, 10)?;
        assert!(
            out.contains(expected),
            "expected '{expected}' for locale {locale}"
        );
        assert!(out.contains("60×16"));
    }
    Ok(())
}

#[test]
fn transient_typing_banner_and_completions_never_shift_stream_height()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;

    let _ = render_to_string(&state, 80, 24)?;
    let baseline = state.layout.get().messages;

    let ch_id = Uuid::from_u128(10);
    state.active_channel_id = Some(ch_id);
    state.typing.record(
        kerm_chat_core::typing::TypingScope::channel(ch_id),
        Uuid::from_u128(1),
    );
    let _ = render_to_string(&state, 80, 24)?;
    assert_eq!(state.layout.get().messages, baseline);

    state.set_error("Network error: unable to reach kchat.infomaniak.com.".to_owned());
    let _ = render_to_string(&state, 80, 24)?;
    assert_eq!(state.layout.get().messages, baseline);

    state.replace_composer_text("/th");
    let _ = render_to_string(&state, 80, 24)?;
    assert_eq!(state.layout.get().messages, baseline);
    Ok(())
}

#[test]
fn scroll_badge_truncated_topic_and_help_cue_render_cleanly_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"general","name":"general","header":"Very long channel topic that should be cleanly truncated with an ellipsis on narrow widths"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    state.stream.scroll_from_bottom.set(12);

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("↑ 12l · End"));
    assert!(out.contains('…'));
    assert!(out.contains("/?"));
    Ok(())
}

#[test]
fn status_strip_prioritizes_connection_and_presence_on_long_names()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let server: kerm_chat_api::models::server::Server = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440010","team_id":"550e8400-e29b-41d4-a716-446655440000","display_name":"Super Long Enterprise Workspace Name","name":"super-long-ws"}"#,
    )?;
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"engineering-architecture-discussions","name":"eng"}"#,
    )?;
    let me: kerm_chat_api::models::user::CurrentUser = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440099","user_id":42,"username":"alice","first_name":"Alice","last_name":""}"#,
    )?;
    state.servers = vec![server];
    state.channels = vec![ch];
    state.active_channel_id = Some(state.channels[0].id);
    state.me = Some(me);
    state.load_status = LoadStatus::Ready;
    state.connection_state = kerm_chat_rt::ConnectionState::Reconnecting {
        attempt: 3,
        delay_secs: 8,
    };
    state.rebuild_sidebar();

    // Compact surface status strip prioritizes the connection alert (`#3`).
    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("#3"));

    // Full-width transparent / NO_COLOR status strip keeps both connection alert and own presence.
    state.theme = kerm_tui::Theme::monochrome();
    let mono_out = render_to_string(&state, 80, 24)?;
    assert!(mono_out.contains("#3"));
    assert!(mono_out.contains("alice"));
    Ok(())
}

#[test]
fn sidebar_inserts_spacer_between_sections_and_supports_light_theme_picker()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::KermLight);
    let public_ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let dm_ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440002","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"D","display_name":"Alice","name":"alice"}"#,
    )?;
    state.channels = vec![public_ch, dm_ch];
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();

    assert!(
        crate::ui::sidebar_visual_len(&state.sidebar_rows) > state.sidebar_rows.len(),
        "visual sidebar layout should include section spacers"
    );

    state.overlay = Overlay::ThemePicker(crate::state::ThemePickerState::open(
        "kerm-light",
        &state.theme_registry,
    ));
    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("kerm-light"));
    Ok(())
}

#[test]
fn composer_renders_ghost_text_and_workspace_picker_modal_renders_cleanly()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let server: kerm_chat_api::models::server::Server = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440010","team_id":"550e8400-e29b-41d4-a716-446655440000","display_name":"Acme Corp","name":"acme"}"#,
    )?;
    state.servers = vec![server];
    state.load_status = LoadStatus::Ready;
    state.replace_composer_text("/th");

    let ghost_out = render_to_string(&state, 80, 24)?;
    assert!(ghost_out.contains("/th"));
    assert!(ghost_out.contains("eme"));

    state.overlay = Overlay::WorkspacePicker(crate::state::WorkspacePickerState { selected: 0 });
    let ws_out = render_to_string(&state, 80, 24)?;
    assert!(ws_out.contains("Acme Corp"));
    assert!(ws_out.contains("acme"));
    Ok(())
}

#[test]
fn post_renders_edited_tag_grouped_reactions_and_selection_bar()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    let post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(501),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(99),
        "message": "Ship it!",
        "create_at": 1_765_026_000_000_u64,
        "edit_at": 1_765_026_050_000_u64,
        "metadata": {
            "reactions": [
                { "user_id": Uuid::from_u128(99), "post_id": Uuid::from_u128(501), "emoji_name": "rocket" },
                { "user_id": Uuid::from_u128(100), "post_id": Uuid::from_u128(501), "emoji_name": "rocket" }
            ]
        }
    }))?;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    state.stream.selected_post_id = Some(post.id);
    state.focus = FocusPane::Messages;
    state.stream.buffer.posts = vec![post];
    state.stream.posts_revision = 2;

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("(edited)") || out.contains("(édité)"));
    assert!(out.contains('🚀'));
    assert!(out.contains('2'));
    assert!(out.contains("┃"));
    Ok(())
}

#[test]
fn grouped_edited_post_keeps_edited_tag_without_layout_shift_or_header_artifacts()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"P","display_name":"Secret","name":"secret"}"#,
    )?;
    let ch_id = ch.id;
    let p1 = make_post(601, ch_id, "First :heart: msg", 1_765_026_000_000)?;
    let p2: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(602),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(99),
        "message": "Grouped edited msg",
        "create_at": 1_765_026_010_000_u64,
        "edit_at": 1_765_026_020_000_u64,
    }))?;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    state.stream.buffer.posts = vec![p1, p2.clone()];
    state.stream.posts_revision = 2;

    let backend = TestBackend::new(80, 24);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| draw(frame, &state))?;
    let baseline_lines = state.stream.render_cache.borrow().total_lines;

    // Selecting the grouped edited post must NOT shift total_lines and must still show (edited)
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(p2.id);
    state.stream.scroll_from_bottom.set(5);
    terminal.draw(|frame| draw(frame, &state))?;
    assert_eq!(
        state.stream.render_cache.borrow().total_lines,
        baseline_lines
    );

    // Scrolling back to 0 must cleanly remove the [End] badge from row 0 without stray ']'
    state.stream.scroll_from_bottom.set(0);
    terminal.draw(|frame| draw(frame, &state))?;
    let buf = terminal.backend().buffer();
    let row0: String = (0..80).map(|x| buf[(x, 0)].symbol()).collect();
    assert!(!row0.contains(']'), "stray ']' left in header: {row0}");
    let full: String = (0..24)
        .map(|y| (0..80).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(full.contains("(edited)") || full.contains("(édité)"));
    assert!(full.contains("❤️"));
    Ok(())
}

#[test]
fn editing_banner_and_delete_confirm_modal_render_cleanly_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state.editing_post = Some(crate::state::EditingPost {
        post_id: Uuid::from_u128(1),
        channel_id: Uuid::from_u128(2),
        in_thread: false,
    });

    let edit_out = render_to_string(&state, 80, 24)?;
    assert!(edit_out.contains('✎'));

    state.overlay = Overlay::DeleteConfirm(crate::state::DeleteConfirmState {
        post_id: Uuid::from_u128(1),
        channel_id: Uuid::from_u128(2),
        preview: "Hello world message to delete".to_owned(),
    });
    let del_out = render_to_string(&state, 80, 24)?;
    assert!(del_out.contains("Hello world message to delete"));
    assert!(del_out.contains("Esc "));
    Ok(())
}

#[test]
fn reaction_picker_modal_renders_presets_and_filtered_emojis_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state.overlay = Overlay::ReactionPicker(crate::state::ReactionPickerState {
        post_id: Uuid::from_u128(1),
        query: "rocket".to_owned(),
        selected: 0,
    });

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains(":rocket:"));
    assert!(out.contains('🚀'));
    Ok(())
}

#[test]
fn thread_panel_renders_split_on_wide_and_dedicated_on_narrow()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    let ch_id = Uuid::from_u128(10);
    let author_id = Uuid::from_u128(11);
    let root: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(20), "channel_id": ch_id, "user_id": author_id,
        "message": "channel root message", "create_at": 1_700_000_000_000_u64,
    }))?;
    let reply: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(21), "channel_id": ch_id, "user_id": author_id,
        "root_id": root.id, "message": "threaded reply body", "create_at": 1_700_000_005_000_u64,
    }))?;
    state.active_channel_id = Some(ch_id);
    state.stream.buffer.posts = vec![root.clone()];
    let req_id = state.open_thread(ch_id, root.clone());
    let mut map = std::collections::BTreeMap::new();
    map.insert(root.id, root.clone());
    map.insert(reply.id, reply.clone());
    state.apply_thread_posts(crate::state::LoadedThreadPage {
        channel_id: ch_id,
        root_post_id: root.id,
        request_id: req_id,
        is_older_page: false,
        posts: kerm_chat_api::models::post::PostList {
            order: vec![reply.id, root.id],
            posts: map,
            next_post_id: None,
            prev_post_id: None,
            has_next: false,
            has_limitation: false,
        },
        users: Vec::new(),
    });

    // Wide terminal (>= 110 cols): split panel renders both channel and thread side-by-side.
    let wide = render_to_string(&state, 120, 30)?;
    assert!(wide.contains("channel root message"));
    assert!(wide.contains("threaded reply body"));
    assert!(wide.contains("↳"));

    // Narrow terminal (< 110 cols): dedicated thread view with breadcrumb back hint.
    let narrow = render_to_string(&state, 80, 24)?;
    assert!(narrow.contains("←"));
    assert!(narrow.contains("threaded reply body"));
    Ok(())
}

#[test]
fn wrapped_message_continuation_lines_preserve_left_gutter_bar()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    let ch_id = Uuid::from_u128(10);
    let root: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(30), "channel_id": ch_id, "user_id": Uuid::from_u128(11),
        "message": "ceci est une reponse tres longue dans un thread qui doit passer a la ligne proprement",
        "create_at": 1_700_000_000_000_u64,
    }))?;
    state.active_channel_id = Some(ch_id);
    state.stream.buffer.posts = vec![root.clone()];
    state.open_thread(ch_id, root);

    let wide = render_to_string(&state, 110, 24)?;
    let wrapped_line = wide
        .lines()
        .find(|line| line.contains("proprement"))
        .ok_or("expected wrapped continuation line")?;
    // Every continuation line inside the thread panel must still have its `▎` left gutter bar.
    let thread_half = wrapped_line
        .rsplit_once('┃')
        .or_else(|| wrapped_line.rsplit_once('│'))
        .map_or(wrapped_line, |(_, rhs)| rhs);
    assert!(
        thread_half.contains('▎'),
        "expected gutter bar on wrapped continuation line: {thread_half:?}"
    );
    Ok(())
}

#[test]
fn collapsed_sidebar_section_renders_chevron_count_and_unread_badge()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general","total_msg_count":10,"total_msg_count_root":10}"#,
    )?;
    let member: kerm_chat_api::models::channel::ChannelMember = serde_json::from_str(
        r#"{"channel_id":"550e8400-e29b-41d4-a716-446655440001","user_id":"550e8400-e29b-41d4-a716-446655440099","msg_count":8,"msg_count_root":8,"mention_count":2,"mention_count_root":2}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.members.insert(member.channel_id, member);
    state.categories = serde_json::from_value(serde_json::json!([
        {"id": "ch_cat_1", "type": "channels", "display_name": "Channels", "channel_ids": [ch_id], "collapsed": true, "muted": false}
    ]))?;
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains('▸'));
    assert!(out.contains("(1)"));
    assert!(out.contains("@2"));
    assert!(!out.contains("General"));
    Ok(())
}

#[test]
fn custom_status_renders_in_status_strip_and_status_picker()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state.me = Some(serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440099","user_id":1,"username":"alice","props":{"customStatus":{"emoji":"rocket","text":"Deep work"}}}"#,
    )?);
    state.my_custom_status = state
        .me
        .as_ref()
        .map(kerm_chat_api::models::user::CurrentUser::custom_status)
        .transpose()?
        .flatten();

    state.connection_state = kerm_chat_rt::ConnectionState::Connected;
    let strip_out = render_to_string(&state, 120, 24)?;
    assert!(strip_out.contains('🚀'));
    assert!(strip_out.contains("Deep work"));

    state.overlay = Overlay::StatusPicker(crate::state::StatusPickerState::open(None));
    let picker_out = render_to_string(&state, 80, 24)?;
    assert!(picker_out.contains("Deep work"));
    assert!(picker_out.contains("x Clear custom"));
    Ok(())
}

#[test]
fn pending_attachment_chip_renders_in_transient_slot_without_shifting_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state
        .pending_attachments
        .push(kerm_chat_core::attachments::PendingAttachment::from_bytes(
            "capture.png".to_owned(),
            vec![0_u8; 2048],
        ));

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("capture.png"));
    assert!(out.contains("Esc Remove"));
    Ok(())
}

#[test]
fn opengraph_embed_card_and_media_help_hints_render_on_selected_post()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    let ch_id = Uuid::from_u128(1);
    let post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(601),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(2),
        "message": "Check https://github.com/ratatui/ratatui",
        "create_at": 1_700_000_000_000_u64,
        "metadata": {
            "files": [{ "id": "f-1", "name": "banner.png", "size": 2048, "mime_type": "image/png" }],
            "embeds": [{ "type": "opengraph", "url": "https://github.com/ratatui/ratatui", "data": { "title": "GitHub - ratatui/ratatui", "site_name": "GitHub", "images": [{ "url": "https://example.com/card.png" }] } }]
        }
    }))?;
    state.active_channel_id = Some(ch_id);
    state.stream.selected_post_id = Some(post.id);
    state.stream.buffer.posts = vec![post];
    state.stream.posts_revision = 2;
    state.focus = FocusPane::Messages;

    let out = render_to_string(&state, 120, 24)?;
    assert!(out.contains("banner.png"));
    assert!(out.contains("GitHub - ratatui/ratatui"));
    assert!(out.contains("o Open") || out.contains("o Ouvrir"));
    assert!(out.contains("s Save") || out.contains("s Sauver"));
    Ok(())
}

#[test]
fn media_preview_modal_and_custom_emoji_search_render_cleanly()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state
        .custom_emojis
        .push(kerm_chat_api::models::emoji::CustomEmoji {
            id: "em-1".to_owned(),
            name: "partyparrot".to_owned(),
        });

    let found = crate::state::filtered_reactions_for_post("party", &[], &state.custom_emojis);
    assert!(found.iter().any(|c| c.shortcode == "partyparrot"));

    let frame = kerm_chat_core::attachments::DecodedImageFrame {
        frame: kerm_tui::RgbaFrame {
            width: 4,
            height: 4,
            rgba: vec![200; 64],
        },
        delay: kerm_tui::UI_TICK_INTERVAL,
    };
    state.overlay = Overlay::MediaPreview(Box::new(crate::state::MediaPreviewState {
        request_id: 1,
        subdomain: kerm_chat_api::Subdomain::parse("acme")?,
        gallery: Vec::new(),
        gallery_index: 0,
        title: "anim.gif".to_owned(),
        subtitle: "1 KB".to_owned(),
        content: crate::state::MediaPreviewContent::Image {
            frames: vec![frame.clone(), frame],
            frame_idx: 0,
            width: 4,
            height: 4,
        },
        open_file: Some(("f-1".to_owned(), "anim.gif".to_owned())),
        open_url: None,
        text_cache: crate::state::MediaPreviewTextCache::default(),
    }));

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("anim.gif"));
    assert!(out.contains("4×4"));
    assert!(out.contains('▀'));
    Ok(())
}

#[test]
fn text_media_preview_preserves_newlines_and_strips_ansi() -> Result<(), Box<dyn std::error::Error>>
{
    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    state.overlay = Overlay::MediaPreview(Box::new(crate::state::MediaPreviewState {
        request_id: 2,
        subdomain: kerm_chat_api::Subdomain::parse("acme")?,
        gallery: Vec::new(),
        gallery_index: 0,
        title: "notes.md".to_owned(),
        subtitle: "32 B".to_owned(),
        content: crate::state::MediaPreviewContent::Text {
            raw: "first_row_marker\nsecond_row_marker\x1b[31m".to_owned(),
            scroll: 0,
            scroll_x: 0,
            is_markdown: false,
            truncated: false,
        },
        open_file: None,
        open_url: None,
        text_cache: crate::state::MediaPreviewTextCache::default(),
    }));

    let out = render_to_string(&state, 80, 24)?;
    let lines: Vec<&str> = out.lines().collect();
    let row_one = lines.iter().position(|l| l.contains("first_row_marker"));
    let row_two = lines.iter().position(|l| l.contains("second_row_marker"));
    assert!(row_one.is_some() && row_two.is_some());
    assert_ne!(row_one, row_two);
    assert!(!out.contains('\x1b'));
    Ok(())
}

#[test]
fn help_modal_scrolls_on_small_terminal_and_workspace_picker_windows_overflow()
-> Result<(), Box<dyn std::error::Error>> {
    // Holds the locale lock: help list heights are locale-dependent and parallel
    // locale-switching tests would otherwise race the two renders below.
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    state.overlay = Overlay::Help;

    let _ = render_to_string(&state, 60, 16)?;
    let max_scroll = state.layout.get().overlay_max_scroll;
    assert!(max_scroll > 0);
    state.help_scroll = max_scroll;
    let scrolled = render_to_string(&state, 60, 16)?;
    assert!(scrolled.contains("/quit"));

    // 12 workspaces: selecting the 12th must render it in the visible viewport.
    state.servers = (1..=12_u128)
        .map(|i| {
            serde_json::from_value(serde_json::json!({
                "id": Uuid::from_u128(i),
                "name": format!("ws{i}"),
                "display_name": format!("Workspace {i}"),
                "team_id": Uuid::from_u128(i + 100)
            }))
        })
        .collect::<Result<Vec<_>, _>>()?;
    state.overlay = Overlay::WorkspacePicker(crate::state::WorkspacePickerState { selected: 11 });
    let ws_out = render_to_string(&state, 80, 24)?;
    assert!(ws_out.contains("Workspace 12"));
    assert!(state.layout.get().overlay_list_offset > 0);
    Ok(())
}

#[test]
fn narrow_thread_focus_skips_hidden_panes_and_theme_invalidates_thread_cache()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    let ch_id = Uuid::from_u128(1);
    let root: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(701),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(2),
        "message": "root thread post",
        "create_at": 1_700_000_000_000_u64
    }))?;
    state.active_channel_id = Some(ch_id);
    let _ = state.open_thread(ch_id, root);

    // Narrow render (80x24) sets narrow_thread_only = true.
    let _ = render_to_string(&state, 80, 24)?;
    assert!(state.is_narrow_thread_only());

    state.focus = FocusPane::ThreadComposer;
    state.cycle_focus();
    assert_eq!(state.focus, FocusPane::Sidebar);
    state.cycle_focus();
    assert_eq!(state.focus, FocusPane::ThreadMessages);
    state.cycle_focus();
    assert_eq!(state.focus, FocusPane::ThreadComposer);

    // Theme change must bump thread.stream.posts_revision.
    let rev_before = state.thread.as_ref().map_or(0, |t| t.stream.posts_revision);
    state.apply_theme_name("kerm-light");
    let rev_after = state.thread.as_ref().map_or(0, |t| t.stream.posts_revision);
    assert!(rev_after > rev_before);
    Ok(())
}

#[test]
fn narrow_resize_reconciles_stranded_composer_focus_to_thread_composer()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::models::{server::Server, user::CurrentUser};
    use kerm_tui::event::{KeyCode, KeyEvent, Modifiers};

    use crate::action::{Action, Effect, PostEffect, reduce};

    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    let server: Server = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme",
        "team_id": Uuid::from_u128(1),
    }))?;
    let me: CurrentUser = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(2), "user_id": 2, "username": "alice",
    }))?;
    state.servers = vec![server];
    state.me = Some(me);
    let ch_id = Uuid::from_u128(10);
    let root = make_post(705, ch_id, "root thread post", 1_700_000_000_000)?;
    let root_id = root.id;
    state.active_channel_id = Some(ch_id);
    let _ = state.open_thread(ch_id, root);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();

    let _ = render_to_string(&state, 120, 30)?;
    assert!(!state.is_narrow_thread_only());
    let _ = render_to_string(&state, 100, 24)?;
    assert!(state.is_narrow_thread_only());

    for ch in ['h', 'i'] {
        let key = KeyEvent::new(KeyCode::Char(ch), Modifiers::NONE);
        let _ = reduce(&mut state, Action::Key(key));
    }
    let enter = KeyEvent::new(KeyCode::Enter, Modifiers::NONE);
    let effects = reduce(&mut state, Action::Key(enter));

    assert_eq!(state.focus, FocusPane::ThreadComposer);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendThreadReply(p))
            if p.channel_id == ch_id && p.root_post_id == root_id && p.message == "hi"
    )));
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::SendMessage { .. })))
    );
    assert_eq!(state.composer.lines().join("\n"), "");
    Ok(())
}

#[test]
fn narrow_resize_reconciles_hidden_list_panes_and_preserves_sidebar()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{KeyCode, KeyEvent, Modifiers};

    use crate::action::{Action, reduce};

    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    let ch_id = Uuid::from_u128(11);
    let root = make_post(706, ch_id, "root thread post", 1_700_000_000_000)?;
    state.active_channel_id = Some(ch_id);
    let _ = state.open_thread(ch_id, root);

    let _ = render_to_string(&state, 100, 24)?;
    assert!(state.is_narrow_thread_only());

    for hidden in [
        FocusPane::Messages,
        FocusPane::ThreadsList,
        FocusPane::DraftsList,
    ] {
        state.focus = hidden;
        let _ = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::NONE)),
        );
        assert_eq!(
            state.focus,
            FocusPane::ThreadMessages,
            "hidden pane {hidden:?} should reconcile to ThreadMessages"
        );
    }

    // Sidebar remains visible in narrow thread-only mode and must keep focus.
    state.focus = FocusPane::Sidebar;
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::NONE)),
    );
    assert_eq!(state.focus, FocusPane::Sidebar);

    // Bracketed paste while stranded on Composer routes to ThreadComposer.
    state.focus = FocusPane::Composer;
    let _ = reduce(&mut state, Action::Paste("pasted reply".to_owned()));
    assert_eq!(state.focus, FocusPane::ThreadComposer);
    assert_eq!(state.composer.lines().join("\n"), "");
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.composer.lines().join("\n"))
            .as_deref(),
        Some("pasted reply")
    );
    Ok(())
}

#[test]
fn thread_loading_older_invalidates_render_cache_and_shows_divider()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    let ch_id = Uuid::from_u128(1);
    let root: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(710),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(2),
        "message": "root topic",
        "create_at": 1_700_000_000_000_u64
    }))?;
    let reply: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(711),
        "channel_id": ch_id,
        "root_id": root.id,
        "user_id": Uuid::from_u128(2),
        "message": "reply body",
        "create_at": 1_700_000_001_000_u64
    }))?;
    state.active_channel_id = Some(ch_id);
    let req_id = state.open_thread(ch_id, root.clone());
    state.apply_thread_posts(crate::state::LoadedThreadPage {
        channel_id: ch_id,
        root_post_id: root.id,
        request_id: req_id,
        is_older_page: false,
        posts: kerm_chat_api::models::post::PostList {
            order: vec![reply.id, root.id],
            posts: std::collections::BTreeMap::from([(root.id, root), (reply.id, reply)]),
            next_post_id: None,
            prev_post_id: None,
            has_next: true,
            has_limitation: false,
        },
        users: Vec::new(),
    });

    // Warm the thread render cache first.
    let before = render_to_string(&state, 120, 24)?;
    let loading_label = rust_i18n::t!("messages.loading_older").into_owned();
    assert!(!before.contains(&loading_label));

    // Transition pagination to Loading (as `request_older_thread_page` does) without changing
    // width/focus/selection, and verify the static divider renders once without 6.7 Hz rebuilds.
    assert_thread_loading_older_rebuilds_once(&mut state, &loading_label)
}

fn assert_thread_loading_older_rebuilds_once(
    state: &mut AppState,
    loading_label: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let rebuilds_before = state
        .thread
        .as_deref()
        .map_or(0, |t| t.stream.render_cache.borrow().rebuild_count);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.session.pagination = PaginationState::Loading;
        thread.stream.bump_revision();
    }
    assert!(
        !state.needs_tick(),
        "static upward pagination divider must not arm the 6.7 Hz UI tick timer"
    );
    for _ in 0..5 {
        state.spinner_frame = state.spinner_frame.wrapping_add(1);
        let after = render_to_string(state, 120, 24)?;
        assert!(
            after.contains(loading_label),
            "expected {loading_label:?} divider in thread stream, got:\n{after}"
        );
    }
    let rebuilds_after = state
        .thread
        .as_deref()
        .map_or(0, |t| t.stream.render_cache.borrow().rebuild_count);
    assert_eq!(
        rebuilds_after - rebuilds_before,
        1,
        "thread stream must rebuild only once across 5 frames during PaginationState::Loading"
    );
    Ok(())
}

#[test]
fn narrow_thread_renders_error_banner_toast() -> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    let ch_id = Uuid::from_u128(1);
    let root = make_post(720, ch_id, "root post", 1_700_000_000_000)?;
    state.active_channel_id = Some(ch_id);
    let _ = state.open_thread(ch_id, root);
    state.set_error("Reply failed".to_owned());

    let out = render_to_string(&state, 80, 24)?;
    assert!(state.is_narrow_thread_only());
    assert!(
        out.contains("Reply failed"),
        "expected error banner in narrow thread render, got:\n{out}"
    );
    Ok(())
}

#[test]
fn text_media_preview_clamps_scroll_after_page_down() -> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{KeyCode, KeyEvent, Modifiers};

    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    state.overlay = Overlay::MediaPreview(Box::new(crate::state::MediaPreviewState {
        request_id: 3,
        subdomain: kerm_chat_api::Subdomain::parse("acme")?,
        gallery: Vec::new(),
        gallery_index: 0,
        title: "short.txt".to_owned(),
        subtitle: "3 lines".to_owned(),
        content: crate::state::MediaPreviewContent::Text {
            raw: "line_alpha\nline_beta\nline_gamma".to_owned(),
            scroll: 0,
            scroll_x: 0,
            is_markdown: false,
            truncated: false,
        },
        open_file: None,
        open_url: None,
        text_cache: crate::state::MediaPreviewTextCache::default(),
    }));

    let _ = render_to_string(&state, 80, 24)?;
    for _ in 0..2 {
        crate::action::reduce(
            &mut state,
            crate::action::Action::Key(KeyEvent::new(KeyCode::PageDown, Modifiers::NONE)),
        );
    }

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("line_alpha"));
    assert!(out.contains("line_beta"));
    assert!(out.contains("line_gamma"));
    Ok(())
}

fn gallery_preview_state(
    request_id: u64,
    gallery: Vec<kerm_chat_core::attachments::PreviewItem>,
) -> Result<Overlay, Box<dyn std::error::Error>> {
    Ok(Overlay::MediaPreview(Box::new(
        crate::state::MediaPreviewState {
            request_id,
            subdomain: kerm_chat_api::Subdomain::parse("acme")?,
            gallery,
            gallery_index: 0,
            title: "first.png".to_owned(),
            subtitle: String::new(),
            content: crate::state::MediaPreviewContent::Loading,
            open_file: None,
            open_url: Some("https://example.com/1.png".to_owned()),
            text_cache: crate::state::MediaPreviewTextCache::default(),
        },
    )))
}

#[test]
fn media_preview_gallery_counter_and_footer_hint_render() -> Result<(), Box<dyn std::error::Error>>
{
    use kerm_chat_core::attachments::PreviewItem;

    let item_a = PreviewItem::ExternalImage {
        title: Some("first.png".to_owned()),
        image_url: "https://example.com/1.png".to_owned(),
        page_url: None,
    };
    let item_b = PreviewItem::ExternalImage {
        title: Some("second.png".to_owned()),
        image_url: "https://example.com/2.png".to_owned(),
        page_url: None,
    };
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    for (w, h) in [(80, 24), (120, 36)] {
        let mut state = AppState::new(ThemePreset::Kerm);
        state.load_status = LoadStatus::Ready;
        state.overlay = gallery_preview_state(10, vec![item_a.clone(), item_b.clone()])?;
        let multi = render_to_string(&state, w, h)?;
        assert!(multi.contains("(1/2)"), "missing (1/2) at {w}x{h}");
        assert!(
            multi.contains("←/→") && multi.contains("Prev/Next"),
            "missing gallery hint at {w}x{h}"
        );

        state.overlay = gallery_preview_state(11, vec![item_a.clone()])?;
        let single = render_to_string(&state, w, h)?;
        assert!(!single.contains("(1/1)"));
        assert!(!single.contains("←/→") && !single.contains("Prev/Next"));
    }

    // Long (>80-char) title must truncate cleanly without ever dropping the `(1/2)` counter at 80×24.
    let mut long_state = AppState::new(ThemePreset::Kerm);
    long_state.load_status = LoadStatus::Ready;
    let mut overlay = gallery_preview_state(12, vec![item_a, item_b])?;
    if let Overlay::MediaPreview(ref mut preview) = overlay {
        preview.title = "very_long_attachment_filename_exceeding_eighty_columns_with_extra_suffix_for_truncation_test.png".to_owned();
    }
    long_state.overlay = overlay;
    let rendered = render_to_string(&long_state, 80, 24)?;
    assert!(
        rendered.contains("(1/2)"),
        "gallery counter truncated on long title:\n{rendered}"
    );
    Ok(())
}

#[test]
fn media_preview_footer_shows_copy_hint_only_for_text_previews()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::{MediaPreviewContent, MediaPreviewState};

    let image_content = MediaPreviewContent::Image {
        frames: vec![kerm_chat_core::attachments::DecodedImageFrame {
            frame: kerm_tui::RgbaFrame {
                width: 2,
                height: 2,
                rgba: vec![200; 16],
            },
            delay: std::time::Duration::ZERO,
        }],
        frame_idx: 0,
        width: 2,
        height: 2,
    };
    let text_content = MediaPreviewContent::Text {
        raw: "fn main() {}\n".to_owned(),
        scroll: 0,
        scroll_x: 0,
        is_markdown: false,
        truncated: false,
    };

    let _guard = crate::i18n::TestLocaleGuard::set("en");
    for (w, h) in [(80, 24), (120, 36)] {
        let mut state = AppState::new(ThemePreset::Kerm);
        state.load_status = LoadStatus::Ready;
        state.overlay = Overlay::MediaPreview(Box::new(MediaPreviewState {
            request_id: 20,
            subdomain: kerm_chat_api::Subdomain::parse("acme")?,
            gallery: Vec::new(),
            gallery_index: 0,
            title: "main.rs".to_owned(),
            subtitle: "13 B".to_owned(),
            content: text_content.clone(),
            open_file: Some(("f1".to_owned(), "main.rs".to_owned())),
            open_url: None,
            text_cache: crate::state::MediaPreviewTextCache::default(),
        }));
        let text_out = render_to_string(&state, w, h)?;
        assert!(
            text_out.contains('y') && text_out.contains("Copy"),
            "missing copy hint at {w}x{h}:\n{text_out}"
        );
        if let Overlay::MediaPreview(ref mut preview) = state.overlay {
            preview.content = image_content.clone();
        }
        let image_out = render_to_string(&state, w, h)?;
        assert!(!image_out.contains("Copy"));
    }
    Ok(())
}

#[test]
fn media_preview_footer_fits_wide_text_gallery_without_clipping_esc()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_core::attachments::PreviewItem;

    use crate::state::{MediaPreviewContent, MediaPreviewState};

    let item = |name: &str| PreviewItem::ExternalImage {
        title: Some(name.to_owned()),
        image_url: format!("https://example.com/{name}"),
        page_url: None,
    };
    let gallery = vec![item("wide.rs"), item("second.png")];
    let wide_line = format!("let s = \"{}\";\n", "x".repeat(140));

    for (locale, copy_lbl, close_lbl) in [("en", "Copy", "Close"), ("fr", "Copier", "Fermer")] {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        for (w, h) in [(80, 24), (120, 36)] {
            let mut state = AppState::new(ThemePreset::Kerm);
            state.load_status = LoadStatus::Ready;
            state.overlay = Overlay::MediaPreview(Box::new(MediaPreviewState {
                request_id: 21,
                subdomain: kerm_chat_api::Subdomain::parse("acme")?,
                gallery: gallery.clone(),
                gallery_index: 0,
                title: "wide.rs".to_owned(),
                subtitle: "152 B".to_owned(),
                content: MediaPreviewContent::Text {
                    raw: wide_line.clone(),
                    scroll: 0,
                    scroll_x: 0,
                    is_markdown: false,
                    truncated: false,
                },
                open_file: Some(("f1".to_owned(), "wide.rs".to_owned())),
                open_url: None,
                text_cache: crate::state::MediaPreviewTextCache::default(),
            }));
            // First render sets overlay_max_scroll_x > 0; second renders with has_hscroll = true.
            let _ = render_to_string(&state, w, h)?;
            assert!(state.layout.get().overlay_max_scroll_x > 0);
            let rendered = render_to_string(&state, w, h)?;
            assert!(
                rendered.contains(copy_lbl) && rendered.contains(close_lbl),
                "footer clipped copy/close in {locale} {w}x{h}:\n{rendered}"
            );
            let regions = state.layout.get();
            assert!(regions.modal_cancel_btn.width >= 9);
            assert!(regions.modal_cancel_btn.right() <= regions.overlay_modal.right());
        }
    }
    Ok(())
}

struct PickerFixtures {
    bob: kerm_chat_api::models::user::User,
    mixed: Vec<crate::state::PostPickerItem>,
    permalinks: Vec<crate::state::PostPickerItem>,
}

fn sample_picker_fixtures() -> Result<PickerFixtures, serde_json::Error> {
    use kerm_chat_api::models::post::{FileInfo, Post};
    use kerm_chat_core::attachments::PermalinkTarget;

    use crate::state::PostPickerItem;

    let bob_id = Uuid::from_u128(42);
    let bob = serde_json::from_value(serde_json::json!({
        "id": bob_id, "user_id": 42, "username": "bob"
    }))?;
    let file_img: FileInfo = serde_json::from_value(serde_json::json!({
        "id": "f-img", "name": "architecture_diagram.png", "size": 2048, "mime_type": "image/png"
    }))?;
    let file_doc: FileInfo = serde_json::from_value(serde_json::json!({
        "id": "f-doc", "name": "release_notes.md", "size": 512, "mime_type": "text/markdown"
    }))?;
    let mk_embed = |pid: u128, ch: &str, kind: &str, msg: &str, del: Option<u64>| {
        serde_json::json!({
            "type": "permalink",
            "data": {
                "post_id": Uuid::from_u128(pid), "channel_display_name": ch, "channel_type": kind,
                "post": {
                    "id": Uuid::from_u128(pid), "channel_id": Uuid::from_u128(2),
                    "user_id": bob_id, "message": msg, "create_at": 1_765_026_000_000_u64,
                    "delete_at": del
                }
            }
        })
    };
    let quote_post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(1), "channel_id": Uuid::from_u128(2), "user_id": bob_id,
        "message": "quotes", "create_at": 1_765_026_100_000_u64,
        "metadata": { "embeds": [
            mk_embed(3, "releases", "O", "Ship v0.5.0 today", None),
            mk_embed(4, "ops", "P", "gone", Some(1_765_026_050_000_u64))
        ]}
    }))?;
    Ok(PickerFixtures {
        bob,
        mixed: vec![
            PostPickerItem::File(Box::new(file_img)),
            PostPickerItem::File(Box::new(file_doc)),
            PostPickerItem::Link {
                label: Some("Rust Release Notes".to_owned()),
                url: "https://blog.rust-lang.org/releases".to_owned(),
            },
        ],
        permalinks: quote_post
            .permalink_embeds()
            .into_iter()
            .map(|e| PostPickerItem::Permalink(PermalinkTarget::Embed(Box::new(e))))
            .collect(),
    })
}

#[test]
fn post_items_picker_renders_mixed_items_and_permalinks() -> Result<(), Box<dyn std::error::Error>>
{
    use crate::state::{PostItemAction, PostItemsPickerState};

    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let fixtures = sample_picker_fixtures()?;
    for (w, h) in [(80, 24), (120, 36)] {
        let mut state = AppState::new(ThemePreset::Kerm);
        state.load_status = LoadStatus::Ready;
        state.users.insert(fixtures.bob.id, fixtures.bob.clone());
        state.overlay = Overlay::PostItemsPicker(Box::new(PostItemsPickerState {
            action: PostItemAction::Open,
            items: fixtures.mixed.clone(),
            selected: 0,
        }));
        let open_out = render_to_string(&state, w, h)?;
        assert!(open_out.contains("Open item (3)"), "missing title {w}x{h}");
        assert!(open_out.contains("architecture_diagram.png"));
        assert!(open_out.contains("Rust Release Notes"));
        assert!(open_out.contains("blog.rust-lang.org"));

        state.overlay = Overlay::PostItemsPicker(Box::new(PostItemsPickerState {
            action: PostItemAction::JumpPermalink,
            items: fixtures.permalinks.clone(),
            selected: 1,
        }));
        let jump_out = render_to_string(&state, w, h)?;
        assert!(
            jump_out.contains("Jump to message (2)"),
            "missing jump {w}x{h}"
        );
        assert!(jump_out.contains("bob: Ship v0.5.0 today"));
        assert!(jump_out.contains("#releases"));
        assert!(jump_out.contains("(Original message deleted)"));
    }
    Ok(())
}

#[test]
fn post_items_picker_renders_embed_and_unloaded_post_id_targets()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_core::attachments::PermalinkTarget;

    use crate::state::{PostItemAction, PostItemsPickerState, PostPickerItem};

    let fixtures = sample_picker_fixtures()?;
    let remote_id = Uuid::parse_str("01a264c6-9122-717d-8229-26dcf47fa4be")?;
    let mut items = vec![PostPickerItem::Permalink(PermalinkTarget::PostId {
        post_id: remote_id,
        url: format!("https://acme.kchat.infomaniak.com/acme/pl/{remote_id}"),
    })];
    items.push(fixtures.permalinks[0].clone());

    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    state.users.insert(fixtures.bob.id, fixtures.bob);
    state.overlay = Overlay::PostItemsPicker(Box::new(PostItemsPickerState {
        action: PostItemAction::JumpPermalink,
        items,
        selected: 0,
    }));

    let out = render_to_string(&state, 100, 24)?;
    assert!(out.contains("/pl/01a264c6"), "missing short post id: {out}");
    assert!(out.contains("acme.kchat"), "missing host hint: {out}");
    assert!(out.contains("bob: Ship v0.5.0 today"));
    assert!(out.contains("#releases"));
    Ok(())
}

#[test]
fn post_items_picker_middle_truncates_same_domain_urls_distinctly_at_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::{PostItemAction, PostItemsPickerState, PostPickerItem};

    let tails = ["000000000001", "000000000002", "000000000003"];
    let items = tails
        .iter()
        .enumerate()
        .map(|(i, tail)| PostPickerItem::Link {
            label: None,
            url: format!(
                "https://sebastien-mischler.kchat.infomaniak.com/sebastien-mischler/pl/{0}{0}{0}{0}{0}{0}{0}{0}-aaaa-4bbb-8ccc-{tail}",
                i + 1
            ),
        })
        .collect();

    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    state.overlay = Overlay::PostItemsPicker(Box::new(PostItemsPickerState {
        action: PostItemAction::Open,
        items,
        selected: 0,
    }));

    let out = render_to_string(&state, 80, 24)?;
    let rows: Vec<&str> = out.lines().filter(|line| line.contains("🔗")).collect();
    assert_eq!(rows.len(), 3, "expected 3 link rows in:\n{out}");
    for (row, tail) in rows.iter().zip(tails) {
        assert!(
            !row.contains("https://"),
            "scheme should be stripped: {row}"
        );
        assert!(row.contains('…'), "expected middle ellipsis in: {row}");
        assert!(row.contains(tail), "missing UUID tail {tail} in: {row}");
    }
    assert_ne!(rows[0], rows[1]);
    assert_ne!(rows[1], rows[2]);
    assert_ne!(rows[0], rows[2]);
    Ok(())
}

#[test]
fn cumulative_line_offsets_and_visible_window_match_wrapped_rows() {
    use super::stream::{cumulative_line_offsets, visible_line_window};

    let offsets = cumulative_line_offsets(&[2, 1, 3, 1]);
    assert_eq!(offsets, vec![0, 2, 3, 6, 7]);

    // Viewport at the very top renders the first logical lines without intra offset.
    let window = visible_line_window(&offsets, 0, 3);
    assert_eq!((window.start, window.end, window.intra), (0, 2, 0));

    // Mid-window landing inside a multi-row line keeps the intra offset.
    let window = visible_line_window(&offsets, 4, 3);
    assert_eq!((window.start, window.end, window.intra), (2, 4, 1));

    // Bottom clamps to the final logical line.
    let window = visible_line_window(&offsets, 6, 3);
    assert_eq!((window.start, window.end, window.intra), (3, 4, 0));

    // Degenerate empty caches and zero-height viewports stay panic-free and render nothing.
    let empty = cumulative_line_offsets(&[]);
    let window = visible_line_window(&empty, 0, 10);
    assert_eq!((window.start, window.end, window.intra), (0, 0, 0));
    let raw_empty = visible_line_window(&[], 0, 10);
    assert_eq!((raw_empty.start, raw_empty.end, raw_empty.intra), (0, 0, 0));
    let zero_height = visible_line_window(&offsets, 2, 0);
    assert_eq!(
        (zero_height.start, zero_height.end, zero_height.intra),
        (0, 0, 0)
    );
    let past_end = visible_line_window(&offsets, 99, 3);
    assert_eq!((past_end.start, past_end.end), (4, 4));
}

#[test]
fn thread_composer_unhighlights_prompt_when_modal_overlay_is_open()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::Theme;
    use ratatui::style::{Color, Modifier};

    let mut state = AppState::new(ThemePreset::Kerm);
    state.theme = Theme::from_preset(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    let ch_id = Uuid::from_u128(1);
    let root = make_post(730, ch_id, "root post", 1_700_000_000_000)?;
    state.active_channel_id = Some(ch_id);
    let _ = state.open_thread(ch_id, root);
    assert_eq!(state.focus, FocusPane::ThreadComposer);
    assert!(state.is_thread_composer_focused());

    let backend = TestBackend::new(140, 44);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| draw(frame, &state))?;
    let composer_rect = state.layout.get().thread_composer;
    let prompt_pos = (composer_rect.x + 2, composer_rect.y + 1);
    let focused_cell = &terminal.backend().buffer()[prompt_pos];
    assert_eq!(focused_cell.symbol(), "❯");
    assert_eq!(focused_cell.fg, state.theme.accent);

    state.overlay = Overlay::Help;
    assert!(!state.is_thread_composer_focused());
    terminal.draw(|frame| draw(frame, &state))?;
    let dimmed_cell = &terminal.backend().buffer()[prompt_pos];
    assert_eq!(dimmed_cell.symbol(), "❯");
    // Unfocused prompt uses `text_muted`, further darkened by the modal backdrop scrim (55%).
    assert_eq!(dimmed_cell.fg, Color::Rgb(97, 99, 111));
    assert_ne!(dimmed_cell.fg, state.theme.accent);

    // Monochrome / NO_COLOR mode distinguishes focus via BOLD vs DIM modifiers.
    state.theme = Theme::monochrome();
    state.overlay = Overlay::None;
    assert!(state.is_thread_composer_focused());
    terminal.draw(|frame| draw(frame, &state))?;
    let mono_rect = state.layout.get().thread_composer;
    let mono_prompt_pos = (mono_rect.x + 2, mono_rect.y + 1);
    let mono_focused = terminal.backend().buffer()[mono_prompt_pos].clone();
    assert_eq!(mono_focused.symbol(), "❯");
    assert_eq!(mono_focused.fg, Color::Reset);
    assert!(mono_focused.modifier.contains(Modifier::BOLD));
    assert!(!mono_focused.modifier.contains(Modifier::DIM));

    state.overlay = Overlay::Help;
    assert!(!state.is_thread_composer_focused());
    terminal.draw(|frame| draw(frame, &state))?;
    let mono_dimmed = &terminal.backend().buffer()[mono_prompt_pos];
    assert_eq!(mono_dimmed.symbol(), "❯");
    assert_eq!(mono_dimmed.fg, Color::Reset);
    assert!(mono_dimmed.modifier.contains(Modifier::DIM));
    assert!(!mono_dimmed.modifier.contains(Modifier::BOLD));
    assert_ne!(mono_dimmed.modifier, mono_focused.modifier);
    Ok(())
}

fn sample_webhook_post(ch_id: Uuid) -> Result<Post, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(740),
        "channel_id": ch_id,
        "user_id": Uuid::from_u128(99),
        "message": "",
        "create_at": 1_765_026_000_000_u64,
        "props": {
            "attachments": [
                {
                    "fallback": "Fallback alert summary",
                    "color": "#D63232",
                    "pretext": "Alerting notification",
                    "author_name": "Alertmanager",
                    "title": "[FIRING:1] HighCPUUsage",
                    "title_link": "https://grafana.example.com/alerting/list",
                    "text": "CPU usage exceeded 95% on prod-web-01",
                    "fields": [
                        { "title": "Severity", "value": "critical", "short": true },
                        { "title": "Instance", "value": "prod-web-01", "short": true },
                        { "title": "Summary", "value": "Load average above threshold for 5m", "short": false }
                    ],
                    "footer": "Grafana v11.2"
                },
                { "fallback": "Legacy webhook fallback text" }
            ]
        }
    }))
}

#[test]
fn webhook_post_with_props_attachments_renders_attachment_content()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"alerts","name":"alerts"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    state.stream.buffer.posts = vec![sample_webhook_post(ch_id)?];
    state.stream.posts_revision = 2;

    let out = render_to_string(&state, 120, 32)?;
    for expected in [
        "Alerting notification",
        "Alertmanager",
        "[FIRING:1] HighCPUUsage",
        "CPU usage exceeded 95% on prod-web-01",
        "Severity",
        "critical",
        "Instance",
        "prod-web-01",
        "Summary",
        "Load average above threshold for 5m",
        "Grafana v11.2",
        "Legacy webhook fallback text",
    ] {
        assert!(
            out.contains(expected),
            "expected {expected:?} in rendered stream:\n{out}"
        );
    }
    Ok(())
}

fn setup_channel_with_alice() -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"alerts","name":"alerts"}"#,
    )?;
    let ch_id = ch.id;
    let alice_id = Uuid::from_u128(99);
    let alice: kerm_chat_api::models::user::User = serde_json::from_value(serde_json::json!({
        "id": alice_id,
        "username": "alice",
    }))?;
    state.users.insert(alice.id, alice);
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    Ok((state, ch_id, alice_id))
}

#[test]
fn webhook_posts_render_override_and_display_name_with_bot_badge()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, alice_id) = setup_channel_with_alice()?;
    let override_post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(750),
        "channel_id": ch_id,
        "user_id": alice_id,
        "message": "CPU usage high",
        "create_at": 1_765_026_000_000_u64,
        "props": {
            "from_webhook": "true",
            "override_username": "Grafana Alerting"
        }
    }))?;
    let display_name_post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(751),
        "channel_id": ch_id,
        "user_id": alice_id,
        "message": "Release v1.2 deployed",
        "create_at": 1_765_026_010_000_u64,
        "props": {
            "from_webhook": "true",
            "webhook_display_name": "Deploy Hook"
        }
    }))?;
    state.stream.buffer.posts = vec![override_post, display_name_post];
    state.stream.posts_revision = 2;

    let out = render_to_string(&state, 120, 32)?;
    assert!(
        out.contains("Grafana Alerting"),
        "expected override_username 'Grafana Alerting' in stream:\n{out}"
    );
    assert!(
        out.contains("Deploy Hook"),
        "expected webhook_display_name 'Deploy Hook' in stream:\n{out}"
    );
    assert!(
        out.contains("BOT"),
        "expected BOT badge for webhook posts in stream:\n{out}"
    );
    assert!(
        !out.contains("alice"),
        "webhook posts must not display creator username 'alice':\n{out}"
    );
    Ok(())
}

#[test]
fn human_post_and_webhook_post_from_same_creator_do_not_group()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, alice_id) = setup_channel_with_alice()?;
    let human_post = make_post(760, ch_id, "Triggering deploy now", 1_765_026_000_000)?;
    let webhook_post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(761),
        "channel_id": ch_id,
        "user_id": alice_id,
        "message": "Deploy triggered",
        "create_at": 1_765_026_010_000_u64,
        "props": {
            "from_webhook": "true",
            "override_username": "Grafana Alerting"
        }
    }))?;
    state.stream.buffer.posts = vec![human_post, webhook_post];
    state.stream.posts_revision = 2;

    let out = render_to_string(&state, 120, 32)?;
    assert!(
        out.contains("alice"),
        "expected human post author 'alice' in stream:\n{out}"
    );
    assert!(
        out.contains("Grafana Alerting"),
        "expected separate webhook header 'Grafana Alerting' in stream:\n{out}"
    );
    assert!(
        out.contains("BOT"),
        "expected BOT badge on webhook header in stream:\n{out}"
    );
    Ok(())
}

fn make_override_post(
    id: u128,
    channel_id: Uuid,
    root_id: Option<Uuid>,
    override_username: &str,
    create_at: u64,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "root_id": root_id.map_or_default(|r| r.to_string()),
        "user_id": Uuid::from_u128(99),
        "message": format!("Alert {id}"),
        "create_at": create_at,
        "props": {
            "from_webhook": true,
            "override_username": override_username,
        }
    }))
}

#[test]
fn bot_user_and_same_webhook_grouping_and_sanitization() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, _) = setup_channel_with_alice()?;
    let bot_id = Uuid::from_u128(100);
    let ci_bot: kerm_chat_api::models::user::User = serde_json::from_value(serde_json::json!({
        "id": bot_id, "username": "ci-bot", "nickname": "CI Runner", "is_bot": 1,
    }))?;
    state.users.insert(ci_bot.id, ci_bot);

    let bot_post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(770), "channel_id": ch_id, "user_id": bot_id,
        "message": "Build #42 passed", "create_at": 1_765_026_000_000_u64,
    }))?;
    let hook_name = "Grafana\u{001b}[31m Alerting";
    state.stream.buffer.posts = vec![
        bot_post,
        make_override_post(771, ch_id, None, hook_name, 1_765_026_010_000)?,
        make_override_post(772, ch_id, None, hook_name, 1_765_026_020_000)?,
    ];
    state.stream.posts_revision = 2;

    let out = render_to_string(&state, 120, 32)?;
    assert!(out.contains("CI Runner"), "missing bot label:\n{out}");
    assert!(out.contains("Grafana Alerting"), "missing hook:\n{out}");
    assert!(!out.contains('\x1b'), "ANSI escape leaked:\n{out}");
    assert_eq!(out.matches("Grafana Alerting").count(), 1, "group:\n{out}");
    assert_eq!(out.matches(" BOT ").count(), 2, "badges:\n{out}");
    Ok(())
}

#[test]
fn thread_webhook_author_grouping_and_monochrome_bot_badge()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, alice_id) = setup_channel_with_alice()?;
    state.theme = kerm_tui::Theme::monochrome();
    let root = make_post(780, ch_id, "Deploy thread root", 1_765_026_000_000)?;
    let hook_1 = make_override_post(781, ch_id, Some(root.id), "Deploy Bot", 1_765_026_010_000)?;
    let hook_2 = make_override_post(782, ch_id, Some(root.id), "Deploy Bot", 1_765_026_020_000)?;
    let human_reply: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(783), "channel_id": ch_id, "root_id": root.id,
        "user_id": alice_id, "message": "Human follow-up", "create_at": 1_765_026_030_000_u64,
    }))?;
    let req_id = state.open_thread(ch_id, root.clone());
    state.apply_thread_posts(crate::state::LoadedThreadPage {
        channel_id: ch_id,
        root_post_id: root.id,
        request_id: req_id,
        is_older_page: false,
        posts: kerm_chat_api::models::post::PostList {
            order: vec![human_reply.id, hook_2.id, hook_1.id, root.id],
            posts: std::collections::BTreeMap::from([
                (root.id, root),
                (hook_1.id, hook_1),
                (hook_2.id, hook_2),
                (human_reply.id, human_reply),
            ]),
            next_post_id: None,
            prev_post_id: None,
            has_next: false,
            has_limitation: false,
        },
        users: Vec::new(),
    });

    let out = render_to_string(&state, 120, 32)?;
    assert_eq!(out.matches("Deploy Bot").count(), 1, "thread group:\n{out}");
    assert!(out.contains(" BOT "), "monochrome BOT badge:\n{out}");
    assert_eq!(out.matches("alice").count(), 2, "human headers:\n{out}");
    Ok(())
}

#[test]
fn human_post_ignores_spoofed_override_username_and_keeps_grouping()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, alice_id) = setup_channel_with_alice()?;
    let normal = make_post(790, ch_id, "Normal message", 1_765_026_000_000)?;
    let spoofed: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(791),
        "channel_id": ch_id,
        "user_id": alice_id,
        "message": "Spoof attempt body",
        "create_at": 1_765_026_010_000_u64,
        "props": {
            "override_username": "Admin",
            "webhook_display_name": "System",
        }
    }))?;
    state.stream.buffer.posts = vec![normal, spoofed];
    state.stream.posts_revision = 2;

    let out = render_to_string(&state, 120, 32)?;
    assert!(!out.contains("Admin"), "spoofed override rendered:\n{out}");
    assert!(!out.contains("System"), "spoofed display name:\n{out}");
    assert!(!out.contains(" BOT "), "human post got BOT badge:\n{out}");
    assert_eq!(
        out.matches("alice").count(),
        1,
        "should stay grouped:\n{out}"
    );
    Ok(())
}

fn make_permalink_ui_post(
    id: u128,
    ch_id: Uuid,
    alice_id: Uuid,
    quoted_id: Uuid,
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(id),
        "channel_id": ch_id,
        "user_id": alice_id,
        "message": format!("Check https://acme.kchat.infomaniak.com/acme/pl/{quoted_id}"),
        "create_at": 1_765_026_010_000_u64,
        "metadata": {
            "embeds": [{
                "type": "permalink",
                "data": {
                    "post_id": quoted_id,
                    "channel_id": ch_id,
                    "channel_display_name": "general",
                    "channel_type": "O",
                    "post": {
                        "id": quoted_id,
                        "channel_id": ch_id,
                        "user_id": alice_id,
                        "message": "Quoted body",
                        "create_at": 1_765_025_000_000_u64
                    }
                }
            }]
        }
    }))
}

#[test]
fn help_bar_shows_goto_only_when_selected_post_has_permalink_embed()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, alice_id) = setup_channel_with_alice()?;
    let plain = make_post(795, ch_id, "Plain message", 1_765_026_000_000)?;
    let with_permalink = make_permalink_ui_post(797, ch_id, alice_id, Uuid::from_u128(796))?;
    state.stream.buffer.posts = vec![plain.clone(), with_permalink.clone()];
    state.stream.posts_revision = 2;
    state.focus = FocusPane::Messages;

    state.stream.selected_post_id = Some(plain.id);
    let out_plain = render_to_string(&state, 120, 32)?;
    assert!(!out_plain.contains("g Go to"), "unexpected:\n{out_plain}");

    state.stream.selected_post_id = Some(with_permalink.id);
    let out_link = render_to_string(&state, 120, 32)?;
    assert!(out_link.contains("g Go to"), "missing goto:\n{out_link}");
    assert!(out_link.contains("o Open"), "missing open:\n{out_link}");
    Ok(())
}

#[test]
fn pending_scroll_to_selected_reveals_jumped_post_on_first_render()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, _alice_id) = setup_channel_with_alice()?;
    let mut posts = Vec::new();
    for idx in 1_u128..=40 {
        let body = if idx == 5 {
            "TARGET_JUMP_POST_MARKER".to_owned()
        } else {
            format!("Filler message line {idx}")
        };
        posts.push(make_post(
            900 + idx,
            ch_id,
            &body,
            1_765_026_000_000 + u64::try_from(idx).unwrap_or(0) * 600_000,
        )?);
    }
    let target_id = posts[4].id;
    state.stream.buffer.posts = posts;
    state.stream.posts_revision = 2;
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(target_id);
    state.stream.pending_scroll_to_selected.set(true);

    let out = render_to_string(&state, 100, 24)?;
    assert!(
        out.contains("TARGET_JUMP_POST_MARKER"),
        "target post should be scrolled into view on first render:\n{out}"
    );
    assert!(
        out.contains("· End"),
        "missing scroll badge on first frame:\n{out}"
    );
    assert!(!state.stream.pending_scroll_to_selected.get());
    assert!(state.stream.scroll_from_bottom.get() > 0);
    Ok(())
}

fn make_numbered_posts(
    ch_id: Uuid,
    range: std::ops::RangeInclusive<u128>,
    marked: (u128, &str),
) -> Result<Vec<Post>, serde_json::Error> {
    range
        .map(|idx| {
            let body = if idx == marked.0 {
                marked.1.to_owned()
            } else {
                format!("Message {idx}")
            };
            make_post(
                1_000 + idx,
                ch_id,
                &body,
                1_765_026_000_000 + u64::try_from(idx).unwrap_or(0) * 600_000,
            )
        })
        .collect()
}

#[test]
fn append_newer_posts_anchors_viewport_without_teleporting_to_bottom()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, _alice_id) = setup_channel_with_alice()?;
    state.stream.buffer.posts = make_numbered_posts(ch_id, 1..=20, (20, "ANCHOR_BOTTOM_POST"))?;
    state.stream.posts_revision = 2;
    state.newest_post_id = state.stream.buffer.posts.last().map(|p| p.id);

    let before = render_to_string(&state, 100, 20)?;
    assert!(before.contains("ANCHOR_BOTTOM_POST"), "before:\n{before}");

    let req = state.next_newer_posts_request_id();
    let newer = make_numbered_posts(ch_id, 21..=35, (35, "NEW_TAIL_POST_35"))?;
    let order: Vec<Uuid> = newer.iter().rev().map(|p| p.id).collect();
    let posts_map = newer.into_iter().map(|p| (p.id, p)).collect();
    state.append_newer_posts(crate::state::LoadedPostPage {
        channel_id: ch_id,
        request_id: req,
        posts: kerm_chat_api::models::post::PostList {
            order,
            posts: posts_map,
            next_post_id: None,
            prev_post_id: None,
            has_next: false,
            has_limitation: false,
        },
        users: Vec::new(),
        is_around: false,
    });

    let after = render_to_string(&state, 100, 20)?;
    assert!(after.contains("ANCHOR_BOTTOM_POST"), "anchor:\n{after}");
    assert!(!after.contains("NEW_TAIL_POST_35"), "teleported:\n{after}");
    assert!(
        after.contains("· End"),
        "missing scroll badge on first frame:\n{after}"
    );
    assert!(state.stream.scroll_from_bottom.get() > 0);
    Ok(())
}

#[test]
fn detached_header_shows_end_badge_and_bottom_loading_newer_divider()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _alice_id) = setup_channel_with_alice()?;
    state.stream.buffer.posts = vec![make_post(
        1_101,
        ch_id,
        "Historical post",
        1_765_026_000_000,
    )?];
    state.stream.posts_revision = 2;
    state.stream.scroll_from_bottom.set(0);
    state.newer_pagination = PaginationState::Loading;

    let out = render_to_string(&state, 100, 24)?;
    assert!(
        out.contains("↓ History · End"),
        "missing detached badge:\n{out}"
    );
    assert!(
        out.contains("Loading newer messages..."),
        "missing loading_newer divider:\n{out}"
    );
    Ok(())
}

#[test]
fn single_newlines_in_chat_message_render_on_distinct_rows()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, _alice_id) = setup_channel_with_alice()?;
    state.stream.buffer.posts = vec![make_post(
        792,
        ch_id,
        "SPAM\nSPAM\nSPAM",
        1_765_026_000_000,
    )?];
    state.stream.posts_revision = 2;

    let out = render_to_string(&state, 80, 24)?;
    let spam_rows: Vec<&str> = out.lines().filter(|row| row.contains("SPAM")).collect();

    assert!(
        !out.contains("SPAM SPAM SPAM"),
        "single newlines collapsed onto one row:\n{out}"
    );
    assert_eq!(
        spam_rows.len(),
        3,
        "expected 3 distinct rows containing SPAM, got {}:\n{out}",
        spam_rows.len()
    );
    assert!(
        spam_rows.iter().all(|row| row.matches("SPAM").count() == 1),
        "expected exactly one SPAM per row:\n{out}"
    );
    Ok(())
}

#[test]
fn webhook_attachment_text_preserves_single_newlines_on_distinct_rows()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, alice_id) = setup_channel_with_alice()?;
    let post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(793),
        "channel_id": ch_id,
        "user_id": alice_id,
        "message": "",
        "create_at": 1_765_026_000_000_u64,
        "props": {
            "attachments": [{
                "text": "HOOK_1\nHOOK_2\nHOOK_3"
            }]
        }
    }))?;
    state.stream.buffer.posts = vec![post];
    state.stream.posts_revision = 2;

    let out = render_to_string(&state, 80, 24)?;
    assert!(
        !out.contains("HOOK_1 HOOK_2"),
        "webhook single newlines collapsed:\n{out}"
    );
    let hook_rows: Vec<&str> = out.lines().filter(|row| row.contains("HOOK_")).collect();
    assert_eq!(hook_rows.len(), 3, "expected 3 webhook rows:\n{out}");
    assert!(hook_rows[0].contains("HOOK_1"));
    assert!(hook_rows[1].contains("HOOK_2"));
    assert!(hook_rows[2].contains("HOOK_3"));
    Ok(())
}

#[test]
fn chat_markdown_paragraphs_quotes_lists_inline_and_fences_render_cleanly()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, _alice_id) = setup_channel_with_alice()?;
    let msg = concat!(
        "**BOLD_LINE**\n`CODE_LINE`\n\n",
        "> QUOTE_1\n> QUOTE_2\n\n",
        "- ITEM_1\n- ITEM_2\n\n",
        "```rs\nlet x = 1;\nlet y = 2;\n```"
    );
    state.stream.buffer.posts = vec![make_post(794, ch_id, msg, 1_765_026_000_000)?];
    state.stream.posts_revision = 2;

    let out = render_to_string(&state, 80, 32)?;
    assert!(
        !out.contains("BOLD_LINE CODE_LINE"),
        "inline collapsed:\n{out}"
    );
    assert!(!out.contains("QUOTE_1 QUOTE_2"), "quote collapsed:\n{out}");
    assert!(!out.contains("ITEM_1 ITEM_2"), "list collapsed:\n{out}");

    for token in [
        "BOLD_LINE",
        "CODE_LINE",
        "QUOTE_1",
        "QUOTE_2",
        "ITEM_1",
        "ITEM_2",
        "let x = 1;",
        "let y = 2;",
    ] {
        assert_eq!(
            out.lines().filter(|row| row.contains(token)).count(),
            1,
            "expected {token:?} on its own row:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn help_bar_shows_copy_shortcut_when_post_is_selected() -> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _alice_id) = setup_channel_with_alice()?;
    let post = make_post(920, ch_id, "copy me", 1_765_026_000_000)?;
    state.stream.selected_post_id = Some(post.id);
    state.stream.buffer.posts = vec![post];
    state.stream.posts_revision = 2;
    state.focus = FocusPane::Messages;

    let out = render_to_string(&state, 100, 24)?;
    assert!(out.contains("y Copy"), "expected y Copy in:\n{out}");
    Ok(())
}

#[test]
fn status_strip_shows_mouse_off_indicator_only_when_disabled_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ..) = setup_channel_with_alice()?;
    state.mouse_capture = crate::state::MouseCapture::Enabled;
    let on_out = render_to_string(&state, 80, 24)?;
    assert!(!on_out.contains("mouse: off"));

    state.mouse_capture = crate::state::MouseCapture::Disabled;
    let off_out = render_to_string(&state, 80, 24)?;
    assert!(
        off_out.contains("mouse: off"),
        "expected mouse: off on 80x24:\n{off_out}"
    );
    Ok(())
}

fn setup_custom_and_muted_sidebar() -> Result<AppState, Box<dyn std::error::Error>> {
    let (mut state, ch_id, _alice_id) = setup_channel_with_alice()?;
    let ch_proj: Channel = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(301), "team_id": Uuid::from_u128(1), "type": "O", "display_name": "Roadmap", "name": "roadmap"
    }))?;
    let ch_noisy: Channel = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(302), "team_id": Uuid::from_u128(1), "type": "O", "display_name": "Noisy", "name": "noisy",
        "total_msg_count": 8, "total_msg_count_root": 8
    }))?;
    let ch_alerts: Channel = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(303), "team_id": Uuid::from_u128(1), "type": "O", "display_name": "Alerts", "name": "alerts",
        "total_msg_count": 4, "total_msg_count_root": 4
    }))?;
    state
        .channels
        .extend([ch_proj.clone(), ch_noisy.clone(), ch_alerts.clone()]);
    for (cid, mentions) in [(ch_noisy.id, 0_u64), (ch_alerts.id, 1_u64)] {
        let member: kerm_chat_api::models::channel::ChannelMember = serde_json::from_value(
            serde_json::json!({
                "channel_id": cid, "user_id": Uuid::from_u128(1), "msg_count": 2, "msg_count_root": 2,
                "mention_count": mentions, "mention_count_root": mentions, "notify_props": { "mark_unread": "mention" }
            }),
        )?;
        state.members.insert(cid, member);
    }
    state.categories = serde_json::from_value(serde_json::json!([
        {"id": "cat-proj", "type": "custom", "display_name": "Projects\x1b[2J", "channel_ids": [ch_proj.id]},
        {"id": "cat-ch", "type": "channels", "display_name": "Channels", "channel_ids": [ch_id]}
    ]))?;
    state.category_order = vec!["cat-proj".to_owned(), "cat-ch".to_owned()];
    state.rebuild_sidebar();
    Ok(state)
}

#[test]
fn custom_categories_and_muted_section_render_cleanly_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_custom_and_muted_sidebar()?;

    let collapsed_out = render_to_string(&state, 80, 24)?;
    assert!(
        collapsed_out.contains("PROJECTS"),
        "missing header:\n{collapsed_out}"
    );
    assert!(
        collapsed_out.contains("MUTED (2)") && collapsed_out.contains("@1"),
        "expected collapsed MUTED (2) with @1:\n{collapsed_out}"
    );
    assert!(
        !collapsed_out.contains("Noisy"),
        "should hide muted rows:\n{collapsed_out}"
    );

    let _ = state.toggle_sidebar_section("muted");
    let expanded_out = render_to_string(&state, 80, 24)?;
    let noisy_line = expanded_out
        .lines()
        .find(|l| l.contains("Noisy"))
        .unwrap_or("");
    let alerts_line = expanded_out
        .lines()
        .find(|l| l.contains("Alerts"))
        .unwrap_or("");
    assert!(
        !noisy_line.is_empty() && !noisy_line.contains(" 6 "),
        "muted channel must suppress plain unread badge:\n{noisy_line}"
    );
    assert!(
        alerts_line.contains("@1"),
        "muted channel must keep @1:\n{alerts_line}"
    );
    Ok(())
}

#[test]
fn sidebar_help_bar_shows_dynamic_mute_and_unmute_hints() -> Result<(), Box<dyn std::error::Error>>
{
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_custom_and_muted_sidebar()?;
    state.focus = FocusPane::Sidebar;

    // Unmuted custom category header -> [m] Mute
    let cat_row = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::Header(h) if h.id == "cat:cat-proj"))
        .ok_or("missing custom category header")?;
    state.selected_row = cat_row;
    let out = render_to_string(&state, 100, 24)?;
    assert!(
        out.contains("m Mute"),
        "expected 'm Mute' on unmuted custom category:\n{out}"
    );

    // Expand MUTED and select muted channel -> m Unmute
    let _ = state.toggle_sidebar_section("muted");
    let muted_ch_row = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::Channel(e) if e.muted))
        .ok_or("missing muted channel row")?;
    state.selected_row = muted_ch_row;
    let out = render_to_string(&state, 100, 24)?;
    assert!(
        out.contains("m Unmute"),
        "expected 'm Unmute' on muted channel:\n{out}"
    );

    // MUTED section header is not mutable -> no mute/unmute hint
    let muted_header_row = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::Header(h) if h.id == "muted"))
        .ok_or("missing muted header")?;
    state.selected_row = muted_header_row;
    let out = render_to_string(&state, 100, 24)?;
    assert!(
        !out.contains("m Mute") && !out.contains("m Unmute"),
        "MUTED header must not show mute hint:\n{out}"
    );
    Ok(())
}

#[test]
fn muted_custom_category_renders_indicator_and_unmute_hint()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_custom_and_muted_sidebar()?;
    state.focus = FocusPane::Sidebar;
    state.categories[0].muted = true;
    state.rebuild_sidebar();
    let muted_cat_row = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::Header(h) if h.id == "cat:cat-proj" && h.muted))
        .ok_or("missing muted custom category header")?;
    state.selected_row = muted_cat_row;
    let out = render_to_string(&state, 100, 24)?;
    assert!(
        out.contains("PROJECTS") && out.contains("🔇") && out.contains("m Unmute"),
        "expected muted custom category header with 🔇 and 'm Unmute':\n{out}"
    );
    Ok(())
}

#[test]
fn drafts_section_channel_indicator_and_help_bar_render_cleanly_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = setup_channel_with_alice()?;
    let root_id = Uuid::from_u128(950);
    state.upsert_local_draft(ch_id, None, "hello \x1b[31mdraft\x1b[0m".to_owned());
    state.upsert_local_draft(ch_id, Some(root_id), "thread wip".to_owned());

    state.main_view = crate::state::MainView::Drafts;
    state.focus = FocusPane::DraftsList;

    let out = render_to_string(&state, 80, 24)?;
    assert!(out.contains("Drafts"), "missing Drafts view/row:\n{out}");
    assert!(out.contains("✎"), "missing draft glyph:\n{out}");
    assert!(out.contains("↳"), "missing thread draft glyph:\n{out}");
    assert!(
        !out.contains("\x1b["),
        "raw ANSI escape leaked into draft preview:\n{out}"
    );
    let ch_line = out.lines().find(|l| l.contains("# alerts")).unwrap_or("");
    assert!(
        ch_line.contains("✎"),
        "channel row with draft should show ✎ indicator:\n{out}"
    );
    let help_line = out.lines().last().unwrap_or("");
    assert!(
        help_line.contains("d Delete") && help_line.contains("↵ Open"),
        "help bar should show d Delete on draft row:\n{help_line}"
    );
    Ok(())
}

#[test]
fn unread_divider_renders_once_and_breaks_author_group_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = setup_channel_with_alice()?;

    let read_ts = 1_765_026_000_000_u64;
    state.stream.buffer.posts = vec![
        make_post(960, ch_id, "already read", read_ts)?,
        make_post(961, ch_id, "first unread", read_ts + 30_000)?,
        make_post(962, ch_id, "second unread", read_ts + 60_000)?,
    ];
    state.unread_divider_at = Some(read_ts);
    state.stream.bump_revision();

    let out = render_to_string(&state, 80, 24)?;
    assert_eq!(
        out.matches("New messages").count(),
        1,
        "expected New messages divider exactly once:\n{out}"
    );
    let read_pos = out.find("already read").ok_or("already read")?;
    let divider_pos = out.find("New messages").ok_or("New messages")?;
    let unread_1_pos = out.find("first unread").ok_or("first unread")?;
    let unread_2_pos = out.find("second unread").ok_or("second unread")?;
    assert!(
        read_pos < divider_pos && divider_pos < unread_1_pos && unread_1_pos < unread_2_pos,
        "divider must sit between last read and first unread post:\n{out}"
    );
    let after_divider = &out[divider_pos..unread_1_pos];
    assert!(
        after_divider.contains("alice"),
        "first unread post must break 5-minute author grouping and show header:\n{out}"
    );
    Ok(())
}

#[test]
fn unread_divider_renders_below_date_divider_on_day_boundary_at_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = setup_channel_with_alice()?;

    let day_1_ts = 1_765_026_000_000_u64;
    let day_2_ts = day_1_ts + 24 * 60 * 60 * 1_000;
    let day_2_label = crate::format::format_date(day_2_ts);
    state.stream.buffer.posts = vec![
        make_post(963, ch_id, "yesterday read", day_1_ts)?,
        make_post(964, ch_id, "today unread", day_2_ts)?,
    ];
    state.unread_divider_at = Some(day_1_ts);
    state.stream.bump_revision();

    let out = render_to_string(&state, 80, 24)?;
    assert_eq!(
        out.matches("New messages").count(),
        1,
        "expected New messages divider once on day boundary:\n{out}"
    );
    let day_2_pos = out.find(&day_2_label).ok_or("day 2 date divider")?;
    let new_msg_pos = out.find("New messages").ok_or("New messages")?;
    let today_pos = out.find("today unread").ok_or("today unread")?;
    assert!(
        day_2_pos < new_msg_pos && new_msg_pos < today_pos,
        "date divider must appear above New messages divider:\n{out}"
    );
    Ok(())
}

#[test]
fn unread_divider_omitted_when_none_or_all_posts_read_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = setup_channel_with_alice()?;
    let ts = 1_765_026_000_000_u64;
    state.stream.buffer.posts = vec![
        make_post(970, ch_id, "older read", ts - 60_000)?,
        make_post(971, ch_id, "latest read", ts)?,
    ];

    state.unread_divider_at = None;
    state.stream.bump_revision();
    let out_none = render_to_string(&state, 80, 24)?;
    assert!(
        !out_none.contains("New messages"),
        "divider must not render when unread_divider_at is None:\n{out_none}"
    );

    state.unread_divider_at = Some(ts);
    state.stream.bump_revision();
    let out_all_read = render_to_string(&state, 80, 24)?;
    assert!(
        !out_all_read.contains("New messages"),
        "divider must not render when all posts have create_at <= unread_divider_at:\n{out_all_read}"
    );
    Ok(())
}

#[test]
fn search_modal_empty_search_tab_shows_search_footer_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ..) = setup_channel_with_alice()?;
    state.overlay = Overlay::Search(Box::new(crate::state::SearchModalState::open_search(
        "",
        &state.theme,
        &state.keymap.common,
    )));
    let out = render_to_string(&state, 80, 24)?;
    assert!(
        out.contains("↵ Search") && !out.contains("↵ Jump"),
        "empty Search tab should show ↵ Search:\n{out}"
    );
    Ok(())
}

#[test]
fn search_modal_renders_search_loading_results_and_saved_tabs_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::SearchModalState;
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, alice_id) = setup_channel_with_alice()?;

    let mut modal = SearchModalState::open_search("deploy", &state.theme, &state.keymap.common);
    modal.submitted_query = "deploy".to_owned();
    modal.loading = true;
    state.overlay = Overlay::Search(Box::new(modal.clone()));
    let loading_out = render_to_string(&state, 80, 24)?;
    assert!(
        loading_out.contains("Search & Saved") && loading_out.contains("Loading..."),
        "expected loading spinner state:\n{loading_out}"
    );

    // Search results with ANSI payload, thread cue, and has_limitation
    let mut reply: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(960),
        "channel_id": ch_id,
        "user_id": alice_id,
        "root_id": Uuid::from_u128(959),
        "message": "deploy :rocket: \x1b[31mprod\x1b[0m now",
        "create_at": 1_700_000_000_000_u64
    }))?;
    modal.loading = false;
    modal.limitations.search = true;
    modal.results = vec![reply.clone()];
    state.overlay = Overlay::Search(Box::new(modal));
    let results_out = render_to_string(&state, 80, 24)?;
    assert!(
        results_out.contains("#alerts") && results_out.contains("↳"),
        "expected channel label and thread cue:\n{results_out}"
    );
    assert!(
        results_out.contains("deploy 🚀")
            && results_out.contains("prod now")
            && !results_out.contains("\x1b["),
        "expected sanitized preview with resolved emoji and no ANSI escapes:\n{results_out}"
    );
    assert!(
        results_out.contains("History limited"),
        "expected has_limitation notice:\n{results_out}"
    );

    // Saved tab renders [Ctrl+D] Unsave footer
    reply.root_id = None;
    let mut saved_modal = SearchModalState::open_saved(&state.theme, &state.keymap.common);
    saved_modal.saved_loaded = true;
    saved_modal.saved_posts = vec![reply];
    state.overlay = Overlay::Search(Box::new(saved_modal));
    let saved_out = render_to_string(&state, 80, 24)?;
    assert!(
        saved_out.contains("Ctrl+D") && saved_out.contains("Unsave"),
        "expected Ctrl+D Unsave hint on Saved tab:\n{saved_out}"
    );
    Ok(())
}

#[test]
fn search_modal_french_saved_tab_fits_footer_and_empty_state_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("fr");
    let (mut state, ..) = setup_channel_with_alice()?;

    let mut saved_modal =
        crate::state::SearchModalState::open_saved(&state.theme, &state.keymap.common);
    saved_modal.saved_loaded = true;
    saved_modal.limitations.search = true; // must NOT leak onto Saved tab
    state.overlay = Overlay::Search(Box::new(saved_modal));

    let out = render_to_string(&state, 80, 24)?;
    assert!(
        out.contains("Esc Fermer"),
        "French Saved footer clipped Esc Fermer on 80x24:\n{out}"
    );
    assert!(
        out.contains("Ctrl+D Retirer"),
        "French Saved footer missing Ctrl+D Retirer on 80x24:\n{out}"
    );
    assert!(
        out.contains("Aucun message sauvé") && out.contains("enregistrer."),
        "French Saved empty state should render cleanly without clipping:\n{out}"
    );
    assert!(
        !out.contains("Historique limité"),
        "search_has_limitation must not leak onto Saved tab:\n{out}"
    );
    Ok(())
}

#[test]
fn search_modal_trailing_blank_row_on_odd_height_does_not_jump_on_click()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{Modifiers, MouseButton, MouseEvent, MouseEventKind};

    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, alice_id) = setup_channel_with_alice()?;
    let posts: Vec<Post> = (0_u128..8)
        .map(|i| {
            serde_json::from_value(serde_json::json!({
                "id": Uuid::from_u128(970 + i),
                "channel_id": ch_id,
                "user_id": alice_id,
                "message": format!("result {i}"),
                "create_at": 1_700_000_000_000_u64 + u64::try_from(i).unwrap_or(0)
            }))
        })
        .collect::<Result<_, _>>()?;
    let mut modal =
        crate::state::SearchModalState::open_search("result", &state.theme, &state.keymap.common);
    modal.submitted_query = "result".to_owned();
    modal.results = posts;
    state.overlay = Overlay::Search(Box::new(modal));

    // Render at 80x23 so the modal results area has odd height (11 rows -> 5 visible 2-line items + 1 blank row)
    let _ = render_to_string(&state, 80, 23)?;
    let regions = state.layout.get();
    assert_eq!(regions.overlay_list.height % 2, 0);
    let trailing_blank_y = regions.overlay_list.y + regions.overlay_list.height;
    assert!(trailing_blank_y < regions.overlay_modal.y + regions.overlay_modal.height);

    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: regions.overlay_list.x + 1,
        row: trailing_blank_y,
        modifiers: Modifiers::NONE,
    };
    let effects = crate::action::reduce(&mut state, crate::action::Action::Mouse(click));
    assert_eq!(effects, Vec::new());
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.selected == 0));
    Ok(())
}

#[test]
fn search_modal_renders_highlighted_snippets_count_badge_and_loading_more_footer()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, alice_id) = setup_channel_with_alice()?;

    let p1: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(981),
        "channel_id": ch_id,
        "user_id": alice_id,
        "message": "Deploy 🚀 release to Genève now",
        "create_at": 1_700_000_000_000_u64
    }))?;
    let p2: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(982),
        "channel_id": ch_id,
        "user_id": alice_id,
        "message": "Second deploy checklist item",
        "create_at": 1_700_000_010_000_u64
    }))?;

    let mut modal =
        crate::state::SearchModalState::open_search("deploy", &state.theme, &state.keymap.common);
    modal.submitted_query = "deploy".to_owned();
    modal.results = vec![p1.clone(), p2];
    modal.matches.insert(p1.id, vec!["Deploy".to_owned()]);
    modal.pagination.has_more = true;
    modal.pagination.loading_more = true;
    modal.selected = 0;
    state.overlay = Overlay::Search(Box::new(modal));

    for (w, h) in [(80, 24), (120, 36)] {
        assert_search_highlight_and_footer(&state, w, h)?;
    }
    Ok(())
}

fn assert_search_highlight_and_footer(
    state: &AppState,
    w: u16,
    h: u16,
) -> Result<(), Box<dyn std::error::Error>> {
    use ratatui::style::Modifier;

    let buf = render_to_buffer(state, w, h)?;
    let out = render_to_string(state, w, h)?;

    assert!(out.contains("2+"), "expected '2+' badge on {w}x{h}:\n{out}");
    assert!(
        out.contains("Loading more results..."),
        "expected loading_more footer on {w}x{h}:\n{out}"
    );

    let mut found_selected_hi = false;
    let mut found_unselected_hi = false;
    for y in 0..h {
        if let Some(cols) = find_ascii_columns(&buf, y, "Deploy")
            && buf[(cols.start, y)]
                .modifier
                .contains(Modifier::BOLD | Modifier::UNDERLINED)
        {
            found_selected_hi = true;
        }
        if let Some(cols) = find_ascii_columns(&buf, y, "deploy") {
            let cell = &buf[(cols.start, y)];
            if cell.fg == state.theme.accent && cell.modifier.contains(Modifier::BOLD) {
                found_unselected_hi = true;
            }
        }
    }
    assert!(found_selected_hi, "missing selected highlight at {w}x{h}");
    assert!(
        found_unselected_hi,
        "missing unselected highlight at {w}x{h}"
    );
    Ok(())
}

fn render_to_buffer(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<ratatui::buffer::Buffer, std::convert::Infallible> {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| draw(frame, state))?;
    Ok(terminal.backend().buffer().clone())
}

fn find_ascii_columns(
    buf: &ratatui::buffer::Buffer,
    y: u16,
    needle: &str,
) -> Option<std::ops::Range<u16>> {
    let width = buf.area.width;
    let len = u16::try_from(needle.len()).ok()?;
    for start in 0..=width.saturating_sub(len) {
        let matches = needle.as_bytes().iter().enumerate().all(|(i, &byte)| {
            let x = start + u16::try_from(i).unwrap_or(0);
            let sym = buf[(x, y)].symbol().as_bytes();
            sym.len() == 1 && sym[0].eq_ignore_ascii_case(&byte)
        });
        if matches {
            return Some(start..(start + len));
        }
    }
    None
}

fn assert_monochrome_warning_alert(
    buf: &ratatui::buffer::Buffer,
    context: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    use ratatui::style::{Color, Modifier};

    let area = buf.area;
    let rows: Vec<String> = (0..area.height)
        .map(|y| {
            (0..area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect();
    let full = rows.join("\n");

    let header_y = rows
        .iter()
        .position(|row| row.to_ascii_lowercase().contains("warning"))
        .ok_or_else(|| format!("{context}: missing Warning header row:\n{full}"))?;
    let body_y = rows
        .iter()
        .position(|row| row.contains("Watch out"))
        .ok_or_else(|| format!("{context}: missing Watch out body row:\n{full}"))?;

    for (label, y) in [("header", header_y), ("body", body_y)] {
        let y_u16 = u16::try_from(y).unwrap_or(0);
        for x in 0..area.width {
            let cell = &buf[(x, y_u16)];
            assert_eq!(
                cell.fg,
                Color::Reset,
                "{context}: {label} cell ({x}, {y}) symbol={:?} should use Color::Reset fg, got {:?}\n{full}",
                cell.symbol(),
                cell.fg,
            );
        }
    }

    let header_y_u16 = u16::try_from(header_y).unwrap_or(0);
    let warning_cols = find_ascii_columns(buf, header_y_u16, "Warning")
        .ok_or_else(|| format!("{context}: missing exact Warning columns:\n{full}"))?;
    for x in warning_cols {
        let cell = &buf[(x, header_y_u16)];
        assert_eq!(
            cell.fg,
            Color::Reset,
            "{context}: Warning cell ({x}, {header_y}) should use Color::Reset fg\n{full}",
        );
        assert!(
            cell.modifier.contains(Modifier::BOLD),
            "{context}: Warning cell ({x}, {header_y}) symbol={:?} should be BOLD, got {:?}\n{full}",
            cell.symbol(),
            cell.modifier,
        );
    }
    Ok(())
}

const GFM_WARNING_ALERT_MD: &str = "> [!WARNING]\n> Watch out";

#[test]
fn monochrome_markdown_warning_alert_in_post_uses_default_fg()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = setup_channel_with_alice()?;
    state.theme = kerm_tui::Theme::monochrome();
    state.stream.buffer.posts = vec![make_post(
        980,
        ch_id,
        GFM_WARNING_ALERT_MD,
        1_765_026_000_000,
    )?];
    state.stream.bump_revision();

    let buf = render_to_buffer(&state, 100, 24)?;
    assert_monochrome_warning_alert(&buf, "post")
}

#[test]
fn monochrome_markdown_warning_alert_in_permalink_quote_uses_default_fg()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, alice_id) = setup_channel_with_alice()?;
    state.theme = kerm_tui::Theme::monochrome();
    let quoted_id = Uuid::from_u128(981);
    let permalink_post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(982),
        "channel_id": ch_id,
        "user_id": alice_id,
        "message": format!("See https://acme.kchat.infomaniak.com/acme/pl/{quoted_id}"),
        "create_at": 1_765_026_010_000_u64,
        "metadata": {
            "embeds": [{
                "type": "permalink",
                "data": {
                    "post_id": quoted_id,
                    "channel_id": ch_id,
                    "channel_display_name": "alerts",
                    "channel_type": "O",
                    "post": {
                        "id": quoted_id,
                        "channel_id": ch_id,
                        "user_id": alice_id,
                        "message": GFM_WARNING_ALERT_MD,
                        "create_at": 1_765_025_000_000_u64
                    }
                }
            }]
        }
    }))?;
    state.stream.buffer.posts = vec![permalink_post];
    state.stream.bump_revision();

    let buf = render_to_buffer(&state, 100, 24)?;
    assert_monochrome_warning_alert(&buf, "permalink quote")
}

#[test]
fn monochrome_markdown_warning_alert_in_markdown_preview_uses_default_fg()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ..) = setup_channel_with_alice()?;
    state.theme = kerm_tui::Theme::monochrome();
    state.overlay = Overlay::MediaPreview(Box::new(crate::state::MediaPreviewState {
        request_id: 983,
        subdomain: kerm_chat_api::Subdomain::parse("acme")?,
        gallery: Vec::new(),
        gallery_index: 0,
        title: "alert.md".to_owned(),
        subtitle: "24 B".to_owned(),
        content: crate::state::MediaPreviewContent::Text {
            raw: GFM_WARNING_ALERT_MD.to_owned(),
            scroll: 0,
            scroll_x: 0,
            is_markdown: true,
            truncated: false,
        },
        open_file: None,
        open_url: None,
        text_cache: crate::state::MediaPreviewTextCache::default(),
    }));

    let buf = render_to_buffer(&state, 100, 24)?;
    assert_monochrome_warning_alert(&buf, "markdown preview")
}

#[test]
fn colored_theme_markdown_warning_alert_uses_theme_warning_color()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = setup_channel_with_alice()?;
    let expected_fg = state.theme.status_away;
    assert_ne!(expected_fg, ratatui::style::Color::Reset);
    state.stream.buffer.posts = vec![make_post(
        984,
        ch_id,
        GFM_WARNING_ALERT_MD,
        1_765_026_000_000,
    )?];
    state.stream.bump_revision();

    let buf = render_to_buffer(&state, 100, 24)?;
    let (header_y, warning_cols) = (0..buf.area.height)
        .find_map(|y| find_ascii_columns(&buf, y, "Warning").map(|cols| (y, cols)))
        .ok_or("missing Warning header columns")?;
    for x in warning_cols {
        let cell = &buf[(x, header_y)];
        assert_eq!(
            cell.fg,
            expected_fg,
            "colored theme Warning cell ({x}, {header_y}) symbol={:?} should use theme.status_away ({expected_fg:?})",
            cell.symbol(),
        );
        assert!(
            cell.modifier.contains(ratatui::style::Modifier::BOLD),
            "colored theme Warning cell ({x}, {header_y}) symbol={:?} should be BOLD",
            cell.symbol(),
        );
    }
    Ok(())
}

#[test]
fn dst_transition_midnight_messages_render_correct_times_and_date_separators()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = setup_channel_with_alice()?;

    // Europe/Zurich 2026 DST transitions around 22:30 UTC:
    // Spring forward (2026-03-29): CET +01:00 -> 2026-03-28 23:30; CEST +02:00 -> 2026-03-30 00:30
    // Fall back      (2026-10-25): CEST +02:00 -> 2026-10-25 00:30; CET +01:00 -> 2026-10-25 23:30
    state.stream.buffer.posts = vec![
        make_post(990, ch_id, "before spring dst", 1_774_737_000_000)?,
        make_post(991, ch_id, "after spring dst", 1_774_823_400_000)?,
        make_post(992, ch_id, "before fall dst", 1_792_881_000_000)?,
        make_post(993, ch_id, "after fall dst", 1_792_967_400_000)?,
    ];
    state.stream.bump_revision();

    let out =
        kerm_tui::with_timezone_override("Europe/Zurich", || render_to_string(&state, 100, 40))
            .map_err(std::io::Error::other)??;

    let d_mar28 = out.find("2026-03-28").ok_or("missing 2026-03-28 divider")?;
    let d_mar30 = out.find("2026-03-30").ok_or("missing 2026-03-30 divider")?;
    let d_oct25 = out.find("2026-10-25").ok_or("missing 2026-10-25 divider")?;
    assert!(d_mar28 < d_mar30 && d_mar30 < d_oct25, "{out}");
    assert!(!out.contains("2026-03-29"), "unexpected 2026-03-29:\n{out}");
    assert!(!out.contains("2026-10-24"), "unexpected 2026-10-24:\n{out}");
    assert_eq!(out.matches("2026-10-25").count(), 1, "{out}");

    let pre_spring = &out[d_mar28..d_mar30];
    let post_spring = &out[d_mar30..d_oct25];
    let oct25_block = &out[d_oct25..];
    assert!(
        pre_spring.contains("23:30") && pre_spring.contains("before spring dst"),
        "{pre_spring}"
    );
    assert!(
        post_spring.contains("00:30") && post_spring.contains("after spring dst"),
        "{post_spring}"
    );
    let fall_0030 = oct25_block
        .find("00:30")
        .ok_or("missing 00:30 before fall-back")?;
    let fall_2330 = oct25_block
        .find("23:30")
        .ok_or("missing 23:30 after fall-back")?;
    assert!(
        fall_0030 < fall_2330
            && oct25_block.contains("before fall dst")
            && oct25_block.contains("after fall dst"),
        "{oct25_block}"
    );
    Ok(())
}

#[test]
fn markdown_post_uses_theme_tokens_and_omits_gutter_on_hard_wrapped_url_continuation()
-> Result<(), Box<dyn std::error::Error>> {
    use ratatui::style::{Color, Modifier};

    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _) = setup_channel_with_alice()?;
    let long_url =
        "https://example.com/very/long/path/segment/that/must/hard/wrap/cleanly/without/gutter";
    state.stream.buffer.posts = vec![make_post(
        995,
        ch_id,
        &format!("# Heading\nInline `code` and {long_url}"),
        1_765_026_000_000,
    )?];
    state.stream.bump_revision();

    let buf = render_to_buffer(&state, 80, 24)?;
    let rows: Vec<String> = (0..buf.area.height)
        .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect())
        .collect();
    let full = rows.join("\n");
    let find_cells = |needle: &str| {
        (0..buf.area.height)
            .find_map(|y| find_ascii_columns(&buf, y, needle).map(|cols| (y, cols)))
            .ok_or_else(|| format!("missing {needle}:\n{full}"))
    };

    let (h_y, h_cols) = find_cells("Heading")?;
    assert!(
        h_cols
            .into_iter()
            .all(|x| buf[(x, h_y)].bg != Color::Cyan && buf[(x, h_y)].fg == state.theme.accent)
    );
    let (c_y, c_cols) = find_cells("code")?;
    assert!(c_cols.into_iter().all(|x| {
        buf[(x, c_y)].bg != Color::Black && buf[(x, c_y)].fg == state.theme.accent_secondary
    }));
    let (u_y, u_cols) = find_cells("https://example.com")?;
    assert!(u_cols.into_iter().all(|x| {
        buf[(x, u_y)].fg == state.theme.accent_secondary
            && buf[(x, u_y)].modifier.contains(Modifier::UNDERLINED)
    }));

    let cont_row = rows
        .iter()
        .find(|row| row.contains("without/gutter"))
        .ok_or_else(|| format!("missing URL continuation row:\n{full}"))?;
    let main_x = usize::from(state.layout.get().messages.x);
    let prefix_slice: String = cont_row.chars().skip(main_x).take(4).collect();
    assert_eq!(prefix_slice, "    ", "got {prefix_slice:?} in:\n{full}");
    Ok(())
}

#[test]
fn help_modal_and_help_bar_render_direct_focus_and_write_hints_at_80x24_and_120x36()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;

    // Sidebar and Messages help bars show the write hint and never clip `/?` on 80x24 or 120x36.
    for (locale, label) in [("en", "Write"), ("fr", "Écrire")] {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        let compact = format!("i {label}");
        let bracketed = format!("[i] {label}");
        for (width, height) in [(80, 24), (120, 36)] {
            for pane in [FocusPane::Sidebar, FocusPane::Messages] {
                state.focus = pane;
                let out = render_to_string(&state, width, height)?;
                let last_line = out.lines().last().unwrap_or_default();
                assert!(
                    last_line.contains(&compact) || last_line.contains(&bracketed),
                    "expected write hint in {pane:?} help bar ({locale}) at {width}x{height}:\n{last_line}"
                );
                assert!(
                    last_line.contains("/?"),
                    "expected pinned /? in {pane:?} help bar ({locale}) at {width}x{height}:\n{last_line}"
                );
            }

            // `/help` modal renders compact `Alt+1..5 · i` direct focus row cleanly.
            state.open_overlay(Overlay::Help);
            let help_out = render_to_string(&state, width, height)?;
            assert!(
                help_out.contains("Alt+1..5") && help_out.contains("· i"),
                "expected direct focus row in /help ({locale}) at {width}x{height}:\n{help_out}"
            );
            state.dismiss_overlay();
        }
    }
    Ok(())
}

fn setup_osc8_state(
    message: &str,
    osc8_hyperlinks: bool,
) -> Result<AppState, Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.osc8_hyperlinks = osc8_hyperlinks;
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"general","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    state.stream.buffer.posts = vec![make_post(1, ch_id, message, 1_765_026_000_000)?];
    state.stream.bump_revision();
    Ok(state)
}

fn render_buffer(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<ratatui::buffer::Buffer, std::convert::Infallible> {
    let mut terminal = Terminal::new(TestBackend::new(width, height))?;
    terminal.draw(|frame| draw(frame, state))?;
    Ok(terminal.backend().buffer().clone())
}

fn buffer_region_text(buf: &ratatui::buffer::Buffer, region: &kerm_tui::HyperlinkRegion) -> String {
    (region.col..region.col.saturating_add(region.width))
        .map(|x| buf[(x, region.row)].symbol())
        .collect()
}

#[test]
fn osc8_compact_markdown_link_records_exact_cells_and_emits_osc8_overlay()
-> Result<(), Box<dyn std::error::Error>> {
    let state = setup_osc8_state("Check [Ratatui](https://ratatui.rs/) docs", true)?;
    let buf = render_buffer(&state, 100, 24)?;
    let screen: String = (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(screen.contains("Check Ratatui docs"), "screen:\n{screen}");
    assert!(
        !screen.contains("(https://ratatui.rs/)"),
        "compact link must omit URL suffix:\n{screen}"
    );

    let regions = state.hyperlink_regions.borrow();
    assert_eq!(regions.len(), 1, "expected 1 region, got {regions:?}");
    let region = &regions[0];
    assert_eq!(region.url, "https://ratatui.rs/");
    assert_eq!(buffer_region_text(&buf, region), "Ratatui");

    let mut out = Vec::new();
    kerm_tui::write_osc8_overlays(&mut out, &buf, &regions)?;
    let emitted = String::from_utf8_lossy(&out);
    let open = format!("\x1b]8;id=kerm-{};https://ratatui.rs/\x1b\\", region.id);
    assert!(emitted.contains(&open), "missing OSC 8 open in {emitted:?}");
    assert!(emitted.contains("Ratatui"), "missing label in {emitted:?}");
    assert!(
        emitted.contains("\x1b]8;;\x1b\\"),
        "missing OSC 8 close in {emitted:?}"
    );
    Ok(())
}

#[test]
fn osc8_disabled_renders_fallback_label_and_url_without_regions()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = setup_osc8_state("Check [Ratatui](https://ratatui.rs/) docs", false)?;
    let out = render_to_string(&state, 100, 24)?;
    assert!(
        out.contains("Ratatui (https://ratatui.rs/)"),
        "expected fallback label (url):\n{out}"
    );
    assert!(state.hyperlink_regions.borrow().is_empty());

    // Toggling osc8_hyperlinks invalidates the stream render cache cleanly.
    state.osc8_hyperlinks = true;
    let compact = render_to_string(&state, 100, 24)?;
    assert!(!compact.contains("(https://ratatui.rs/)"));
    assert_eq!(state.hyperlink_regions.borrow().len(), 1);
    Ok(())
}

#[test]
fn osc8_overlay_suppresses_hyperlink_regions() -> Result<(), Box<dyn std::error::Error>> {
    let mut state = setup_osc8_state("Check [Ratatui](https://ratatui.rs/) docs", true)?;
    state.overlay = Overlay::Help;
    let _ = render_buffer(&state, 100, 24)?;
    assert!(state.hyperlink_regions.borrow().is_empty());
    Ok(())
}

#[test]
fn osc8_wrapped_long_url_shares_id_across_rows() -> Result<(), Box<dyn std::error::Error>> {
    let long_url = "https://example.com/very/long/path/wrapping/cleanly/across/two/terminal/rows";
    let state = setup_osc8_state(long_url, true)?;
    let buf = render_buffer(&state, 80, 24)?;
    let regions = state.hyperlink_regions.borrow();
    assert_eq!(
        regions.len(),
        2,
        "expected 2 wrapped regions, got {regions:?}"
    );
    assert_eq!(regions[0].id, regions[1].id);
    assert_eq!(regions[0].url, long_url);
    assert_eq!(regions[1].url, long_url);
    assert_eq!(regions[1].row, regions[0].row + 1);
    let reassembled = format!(
        "{}{}",
        buffer_region_text(&buf, &regions[0]),
        buffer_region_text(&buf, &regions[1])
    );
    assert_eq!(reassembled, long_url);
    Ok(())
}

#[test]
fn osc8_bare_url_with_underscores_records_single_full_region()
-> Result<(), Box<dyn std::error::Error>> {
    let wiki = "https://en.wikipedia.org/wiki/Rust_(programming_language)";
    let state = setup_osc8_state(&format!("See {wiki}"), true)?;
    let buf = render_buffer(&state, 120, 24)?;
    let regions = state.hyperlink_regions.borrow();
    assert_eq!(regions.len(), 1, "expected 1 region, got {regions:?}");
    assert_eq!(regions[0].url, wiki);
    assert_eq!(buffer_region_text(&buf, &regions[0]), wiki);
    Ok(())
}

#[test]
fn osc8_split_view_records_channel_and_thread_links_with_disjoint_ids()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = setup_osc8_state("Channel [Docs](https://docs.example/)", true)?;
    let ch_id = state.active_channel_id.ok_or("missing active channel")?;
    let root = make_post(
        10,
        ch_id,
        "Root [Spec](https://spec.example/)",
        1_765_026_000_000,
    )?;
    let reply = make_post(
        11,
        ch_id,
        "Reply [Guide](https://guide.example/)",
        1_765_026_060_000,
    )?;
    let _ = state.open_thread(ch_id, root.clone());
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.session.loading = false;
        thread.stream.buffer.posts = vec![root, reply];
        thread.stream.bump_revision();
    }

    let buf = render_buffer(&state, 120, 24)?;
    let regions = state.hyperlink_regions.borrow();
    let docs = regions
        .iter()
        .find(|r| r.url == "https://docs.example/")
        .ok_or("missing channel link region")?;
    let spec = regions
        .iter()
        .find(|r| r.url == "https://spec.example/")
        .ok_or("missing thread root link region")?;
    let guide = regions
        .iter()
        .find(|r| r.url == "https://guide.example/")
        .ok_or("missing thread reply link region")?;

    assert_eq!(buffer_region_text(&buf, docs), "Docs");
    assert_eq!(buffer_region_text(&buf, spec), "Spec");
    assert_eq!(buffer_region_text(&buf, guide), "Guide");
    assert_ne!(docs.id, spec.id);
    assert_ne!(docs.id, guide.id);
    assert_ne!(spec.id, guide.id);
    Ok(())
}

fn has_hyperlink_url(state: &AppState, url: &str) -> bool {
    state
        .hyperlink_regions
        .borrow()
        .iter()
        .any(|r| r.url == url)
}

#[test]
fn osc8_banner_toast_prunes_occluded_hyperlinks_without_affecting_thread_pane()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = setup_osc8_state("Older filler", true)?;
    let ch_id = state.active_channel_id.ok_or("missing active channel")?;
    let mut posts: Vec<Post> = (1_u128..=16)
        .map(|i| {
            let ts = 1_765_026_000_000 + u64::try_from(i).unwrap_or(0) * 60_000;
            make_post(i, ch_id, &format!("Filler message {i}"), ts)
        })
        .collect::<Result<_, _>>()?;
    posts.push(make_post(
        99,
        ch_id,
        "Bottom [Hidden](https://hidden.example/)",
        1_765_027_000_000,
    )?);
    state.stream.buffer.posts = posts;
    state.stream.bump_revision();

    let root = make_post(200, ch_id, "Thread [Visible](https://visible.example/)", 1)?;
    let _ = state.open_thread(ch_id, root);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.session.loading = false;
        thread.stream.bump_revision();
    }

    let _ = render_buffer(&state, 120, 24)?;
    assert!(has_hyperlink_url(&state, "https://hidden.example/"));
    assert!(has_hyperlink_url(&state, "https://visible.example/"));

    state.set_error(format!(
        "Network error while sending message: {}",
        "retrying connection ".repeat(8)
    ));
    let _ = render_buffer(&state, 120, 24)?;
    assert!(!has_hyperlink_url(&state, "https://hidden.example/"));
    assert!(has_hyperlink_url(&state, "https://visible.example/"));
    Ok(())
}

#[test]
fn server_slash_commands_completion_and_ephemeral_toast_render_on_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.server_commands = vec![
        kerm_chat_core::command::ServerCommand {
            name: "header".to_owned(),
            hint: "[text]".to_owned(),
            description: "Edit channel header".to_owned(),
        },
        kerm_chat_core::command::ServerCommand {
            name: "leave".to_owned(),
            hint: String::new(),
            description: "Leave channel".to_owned(),
        },
    ];
    state.rebuild_sidebar();

    // 1. Server slash command in completion strip
    state.composer.insert_str("/hea");
    let completion_out = render_to_string(&state, 80, 24)?;
    assert!(completion_out.contains("/header"));
    assert!(!completion_out.contains('\x1b'));

    // 2. Ephemeral command info toast banner
    state.clear_composer();
    state.set_info("Channel header updated.".to_owned());
    let toast_out = render_to_string(&state, 80, 24)?;
    assert!(toast_out.contains("Channel header updated."));
    assert!(toast_out.contains("Esc Dismiss"));
    Ok(())
}

#[test]
fn thread_slash_completion_strip_and_ghost_render_on_narrow_and_wide_without_layout_shift()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.load_status = LoadStatus::Ready;
    state.server_commands = vec![kerm_chat_core::command::ServerCommand {
        name: "shrug".to_owned(),
        hint: "[text]".to_owned(),
        description: "Append shrug".to_owned(),
    }];
    state.rebuild_sidebar();

    let root = make_post(301, ch_id, "Root message", 1_765_027_000_000)?;
    state.open_thread(ch_id, root);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.session.loading = false;
        thread.stream.bump_revision();
    }

    for (w, h) in [(80, 24), (120, 36)] {
        state.clear_thread_composer();
        let _ = render_to_string(&state, w, h)?;
        let baseline_stream = state.layout.get().thread_stream;

        state.replace_thread_composer_text("/shr");
        let out = render_to_string(&state, w, h)?;
        assert_eq!(
            state.layout.get().thread_stream,
            baseline_stream,
            "slash completion strip must not shift thread stream at {w}x{h}"
        );
        assert!(
            out.contains("/shrug"),
            "expected /shrug in strip at {w}x{h}"
        );
        assert!(
            out.contains("ug"),
            "expected ghost suffix in composer at {w}x{h}"
        );
        assert!(!out.contains('\x1b'));
    }
    Ok(())
}

#[test]
fn thread_typing_renders_in_open_thread_and_stays_isolated_from_main_composer()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    let ch: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"general","name":"general"}"#,
    )?;
    let ch_id = ch.id;
    let alice: kerm_chat_api::models::user::User = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440010","username":"alice"}"#,
    )?;
    let bob: kerm_chat_api::models::user::User =
        serde_json::from_str(r#"{"id":"550e8400-e29b-41d4-a716-446655440011","username":"bob"}"#)?;
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.users.insert(alice.id, alice.clone());
    state.users.insert(bob.id, bob.clone());
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();

    let root = make_post(301, ch_id, "Root message", 1_765_027_000_000)?;
    let root_id = root.id;
    state.open_thread(ch_id, root);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.session.loading = false;
        thread.stream.bump_revision();
    }

    let fmt = |name: &str| {
        crate::i18n::format_typing_indicator(&crate::state::TypingIndicator::Single(Some(
            name.to_owned(),
        )))
    };
    state.record_typing(ch_id, Some(root_id), alice.id);
    assert_eq!(state.typing_indicator(), None);
    assert_eq!(
        state.thread_typing_indicator(ch_id, root_id),
        Some(crate::state::TypingIndicator::Single(Some(
            "alice".to_owned()
        )))
    );
    assert!(render_to_string(&state, 130, 32)?.contains(&fmt("alice")));

    state.record_typing(ch_id, None, bob.id);
    assert_eq!(
        state.typing_indicator(),
        Some(crate::state::TypingIndicator::Single(Some(
            "bob".to_owned()
        )))
    );
    let out_both = render_to_string(&state, 130, 32)?;
    assert!(out_both.contains(&fmt("alice")) && out_both.contains(&fmt("bob")));
    Ok(())
}

#[test]
fn sidebar_show_more_renders_cleanly_at_80x24_and_highlights_when_focused()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    for i in 1_u128..=20 {
        let ch: Channel = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(50_000 + i),
            "team_id": Uuid::from_u128(1),
            "type": "O",
            "display_name": format!("chan-{i:02}"),
            "name": format!("chan-{i:02}"),
        }))?;
        state.channels.push(ch);
    }
    state.active_channel_id = Some(state.channels[0].id);
    state.rebuild_sidebar();
    let show_more_idx = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, crate::state::SidebarRow::ShowMore { remaining: 5, .. }))
        .ok_or("missing ShowMore(+5) row")?;
    state.selected_row = show_more_idx;
    state.focus = FocusPane::Sidebar;

    let out = render_to_string(&state, 80, 24)?;
    let show_more_line = out
        .lines()
        .find(|line| line.contains("Show more (+5)"))
        .ok_or_else(|| format!("expected 'Show more (+5)' row in 80x24 render:\n{out}"))?;
    assert!(
        show_more_line.contains("▎") && show_more_line.contains("▾ Show more (+5)"),
        "expected focused selection bar and chevron on ShowMore row: {show_more_line:?}"
    );
    Ok(())
}

fn seeded_media_preview_state(
    content: crate::state::MediaPreviewContent,
    open_file: Option<(&str, &str)>,
) -> Result<AppState, Box<dyn std::error::Error>> {
    use kerm_chat_api::models::server::Server;

    let team_id = Uuid::from_u128(1);
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.servers = vec![serde_json::from_value::<Server>(serde_json::json!({
        "id": Uuid::from_u128(2),
        "name": "acme",
        "display_name": "Acme",
        "team_id": team_id,
    }))?];
    let ch: Channel = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(10),
        "team_id": team_id,
        "type": "O",
        "display_name": "General",
        "name": "general",
    }))?;
    state.active_channel_id = Some(ch.id);
    state.channels = vec![ch];
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    state.open_overlay(Overlay::MediaPreview(Box::new(
        crate::state::MediaPreviewState {
            request_id: 1,
            subdomain: kerm_chat_api::Subdomain::parse("acme")?,
            gallery: Vec::new(),
            gallery_index: 0,
            title: "notes.md".to_owned(),
            subtitle: "32 B".to_owned(),
            content,
            open_file: open_file.map(|(id, name)| (id.to_owned(), name.to_owned())),
            open_url: None,
            text_cache: crate::state::MediaPreviewTextCache::default(),
        },
    )));
    Ok(state)
}

fn text_preview_content(raw: &str) -> crate::state::MediaPreviewContent {
    crate::state::MediaPreviewContent::Text {
        raw: raw.to_owned(),
        scroll: 0,
        scroll_x: 0,
        is_markdown: false,
        truncated: false,
    }
}

#[test]
fn media_preview_subtitle_shows_truncated_notice_when_text_is_truncated()
-> Result<(), Box<dyn std::error::Error>> {
    use rust_i18n::t;

    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    state.overlay = Overlay::MediaPreview(Box::new(crate::state::MediaPreviewState {
        request_id: 22,
        subdomain: kerm_chat_api::Subdomain::parse("acme")?,
        gallery: Vec::new(),
        gallery_index: 0,
        title: "large.log".to_owned(),
        subtitle: "128 KB".to_owned(),
        content: crate::state::MediaPreviewContent::Text {
            raw: "truncated log content".to_owned(),
            scroll: 0,
            scroll_x: 0,
            is_markdown: false,
            truncated: true,
        },
        open_file: Some(("f2".to_owned(), "large.log".to_owned())),
        open_url: None,
        text_cache: crate::state::MediaPreviewTextCache::default(),
    }));

    let rendered = render_to_string(&state, 80, 24)?;
    let expected = t!("media.preview_truncated");
    assert!(
        rendered.contains(expected.as_ref()),
        "expected subtitle to contain {:?}:\n{rendered}",
        expected.as_ref()
    );
    assert!(rendered.contains("128 KB"));
    Ok(())
}

#[test]
fn media_preview_actions_y_o_s_show_banner_above_open_modal_at_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{KeyCode, KeyEvent, Modifiers};

    use crate::action::{Action, Effect, MediaAction, MediaEffect, reduce};

    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let press = |s: &mut AppState, ch: char| {
        reduce(
            s,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), Modifiers::NONE)),
        )
    };
    let mut state = seeded_media_preview_state(
        text_preview_content("preview_body_marker"),
        Some(("f-1", "notes.md")),
    )?;

    for (ch, expected) in [('o', "Opening notes.md"), ('s', "Saving notes.md")] {
        let _ = press(&mut state, ch);
        assert!(matches!(state.overlay, Overlay::MediaPreview(_)));
        for (w, h) in [(80, 24), (120, 36)] {
            let out = render_to_string(&state, w, h)?;
            assert!(out.contains(expected) && out.contains("notes.md"));
        }
    }

    let effects = press(&mut state, 'y');
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Media(MediaEffect::CopyToClipboard { .. })))
    );
    let _ = reduce(
        &mut state,
        Action::Media(MediaAction::Notice {
            is_error: false,
            message: "Copied preview content to clipboard.".to_owned(),
        }),
    );
    assert!(render_to_string(&state, 80, 24)?.contains("Copied preview content"));

    if let Overlay::MediaPreview(preview) = &mut state.overlay {
        preview.content = text_preview_content("");
    }
    let _ = press(&mut state, 'y');
    assert!(matches!(state.overlay, Overlay::MediaPreview(_)));
    assert!(render_to_string(&state, 80, 24)?.contains("Preview has no text to copy."));
    Ok(())
}

#[test]
fn error_banner_renders_above_open_modal_overlays_at_80x24()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = seeded_media_preview_state(text_preview_content("preview_body_marker"), None)?;
    state.set_error("Clipboard backend unavailable.".to_owned());

    let preview_out = render_to_string(&state, 80, 24)?;
    let preview_toast = preview_out
        .lines()
        .find(|line| line.contains("! Clipboard backend unavailable."))
        .ok_or_else(|| format!("missing error toast above MediaPreview:\n{preview_out}"))?;
    assert!(preview_toast.contains('┃') && !preview_toast.contains("Esc Dismiss"));
    assert!(!preview_out.contains("Esc Dismiss"));

    state.overlay = Overlay::Help;
    let help_out = render_to_string(&state, 80, 24)?;
    let help_toast = help_out
        .lines()
        .find(|line| line.contains("! Clipboard backend unavailable."))
        .ok_or_else(|| format!("missing error toast above Help modal:\n{help_out}"))?;
    assert!(help_toast.contains('┃') && !help_toast.contains("Esc Dismiss"));
    assert!(!help_out.contains("Esc Dismiss"));

    state.overlay = Overlay::None;
    let main_out = render_to_string(&state, 80, 24)?;
    let main_toast = main_out
        .lines()
        .find(|line| line.contains("! Clipboard backend unavailable."))
        .ok_or_else(|| format!("missing error toast after modal close:\n{main_out}"))?;
    assert!(main_toast.contains("Esc Dismiss"));
    Ok(())
}

#[test]
fn overlay_banner_preserves_modal_geometry_and_avoids_image_overlap()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::MediaPreviewContent;

    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let frame = kerm_chat_core::attachments::DecodedImageFrame {
        frame: kerm_tui::RgbaFrame {
            width: 4,
            height: 4,
            rgba: vec![200; 64],
        },
        delay: kerm_tui::UI_TICK_INTERVAL,
    };
    let mut state = seeded_media_preview_state(
        MediaPreviewContent::Image {
            frames: vec![frame],
            frame_idx: 0,
            width: 4,
            height: 4,
        },
        Some(("f-1", "photo.png")),
    )?;
    let long_error = "Download failed: upstream storage returned HTTP 503 Service Unavailable for photo.png while retrying attachment fetch.";

    for (w, h) in [(60, 16), (80, 24), (120, 36)] {
        state.clear_banner();
        let _ = render_to_string(&state, w, h)?;
        let baseline = state.layout.get();

        state.set_error(long_error.to_owned());
        let out = render_to_string(&state, w, h)?;
        let with_banner = state.layout.get();

        assert_eq!(with_banner.overlay_modal, baseline.overlay_modal);
        assert_eq!(with_banner.preview_image_area, baseline.preview_image_area);
        assert!(out.contains("HTTP 503"), "missing wrapped error at {w}x{h}");

        let image_bottom = usize::from(with_banner.preview_image_area.bottom());
        let toast_row = out
            .lines()
            .position(|line| line.contains('┃') && line.contains("! Download failed"))
            .ok_or_else(|| format!("missing toast accent bar at {w}x{h}:\n{out}"))?;
        assert!(
            toast_row >= image_bottom,
            "toast row {toast_row} overlapped image bottom {image_bottom} at {w}x{h}"
        );
    }
    Ok(())
}

#[test]
fn overlay_banner_leaves_no_stray_workspace_remnants_behind_small_modal()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state.overlay = Overlay::DeleteConfirm(crate::state::DeleteConfirmState {
        post_id: Uuid::from_u128(42),
        channel_id: Uuid::from_u128(10),
        preview: "Delete me".to_owned(),
    });
    state.set_info("UNIQUE_OVERLAY_TOAST_TOKEN".to_owned());

    let out = render_to_string(&state, 80, 24)?;
    let matches: Vec<usize> = out
        .lines()
        .enumerate()
        .filter_map(|(idx, line)| line.contains("UNIQUE_OVERLAY_TOAST_TOKEN").then_some(idx))
        .collect();
    assert_eq!(
        matches,
        vec![23],
        "expected banner only on bottom overlay row:\n{out}"
    );
    Ok(())
}

fn build_numbered_channel_and_member(
    idx: u128,
    msg_root: u64,
    muted: bool,
) -> Result<(Channel, kerm_chat_api::models::channel::ChannelMember), serde_json::Error> {
    let id = Uuid::from_u128(idx);
    let ch: Channel = serde_json::from_value(serde_json::json!({
        "id": id, "team_id": Uuid::from_u128(100), "type": "O",
        "display_name": format!("chan-{idx:02}"), "name": format!("chan-{idx:02}"),
        "total_msg_count": 5, "total_msg_count_root": 5,
    }))?;
    let notify = if muted {
        serde_json::json!({ "mark_unread": "mention" })
    } else {
        serde_json::json!({})
    };
    let member = serde_json::from_value(serde_json::json!({
        "channel_id": id, "user_id": Uuid::from_u128(99),
        "msg_count": msg_root, "msg_count_root": msg_root, "notify_props": notify,
    }))?;
    Ok((ch, member))
}

fn setup_contextual_sidebar_state() -> Result<AppState, Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.graphics_protocol = kerm_tui::GraphicsProtocol::Halfblocks;
    state.load_status = LoadStatus::Ready;
    state.focus = FocusPane::Sidebar;
    state.show_unread_section = true;

    for i in 1..=20_u128 {
        let (ch, member) =
            build_numbered_channel_and_member(i, if i == 1 { 2 } else { 5 }, i == 3)?;
        state.members.insert(ch.id, member);
        state.channels.push(ch);
    }
    let regular_ids: Vec<Uuid> = state.channels[4..].iter().map(|c| c.id).collect();
    state.categories = serde_json::from_value(serde_json::json!([
        {"id": "fav-1", "type": "favorites", "display_name": "Favorites", "channel_ids": [Uuid::from_u128(2)], "muted": false},
        {"id": "cat-ops", "type": "custom", "display_name": "Ops", "channel_ids": [Uuid::from_u128(4)], "muted": false},
        {"id": "ch-1", "type": "channels", "display_name": "Channels", "channel_ids": regular_ids, "muted": false}
    ]))?;
    state.category_order = vec!["fav-1".to_owned(), "cat-ops".to_owned(), "ch-1".to_owned()];
    let _ = state.drafts.upsert_local_at(
        (Uuid::from_u128(4), None),
        "wip".to_owned(),
        None,
        1_700_000_000_000,
    );
    state.rebuild_sidebar();
    Ok(state)
}

fn find_sidebar_row(
    state: &AppState,
    pred: impl Fn(&crate::state::SidebarRow) -> bool,
    label: &str,
) -> Result<usize, Box<dyn std::error::Error>> {
    state
        .sidebar_rows
        .iter()
        .position(pred)
        .ok_or_else(|| format!("missing {label} row").into())
}

fn assert_help_line_contains(
    state: &mut AppState,
    row_idx: usize,
    size: (u16, u16),
    expected: &[&str],
) -> Result<String, Box<dyn std::error::Error>> {
    state.selected_row = row_idx;
    let out = render_to_string(state, size.0, size.1)?;
    let line = out.lines().last().unwrap_or_default().to_owned();
    for needle in expected {
        assert!(
            line.contains(needle),
            "missing '{needle}' on row {row_idx} at {}x{}:\n{line}",
            size.0,
            size.1
        );
    }
    Ok(line)
}

fn contextual_sidebar_rows(state: &AppState) -> Result<[usize; 6], Box<dyn std::error::Error>> {
    use crate::state::SidebarRow;
    Ok([
        find_sidebar_row(
            state,
            |r| matches!(r, SidebarRow::Channel(e) if e.channel.id == Uuid::from_u128(4)),
            "regular channel",
        )?,
        find_sidebar_row(
            state,
            |r| matches!(r, SidebarRow::Channel(e) if e.channel.id == Uuid::from_u128(2)),
            "favorited channel",
        )?,
        find_sidebar_row(
            state,
            |r| matches!(r, SidebarRow::Header(h) if h.id == "cat:cat-ops"),
            "custom category",
        )?,
        find_sidebar_row(
            state,
            |r| matches!(r, SidebarRow::Header(h) if h.id == "channels"),
            "standard category",
        )?,
        find_sidebar_row(
            state,
            |r| matches!(r, SidebarRow::Header(h) if h.id == "unreads"),
            "unreads section",
        )?,
        find_sidebar_row(
            state,
            |r| matches!(r, SidebarRow::ShowMore { .. }),
            "ShowMore",
        )?,
    ])
}

#[test]
fn sidebar_contextual_help_bar_renders_channel_and_category_hints_at_120x36()
-> Result<(), Box<dyn std::error::Error>> {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_contextual_sidebar_state()?;
    let [regular, fav, custom, std_cat, ..] = contextual_sidebar_rows(&state)?;

    let cases: &[(usize, &[&str])] = &[
        (
            regular,
            &[
                "↵ Open",
                "M Move",
                "f Fav",
                "m Mute",
                "n Notify",
                "a Actions",
                "i Write",
                "/? Help",
            ],
        ),
        (fav, &["f Unfav", "a Actions"]),
        (
            custom,
            &[
                "↵ Toggle",
                "r Rename",
                "s Sort",
                "m Mute",
                "d Delete",
                "a Actions",
                "i Write",
            ],
        ),
        (
            std_cat,
            &[
                "↵ Toggle",
                "s Sort",
                "R Read",
                "c New",
                "a Actions",
                "i Write",
            ],
        ),
    ];
    for &(row, expected) in cases {
        assert_help_line_contains(&mut state, row, (120, 36), expected)?;
    }
    Ok(())
}

#[test]
fn sidebar_contextual_help_bar_renders_virtual_and_utility_hints_at_120x36()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::SidebarRow;

    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let mut state = setup_contextual_sidebar_state()?;
    let [.., virt, show_more] = contextual_sidebar_rows(&state)?;

    assert_help_line_contains(
        &mut state,
        virt,
        (120, 36),
        &["↵ Toggle", "R Read", "u Unreads", "a Actions", "i Write"],
    )?;
    for (label, row) in [
        (
            "ThreadsView",
            find_sidebar_row(&state, |r| matches!(r, SidebarRow::ThreadsView), "Threads")?,
        ),
        (
            "DraftsView",
            find_sidebar_row(&state, |r| matches!(r, SidebarRow::DraftsView), "Drafts")?,
        ),
    ] {
        let line = assert_help_line_contains(&mut state, row, (120, 36), &["↵ Open", "i Write"])?;
        assert!(
            !line.contains("M Move") && !line.contains("a Actions"),
            "unexpected contextual hint on {label}:\n{line}"
        );
    }
    let show_more_line =
        assert_help_line_contains(&mut state, show_more, (120, 36), &["↵ Expand", "i Write"])?;
    assert!(
        !show_more_line.contains("a Actions"),
        "unexpected 'a Actions' on ShowMore:\n{show_more_line}"
    );
    Ok(())
}

const SIDEBAR_HELP_80X24_EN: [&[&str]; 5] = [
    &["↑/↓ Navigate", "↵ Open", "m Mute", "a Actions", "/? Help"],
    &[
        "↑/↓ Navigate",
        "↵ Toggle",
        "m Unmute",
        "a Actions",
        "/? Help",
    ],
    &["↑/↓ Navigate", "↵ Toggle", "R Read", "a Actions", "/? Help"],
    &["↑/↓ Navigate", "↵ Toggle", "R Read", "a Actions", "/? Help"],
    &["↑/↓ Navigate", "↵ Expand", "/? Help"],
];

const SIDEBAR_HELP_80X24_FR: [&[&str]; 5] = [
    &["↑/↓ Naviguer", "↵ Ouvrir", "m Muet", "a Actions", "/? Aide"],
    &["↑/↓ Naviguer", "↵ Basculer", "m Réactiver", "/? Aide"],
    &["↑/↓ Naviguer", "↵ Basculer", "R Lu", "a Actions", "/? Aide"],
    &["↑/↓ Naviguer", "↵ Basculer", "R Lu", "a Actions", "/? Aide"],
    &["↑/↓ Naviguer", "↵ Déplier", "/? Aide"],
];

#[test]
fn sidebar_contextual_help_bar_fits_80x24_in_en_and_fr_without_clipping()
-> Result<(), Box<dyn std::error::Error>> {
    let mut state = setup_contextual_sidebar_state()?;
    state.categories[1].muted = true;
    state.rebuild_sidebar();
    let [_, fav, custom, std_cat, virt, show_more] = contextual_sidebar_rows(&state)?;
    let rows = [fav, custom, std_cat, virt, show_more];

    for (locale, expected_per_row) in [("en", SIDEBAR_HELP_80X24_EN), ("fr", SIDEBAR_HELP_80X24_FR)]
    {
        let _guard = crate::i18n::TestLocaleGuard::set(locale);
        for (row_idx, expected) in rows.into_iter().zip(expected_per_row) {
            assert_help_line_contains(&mut state, row_idx, (80, 24), expected)?;
        }
    }
    Ok(())
}

#[test]
fn reduced_motion_renders_static_spinner_glyph_during_loading()
-> Result<(), Box<dyn std::error::Error>> {
    let _guard = crate::i18n::TestLocaleGuard::set("en");
    let mut state = AppState::new(ThemePreset::Kerm);
    state.reduced_motion = true;
    state.load_status = LoadStatus::LoadingWorkspace;
    let out = render_to_string(&state, 100, 26)?;
    assert!(
        out.contains(kerm_tui::STATIC_SPINNER_GLYPH),
        "expected static spinner glyph `{}` in reduced-motion loading view:\n{out}",
        kerm_tui::STATIC_SPINNER_GLYPH
    );
    Ok(())
}
