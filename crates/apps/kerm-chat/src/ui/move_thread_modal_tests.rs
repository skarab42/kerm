//! Deterministic `TestBackend` render tests for `Overlay::MoveThread` and `WRANGLER` system posts.

use kerm_chat_api::models::{
    channel::Channel,
    post::{Post, WRANGLER_POST_TYPE},
};
use kerm_tui::{Theme, ThemePreset};
use serde_json::json;
use uuid::Uuid;

use crate::{
    i18n::TestLocaleGuard,
    state::{AppState, LoadStatus, MoveThreadModalState, Overlay},
    test_helpers::render_app_to_string as render_text,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct WranglerCase {
    translation_id: &'static str,
    num_messages: Option<u64>,
    permalink: Option<&'static str>,
    fallback: &'static str,
    expected_en: &'static str,
    expected_fr: &'static str,
}

fn channel(id: u128, kind: &str, name: &str) -> Result<Channel, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id), "team_id": Uuid::from_u128(1),
        "type": kind, "display_name": name, "name": name
    }))
}

fn seeded_ui_state(theme: Theme) -> Result<(AppState, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.theme = theme;
    state.load_status = LoadStatus::Ready;
    let general = channel(10, "O", "general")?;
    let general_id = general.id;
    state.channels = vec![
        general,
        channel(11, "O", "engineering")?,
        channel(12, "P", "secret-ops")?,
    ];
    state.active_channel_id = Some(general_id);
    state.rebuild_sidebar();
    Ok((state, general_id))
}

fn wrangler_post(
    id: u128,
    channel_id: Uuid,
    case: &WranglerCase,
) -> Result<Post, serde_json::Error> {
    let mut props = serde_json::Map::new();
    props.insert("TranslationID".to_owned(), json!(case.translation_id));
    if let Some(n) = case.num_messages {
        props.insert("NumMessages".to_owned(), json!(n));
    }
    if let Some(url) = case.permalink {
        props.insert("MovedThreadPermalink".to_owned(), json!(url));
    }
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id), "channel_id": channel_id, "user_id": Uuid::from_u128(99),
        "type": WRANGLER_POST_TYPE, "message": case.fallback,
        "create_at": 1_765_026_000_000_u64, "props": props
    }))
}

fn open_sample_modal(state: &mut AppState, general_id: Uuid, preview: &str) {
    let modal = MoveThreadModalState::open(
        1,
        Uuid::from_u128(50),
        general_id,
        "#general".to_owned(),
        preview.to_owned(),
    );
    state.open_overlay(Overlay::MoveThread(Box::new(modal)));
}

#[test]
fn move_thread_modal_renders_list_at_120x36_and_80x24() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, general_id) = seeded_ui_state(Theme::from_preset(ThemePreset::Kerm))?;
    open_sample_modal(&mut state, general_id, "Release checklist for v0.4");

    for (w, h) in [(120, 36), (80, 24)] {
        let out = render_text(&state, w, h)?;
        assert!(out.contains("Move Thread"), "{w}x{h} missing title:\n{out}");
        assert!(
            out.contains("From #general"),
            "{w}x{h} missing source:\n{out}"
        );
        assert!(
            out.contains("engineering"),
            "{w}x{h} missing public channel:\n{out}"
        );
        assert!(
            out.contains("secret-ops"),
            "{w}x{h} missing private channel:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn move_thread_modal_renders_empty_submitting_error_and_no_color() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, general_id) = seeded_ui_state(Theme::from_preset(ThemePreset::Kerm))?;
    open_sample_modal(&mut state, general_id, "Release checklist");

    if let Overlay::MoveThread(m) = &mut state.overlay {
        m.query = "zzzz-no-match".to_owned();
    }
    assert!(render_text(&state, 80, 24)?.contains("No matching public or private channels"));

    state.reduced_motion = true;
    if let Overlay::MoveThread(m) = &mut state.overlay {
        m.query.clear();
        m.submitting = true;
    }
    assert!(render_text(&state, 80, 24)?.contains("⋯ Moving thread…"));

    state.theme = Theme::monochrome();
    if let Overlay::MoveThread(m) = &mut state.overlay {
        m.submitting = false;
        m.error = Some("You do not have permission to move this thread (HTTP 403).".to_owned());
    }
    assert!(render_text(&state, 80, 24)?.contains("⚠ You do not have permission"));
    Ok(())
}

const WRANGLER_URL: &str = "https://acme.kchat.infomaniak.com/acme/pl/abc123";

const WRANGLER_CASES: &[WranglerCase] = &[
    WranglerCase {
        translation_id: "app.post.move_thread_command.channel.multiple_messages",
        num_messages: Some(5),
        permalink: Some(WRANGLER_URL),
        fallback: "fallback",
        expected_en: "A thread with 5 messages has been moved:",
        expected_fr: "Un fil de 5 messages a été déplacé :",
    },
    WranglerCase {
        translation_id: "app.post.move_thread_command.channel.one_message",
        num_messages: Some(1),
        permalink: Some(WRANGLER_URL),
        fallback: "fallback",
        expected_en: "A message has been moved:",
        expected_fr: "Un message a été déplacé :",
    },
    WranglerCase {
        translation_id: "app.post.move_thread_command.direct_or_group.multiple_messages",
        num_messages: Some(3),
        permalink: None,
        fallback: "fallback",
        expected_en: "A thread with 3 messages has been moved to a Direct/Group Message",
        expected_fr: "Un fil de 3 messages a été déplacé vers un message direct/de groupe",
    },
    WranglerCase {
        translation_id: "app.post.move_thread_command.direct_or_group.one_message",
        num_messages: Some(1),
        permalink: None,
        fallback: "fallback",
        expected_en: "A message has been moved to a Direct/Group Message",
        expected_fr: "Un message a été déplacé vers un message direct/de groupe",
    },
    WranglerCase {
        translation_id: "app.post.move_thread.from_another_channel",
        num_messages: None,
        permalink: None,
        fallback: "fallback",
        expected_en: "This thread was moved from another channel",
        expected_fr: "Ce fil a été déplacé depuis un autre canal",
    },
    WranglerCase {
        translation_id: "app.post.unknown_wrangler",
        num_messages: None,
        permalink: None,
        fallback: "Custom fallback wrangler notice",
        expected_en: "Custom fallback wrangler notice",
        expected_fr: "Custom fallback wrangler notice",
    },
];

#[test]
fn wrangler_system_posts_render_all_variants_in_en_and_fr_with_osc8_links() -> TestResult {
    for (locale, pick_fr) in [("en", false), ("fr", true)] {
        let _guard = TestLocaleGuard::set(locale);
        let (mut state, general_id) = seeded_ui_state(Theme::from_preset(ThemePreset::Kerm))?;
        state.osc8_hyperlinks = true;
        state.stream.buffer.posts = WRANGLER_CASES
            .iter()
            .enumerate()
            .map(|(idx, case)| wrangler_post(200 + idx as u128, general_id, case))
            .collect::<Result<Vec<_>, _>>()?;
        state.stream.bump_revision();

        let out = render_text(&state, 120, 36)?;
        for case in WRANGLER_CASES {
            let expected = if pick_fr {
                case.expected_fr
            } else {
                case.expected_en
            };
            assert!(
                out.contains(expected),
                "locale={locale} missing '{expected}':\n{out}"
            );
        }
        let matching_links = state
            .hyperlink_regions
            .borrow()
            .iter()
            .filter(|r| r.url == WRANGLER_URL)
            .count();
        assert!(
            matching_links >= 2,
            "locale={locale} expected >=2 OSC 8 links, got {matching_links}"
        );
    }
    Ok(())
}
