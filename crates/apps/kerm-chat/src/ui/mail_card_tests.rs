//! Deterministic `TestBackend` render and action tests for inline email attachment cards
//! (`type == "mail_attachment"`).

use kerm_chat_api::models::{
    post::{MAIL_ATTACHMENT_POST_TYPE, Post},
    user::User,
};
use kerm_tui::{
    Theme, ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers},
};
use ratatui::style::Color;
use serde_json::json;
use uuid::Uuid;

use super::{
    linked_markdown::RenderedLines,
    mail_card::append_mail_card,
    message_item::{Gutter, PostRenderOptions, append_post_lines},
};
use crate::{
    action::{Action, Effect, MediaEffect, params::CopyKind, reduce},
    format::format_scheduled_timestamp,
    state::{AppState, FocusPane},
    test_helpers::{ready_general_state, render_app_to_string},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn make_mail_post(
    id: u128,
    channel_id: Uuid,
    message: &str,
    props: &serde_json::Value,
    files: &[serde_json::Value],
) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(50),
        "type": MAIL_ATTACHMENT_POST_TYPE,
        "message": message,
        "create_at": 1_765_026_000_000_u64,
        "props": props,
        "metadata": { "files": files }
    }))
}

fn setup_mail_state(posts: Vec<Post>) -> Result<AppState, serde_json::Error> {
    let (mut state, ch_id) = ready_general_state();
    let alice_id = Uuid::from_u128(50);
    let alice: User =
        serde_json::from_value(json!({ "id": alice_id, "user_id": 50, "username": "alice" }))?;
    state.users.insert(alice.id, alice);
    state.active_channel_id = Some(ch_id);
    state.stream.buffer.posts = posts;
    state.stream.posts_revision = 1;
    Ok(state)
}

#[test]
fn renders_mail_card_above_message_and_files_at_80x24_and_120x36() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let created_at_secs = 1_730_000_000_u64;
    let expected_ts = format_scheduled_timestamp(created_at_secs * 1_000);
    let post = make_mail_post(
        1,
        ch_id,
        "Please review the **attached** contract.",
        &json!({
            "mail_attachment": {
                "from": "Alice <alice@example.com>",
                "to": "legal@example.com",
                "subject": "Q4 Vendor Contract",
                "created_at": created_at_secs,
            }
        }),
        &[json!({
            "id": "f1", "name": "contract.pdf", "extension": "pdf",
            "size": 4096, "mime_type": "application/pdf",
        })],
    )?;
    let state = setup_mail_state(vec![post])?;

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_app_to_string(&state, w, h)?;
        let markers = [
            "✉ Q4 Vendor Contract",
            "From: Alice <alice@example.com>",
            "To: legal@example.com",
            "Please review the attached contract.",
            "[file: contract.pdf]",
        ];
        let positions: Vec<usize> = markers
            .iter()
            .map(|marker| {
                out.find(marker)
                    .ok_or_else(|| format!("missing `{marker}` at {w}x{h}:\n{out}"))
            })
            .collect::<Result<_, _>>()?;
        assert!(out.contains(&expected_ts), "missing timestamp at {w}x{h}");
        assert!(
            positions.windows(2).all(|pair| pair[0] < pair[1]),
            "expected card -> message -> files order at {w}x{h}:\n{out}"
        );
    }
    Ok(())
}

#[test]
fn empty_props_mail_attachment_renders_localized_fallback_and_preserves_grouped_tags() -> TestResult
{
    let (_, ch_id) = ready_general_state();

    for (locale, expected_label, expected_edited) in
        [("en", "✉ Email", "(edited)"), ("fr", "✉ E-mail", "(édité)")]
    {
        let _locale = crate::i18n::TestLocaleGuard::set(locale);
        let mut post = make_mail_post(2, ch_id, "   ", &json!({}), &[])?;
        post.edit_at = Some(1_765_026_050_000);
        post.is_pinned = true;

        let state = setup_mail_state(vec![post.clone()])?;
        let rendered = render_app_to_string(&state, 80, 24)?;
        assert!(
            rendered.contains(expected_label),
            "missing fallback mail label ({locale}):\n{rendered}"
        );

        let mut grouped = RenderedLines::default();
        append_post_lines(
            &mut grouped,
            &post,
            PostRenderOptions {
                grouped: true,
                selected: false,
                max_width: 80,
                compact_viewport: false,
                show_reply_badge: false,
                scroll_x: 0,
                transcript_expanded: false,
            },
            &state,
        );
        let grouped_text: String = grouped
            .lines
            .iter()
            .flat_map(|line| line.spans.iter().map(|span| span.content.as_ref()))
            .collect();
        assert!(grouped_text.contains(expected_label));
        assert!(grouped_text.contains(expected_edited));
        assert!(grouped_text.contains("📌"));
    }
    Ok(())
}

#[test]
fn mail_card_sanitizes_ansi_injection_and_respects_no_color_mode() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let evil = make_mail_post(
        3,
        ch_id,
        "",
        &json!({
            "mail_attachment": {
                "subject": "Urgent \x1b[31mAlert\x1b[0m\u{202e}spoof",
                "from": "boss\x1b]52;c;AAAA\x07@example.com",
                "to": "ops\x07@example.com",
                "created_at": 1_730_000_000_u64,
            }
        }),
        &[],
    )?;

    let mut state = AppState::new(ThemePreset::Kerm);
    state.theme = Theme::monochrome();
    let mut rendered = RenderedLines::default();
    let gutter = Gutter {
        glyph: "  ▎ ",
        color: Color::Reset,
    };
    append_mail_card(&mut rendered, &evil, gutter, 60, &state);

    let full_text: String = rendered
        .lines
        .iter()
        .flat_map(|line| line.spans.iter().map(|span| span.content.as_ref()))
        .collect();
    assert!(full_text.contains("Urgent Alertspoof"));
    assert!(full_text.contains("From: boss@example.com"));
    assert!(full_text.contains("To: ops@example.com"));
    assert!(!full_text.contains('\x1b'));
    assert!(!full_text.contains('\x07'));
    assert!(!full_text.contains('\u{202e}'));
    assert!(rendered.lines.iter().all(|line| {
        line.spans
            .get(1)
            .is_some_and(|span| span.style.fg == Some(Color::Reset))
    }));
    Ok(())
}

#[test]
fn copy_key_on_message_less_mail_card_falls_back_to_mail_summary() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let props = json!({
        "mail_attachment": {
            "from": "Alice <alice@example.com>",
            "subject": "Q4 Budget",
            "created_at": 1_730_000_000_u64,
        }
    });
    let empty_body = make_mail_post(10, ch_id, "", &props, &[])?;
    let with_body = make_mail_post(11, ch_id, "See this email comment.", &props, &[])?;

    let mut state = setup_mail_state(vec![empty_body.clone(), with_body.clone()])?;
    state.focus = FocusPane::Messages;

    for (post_id, expected) in [
        (empty_body.id, "Q4 Budget — Alice <alice@example.com>"),
        (with_body.id, "See this email comment."),
    ] {
        state.stream.selected_post_id = Some(post_id);
        let effects = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char('y'), Modifiers::NONE)),
        );
        assert!(effects.iter().any(|effect| matches!(
            effect,
            Effect::Media(MediaEffect::CopyToClipboard {
                text,
                kind: CopyKind::Text,
            }) if text == expected
        )));
    }
    Ok(())
}

#[test]
fn permalink_card_renders_mail_attachment_summary_for_message_less_quoted_post() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (_, ch_id) = ready_general_state();
    let alice_id = Uuid::from_u128(50);
    let quoted_id = Uuid::from_u128(99);
    let quoting_post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(12),
        "channel_id": ch_id,
        "user_id": alice_id,
        "message": format!("https://acme.kchat.infomaniak.com/acme/pl/{quoted_id}"),
        "create_at": 1_765_026_100_000_u64,
        "metadata": {
            "embeds": [{
                "type": "permalink",
                "data": {
                    "post_id": quoted_id,
                    "channel_display_name": "general",
                    "channel_type": "O",
                    "post": {
                        "id": quoted_id,
                        "channel_id": ch_id,
                        "user_id": alice_id,
                        "type": MAIL_ATTACHMENT_POST_TYPE,
                        "message": "",
                        "create_at": 1_765_026_000_000_u64,
                        "props": {
                            "mail_attachment": {
                                "from": "billing@example.com",
                                "subject": "Invoice #2026"
                            }
                        }
                    }
                }
            }]
        }
    }))?;
    let state = setup_mail_state(vec![quoting_post])?;
    let out = render_app_to_string(&state, 120, 36)?;
    assert!(
        out.contains("Invoice #2026 — billing@example.com"),
        "expected quoted mail_attachment summary in permalink card:\n{out}"
    );
    Ok(())
}
