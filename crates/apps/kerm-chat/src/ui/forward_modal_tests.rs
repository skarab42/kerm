//! Deterministic `TestBackend` render tests for `Overlay::ForwardPost`.

use kerm_chat_api::models::{channel::Channel, user::User};
use kerm_chat_core::{forward::ForwardPrivacy, messages::AuthorKind};
use kerm_tui::{Theme, ThemePreset};
use serde_json::json;
use uuid::Uuid;

use crate::{
    i18n::TestLocaleGuard,
    state::{AppState, ForwardPostModalState, ForwardPostPreview, Overlay},
    test_helpers::render_app_to_string as render_text,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn seeded_ui_state(theme: Theme) -> Result<AppState, serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.theme = theme;
    let general: Channel = serde_json::from_value(json!({
        "id": Uuid::from_u128(10),
        "team_id": Uuid::from_u128(1),
        "type": "O",
        "display_name": "general",
        "name": "general"
    }))?;
    let eng: Channel = serde_json::from_value(json!({
        "id": Uuid::from_u128(11),
        "team_id": Uuid::from_u128(1),
        "type": "O",
        "display_name": "engineering",
        "name": "engineering"
    }))?;
    let bob: User = serde_json::from_value(json!({
        "id": Uuid::from_u128(20),
        "username": "bob",
        "first_name": "Bob",
        "last_name": "Builder"
    }))?;
    state.channels = vec![general, eng];
    state.users.insert(bob.id, bob);
    state.rebuild_sidebar();
    Ok(state)
}

fn sample_preview(source_channel_label: &str) -> ForwardPostPreview {
    ForwardPostPreview {
        author_name: "deploy-bot".to_owned(),
        author_kind: AuthorKind::Bot,
        timestamp: 1_765_026_000_000,
        source_channel_label: source_channel_label.to_owned(),
        preview_summary: "Deployment v0.4.0 succeeded on prod.".to_owned(),
    }
}

fn sample_public_modal(id: u128, req_id: u64, theme: &Theme) -> ForwardPostModalState {
    let post_id = Uuid::from_u128(id);
    ForwardPostModalState::open(
        (post_id, req_id),
        (
            ForwardPrivacy::Public,
            format!("https://acme.kchat.infomaniak.com/acme/pl/{post_id}"),
        ),
        sample_preview("#general"),
        theme,
    )
}

#[test]
fn public_forward_modal_renders_at_80x24_and_120x36() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = seeded_ui_state(Theme::from_preset(ThemePreset::Kerm))?;
    let modal = sample_public_modal(1, 1, &state.theme);
    state.open_overlay(Overlay::ForwardPost(Box::new(modal)));

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_text(&state, w, h)?;
        assert!(
            out.contains("Forward Message"),
            "{w}x{h} missing title:\n{out}"
        );
        assert!(
            out.contains("Forward to"),
            "{w}x{h} missing target label:\n{out}"
        );
        assert!(
            out.contains("engineering"),
            "{w}x{h} missing channel row:\n{out}"
        );
        assert!(
            out.contains("deploy-bot"),
            "{w}x{h} missing preview author:\n{out}"
        );
        assert!(out.contains("BOT"), "{w}x{h} missing BOT badge:\n{out}");
        assert!(
            out.contains("Deployment v0.4.0 succeeded on prod."),
            "{w}x{h} missing preview body:\n{out}"
        );
        assert!(
            out.contains("#general"),
            "{w}x{h} missing source footer:\n{out}"
        );
        assert!(
            out.contains("Tab Comment"),
            "{w}x{h} missing Tab footer hint:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn private_forward_modal_renders_restriction_banner_locked_target_and_no_color() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    for theme in [Theme::from_preset(ThemePreset::Kerm), Theme::monochrome()] {
        let mut state = seeded_ui_state(theme)?;
        let modal = ForwardPostModalState::open(
            (Uuid::from_u128(2), 2),
            (
                ForwardPrivacy::PrivateChannel {
                    channel_id: Uuid::from_u128(99),
                    channel_name: "secret-ops".to_owned(),
                },
                "https://acme.kchat.infomaniak.com/pl/00000000-0000-0000-0000-000000000002"
                    .to_owned(),
            ),
            sample_preview("🔒 secret-ops"),
            &state.theme,
        );
        state.open_overlay(Overlay::ForwardPost(Box::new(modal)));

        for (w, h) in [(80, 24), (120, 36)] {
            let out = render_text(&state, w, h)?;
            assert!(out.contains('⚠'), "{w}x{h} missing warning icon:\n{out}");
            assert!(
                out.contains("Private channel"),
                "{w}x{h} missing privacy banner:\n{out}"
            );
            assert!(
                out.contains("Destination:"),
                "{w}x{h} missing locked destination:\n{out}"
            );
            assert!(
                out.contains("secret-ops"),
                "{w}x{h} missing locked channel name:\n{out}"
            );
            assert!(
                !out.contains("Tab Comment"),
                "{w}x{h} private modal must not show Tab Comment hint:\n{out}"
            );
        }
    }
    Ok(())
}

#[test]
fn forward_modal_renders_inline_error_and_submitting_states() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = seeded_ui_state(Theme::from_preset(ThemePreset::Kerm))?;
    let mut modal = sample_public_modal(3, 3, &state.theme);
    modal.error = Some("Server rejected forward".to_owned());
    state.open_overlay(Overlay::ForwardPost(Box::new(modal)));

    let err_out = render_text(&state, 80, 24)?;
    assert!(err_out.contains("Server rejected forward"));

    if let Overlay::ForwardPost(m) = &mut state.overlay {
        m.error = None;
        m.submitting = true;
    }
    let sub_out = render_text(&state, 80, 24)?;
    assert!(sub_out.contains("Forwarding…"));
    Ok(())
}

#[test]
fn forward_modal_multiline_preview_preserves_two_lines_with_ellipsis_at_120x36() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let mut state = seeded_ui_state(Theme::from_preset(ThemePreset::Kerm))?;
    let mut modal = sample_public_modal(4, 4, &state.theme);
    modal.preview_summary = "First preview line\nSecond preview line\nThird hidden line".to_owned();
    state.open_overlay(Overlay::ForwardPost(Box::new(modal)));

    let out = render_text(&state, 120, 36)?;
    assert!(
        out.contains("First preview line"),
        "missing first preview line:\n{out}"
    );
    assert!(
        out.contains("Second preview line…"),
        "missing second preview line with ellipsis:\n{out}"
    );
    assert!(
        !out.contains("Third hidden line"),
        "third preview line must be truncated:\n{out}"
    );
    Ok(())
}
