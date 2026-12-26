//! Deterministic `TestBackend` rendering tests for priority badges (`IMPORTANT`/`URGENT`),
//! author-grouping breaks, acknowledgement footer states, contextual help hints, and the
//! Acknowledgements Detail modal across 80×24, 120×36, and `NO_COLOR`.

use kerm_chat_api::models::{
    channel::Channel,
    post::{Post, PostAcknowledgement, PostMetadata, PostPriority, PostPriorityLevel},
    user::{CurrentUser, User},
};
use kerm_tui::{Theme, ThemePreset};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;
use uuid::Uuid;

use super::draw;
use crate::state::{AckDetailsModalState, AppState, FocusPane, LoadStatus, Overlay};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn render_text(
    state: &AppState,
    width: u16,
    height: u16,
) -> Result<String, std::convert::Infallible> {
    let mut term = Terminal::new(TestBackend::new(width, height))?;
    term.draw(|f| draw(f, state))?;
    let buf = term.backend().buffer();
    Ok((0..height)
        .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n"))
}

fn seeded_render_state() -> Result<(AppState, Uuid, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Charm);
    let ch: Channel = serde_json::from_value(json!({
        "id": Uuid::from_u128(801),
        "team_id": Uuid::from_u128(800),
        "type": "O",
        "display_name": "ops",
        "name": "ops",
    }))?;
    let me: CurrentUser = serde_json::from_value(json!({
        "id": Uuid::from_u128(802),
        "user_id": 2001,
        "username": "alice",
        "first_name": "Alice",
    }))?;
    let bob: User = serde_json::from_value(json!({
        "id": Uuid::from_u128(803),
        "username": "bob",
        "first_name": "Bob",
    }))?;
    let (ch_id, me_id, bob_id) = (ch.id, me.id, bob.id);
    state.channels = vec![ch];
    state.active_channel_id = Some(ch_id);
    state.me = Some(me);
    state.users.insert(bob_id, bob);
    state.load_status = LoadStatus::Ready;
    state.focus = FocusPane::Messages;
    state.rebuild_sidebar();
    Ok((state, ch_id, me_id, bob_id))
}

fn priority_post(
    (id, ch_id, user_id): (Uuid, Uuid, Uuid),
    message: &str,
    create_at: u64,
    (priority, requested_ack): (PostPriorityLevel, bool),
    acks: Vec<PostAcknowledgement>,
) -> Post {
    let mut post = crate::test_helpers::test_post(id, ch_id, user_id, message);
    post.create_at = create_at;
    post.metadata = Some(PostMetadata {
        priority: Some(PostPriority {
            priority,
            requested_ack,
            persistent_notifications: false,
        }),
        acknowledgements: acks,
        ..PostMetadata::default()
    });
    post
}

#[test]
fn renders_priority_pills_breaking_author_grouping_across_sizes_and_no_color() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _me_id, bob_id) = seeded_render_state()?;
    let base_ts = 1_765_026_000_000_u64;

    let mut p1 = crate::test_helpers::test_post(Uuid::from_u128(810), ch_id, bob_id, "Regular msg");
    p1.create_at = base_ts;
    let p2 = priority_post(
        (Uuid::from_u128(811), ch_id, bob_id),
        "Important update",
        base_ts + 30_000,
        (PostPriorityLevel::Important, false),
        Vec::new(),
    );
    let p3 = priority_post(
        (Uuid::from_u128(812), ch_id, bob_id),
        "Urgent incident",
        base_ts + 60_000,
        (PostPriorityLevel::Urgent, false),
        Vec::new(),
    );
    state.stream.buffer.posts = vec![p1, p2, p3];
    state.stream.bump_revision();

    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_text(&state, w, h)?;
        assert!(
            out.contains("IMPORTANT"),
            "missing IMPORTANT at {w}x{h}:\n{out}"
        );
        assert!(out.contains("URGENT"), "missing URGENT at {w}x{h}:\n{out}");
        let bob_headers = out.lines().filter(|l| l.contains("bob")).count();
        assert!(
            bob_headers >= 3,
            "expected priority posts to break author grouping at {w}x{h} (found {bob_headers}):\n{out}"
        );
    }

    state.theme = Theme::monochrome();
    let no_color_out = render_text(&state, 80, 24)?;
    assert!(no_color_out.contains("IMPORTANT") && no_color_out.contains("URGENT"));
    Ok(())
}

fn build_ack_footer_posts(ch_id: Uuid, me_id: Uuid, bob_id: Uuid, base_ts: u64) -> Vec<Post> {
    let ack = |uid, pid, dt| PostAcknowledgement {
        user_id: uid,
        post_id: Uuid::from_u128(pid),
        acknowledged_at: base_ts + dt,
    };
    vec![
        priority_post(
            (Uuid::from_u128(820), ch_id, me_id),
            "My waiting post",
            base_ts,
            (PostPriorityLevel::Important, true),
            Vec::new(),
        ),
        priority_post(
            (Uuid::from_u128(821), ch_id, me_id),
            "My acked post",
            base_ts + 1_000,
            (PostPriorityLevel::Important, true),
            vec![ack(bob_id, 821, 2_000)],
        ),
        priority_post(
            (Uuid::from_u128(822), ch_id, bob_id),
            "Bob asks ack",
            base_ts + 3_000,
            (PostPriorityLevel::Important, true),
            Vec::new(),
        ),
        priority_post(
            (Uuid::from_u128(823), ch_id, bob_id),
            "Bob acked by me",
            base_ts + 4_000,
            (PostPriorityLevel::Urgent, true),
            vec![ack(me_id, 823, 5_000)],
        ),
    ]
}

#[test]
fn renders_all_acknowledgement_footer_states_and_help_bar_hints() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, me_id, bob_id) = seeded_render_state()?;
    let base_ts = crate::format::current_unix_ms().saturating_sub(30_000);

    state.stream.buffer.posts = build_ack_footer_posts(ch_id, me_id, bob_id, base_ts);
    state.stream.selected_post_id = Some(Uuid::from_u128(822));
    state.stream.bump_revision();

    let out = render_text(&state, 120, 36)?;
    for expected in [
        "○ Waiting for acknowledgement",
        "✓ 1 acknowledged",
        "○ Acknowledge",
        "✓ Acknowledged (1)",
        "Acknowledge",
        "Acks",
    ] {
        assert!(out.contains(expected), "missing `{expected}`:\n{out}");
    }

    state.stream.selected_post_id = Some(Uuid::from_u128(823));
    let out2 = render_text(&state, 120, 36)?;
    assert!(
        out2.contains("Unacknowledge") && out2.contains("Acks (1)"),
        "\n{out2}"
    );
    Ok(())
}

#[test]
fn renders_ack_details_modal_empty_populated_and_no_color() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, me_id, bob_id) = seeded_render_state()?;
    let post_id = Uuid::from_u128(830);
    let base_ts = 1_765_026_000_000_u64;

    state.stream.buffer.posts = vec![priority_post(
        (post_id, ch_id, me_id),
        "Please ack",
        base_ts,
        (PostPriorityLevel::Important, true),
        Vec::new(),
    )];
    state.open_overlay(Overlay::AckDetails(AckDetailsModalState {
        post_id,
        selected: 0,
    }));
    let empty_out = render_text(&state, 80, 24)?;
    assert!(empty_out.contains("Acknowledgements (0)"), "\n{empty_out}");
    assert!(
        empty_out.contains("No acknowledgements yet."),
        "\n{empty_out}"
    );

    state.apply_acknowledgement_added_local(&PostAcknowledgement {
        user_id: bob_id,
        post_id,
        acknowledged_at: base_ts + 60_000,
    });
    for (w, h) in [(80, 24), (120, 36)] {
        let out = render_text(&state, w, h)?;
        assert!(out.contains("Acknowledgements (1)"), "at {w}x{h}:\n{out}");
        assert!(out.contains("bob"), "at {w}x{h}:\n{out}");
    }

    state.theme = Theme::monochrome();
    let nc = render_text(&state, 80, 24)?;
    assert!(nc.contains("Acknowledgements (1)") && nc.contains("bob"));
    Ok(())
}

#[test]
fn non_requested_post_with_existing_acks_renders_readonly_count_not_prompt() -> TestResult {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, ch_id, _me_id, bob_id) = seeded_render_state()?;
    let post_id = Uuid::from_u128(840);
    let other_user = Uuid::from_u128(841);
    let base_ts = 1_765_026_000_000_u64;

    state.stream.buffer.posts = vec![priority_post(
        (post_id, ch_id, bob_id),
        "Legacy acked post",
        base_ts,
        (PostPriorityLevel::Standard, false),
        vec![PostAcknowledgement {
            user_id: other_user,
            post_id,
            acknowledged_at: base_ts + 10_000,
        }],
    )];
    state.stream.bump_revision();

    let out = render_text(&state, 120, 36)?;
    assert!(out.contains("✓ 1 acknowledged"), "\n{out}");
    assert!(!out.contains("○ Acknowledge"), "\n{out}");
    Ok(())
}
