//! Reducer tests for Composer Priority Picker (`Alt+m`), `/priority`, send forwarding,
//! resets, and broadcast confirmation preservation.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::models::{
    channel::Channel,
    post::{Post, PostPriority, PostPriorityLevel},
    user::User,
};
use kerm_chat_core::{
    attachments::{AttachmentSource, PendingAttachment},
    messages::ComposerPriority,
};
use kerm_tui::{BannerKind, ThemePreset};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;
use uuid::Uuid;

use super::{Action, Effect, PostEffect, reduce};
use crate::{
    i18n::TestLocaleGuard,
    state::{AppState, EditingPost, FocusPane, Overlay, PriorityPickerState, ScheduledPostEntry},
    ui,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn press(state: &mut AppState, code: KeyCode, mods: KeyModifiers) -> Vec<Effect> {
    reduce(state, Action::Key(KeyEvent::new(code, mods)))
}

fn click(state: &mut AppState, pos: (u16, u16)) {
    let ev = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: pos.0,
        row: pos.1,
        modifiers: KeyModifiers::NONE,
    };
    let _ = reduce(state, Action::Mouse(ev));
}

fn setup_state() -> Result<(AppState, Uuid, Uuid), Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Charm);
    let me_id = Uuid::from_u128(10);
    let ch1 = Uuid::from_u128(100);
    let ch2 = Uuid::from_u128(101);
    state.servers = vec![serde_json::from_value(json!({
        "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme",
        "team_id": Uuid::from_u128(2),
    }))?];
    state.me = Some(serde_json::from_value(json!({
        "id": me_id, "user_id": 1, "username": "alice", "first_name": "Alice",
    }))?);
    let channels: Vec<Channel> = serde_json::from_value(json!([
        { "id": ch1, "name": "general", "display_name": "General", "type": "O" },
        { "id": ch2, "name": "random", "display_name": "Random", "type": "O" },
    ]))?;
    state.channels = channels;
    state.active_channel_id = Some(ch1);
    state.rebuild_sidebar();
    state.focus = FocusPane::Composer;
    Ok((state, ch1, ch2))
}

fn sample_post(id: u128, ch_id: Uuid, user_id: Uuid) -> Result<Post, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id), "channel_id": ch_id, "user_id": user_id,
        "message": "root message", "create_at": 1_700_000_000_000_u64,
    }))
}

#[test]
fn alt_m_opens_in_main_composer_and_blocks_thread_and_edit_modes() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, ch1, _) = setup_state()?;

    let _ = press(&mut state, KeyCode::Char('m'), KeyModifiers::ALT);
    assert!(matches!(state.overlay, Overlay::PriorityPicker(_)));
    state.dismiss_overlay();

    let root = sample_post(50, ch1, Uuid::from_u128(10))?;
    state.open_thread(ch1, root);
    state.focus = FocusPane::ThreadComposer;
    let _ = press(&mut state, KeyCode::Char('m'), KeyModifiers::ALT);
    assert_eq!(state.overlay, Overlay::None);
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.kind == BannerKind::Info && b.text.contains("channel root messages"))
    );

    state.close_thread();
    state.focus = FocusPane::Composer;
    state.editing_post = Some(EditingPost {
        post_id: Uuid::from_u128(50),
        channel_id: ch1,
        in_thread: false,
    });
    let _ = press(&mut state, KeyCode::Char('m'), KeyModifiers::ALT);
    assert_eq!(state.overlay, Overlay::None);
    state.editing_post = None;

    // Root scheduled post edit allows opening the priority picker.
    state.editing_scheduled = Some(ScheduledPostEntry::from_api(serde_json::from_value(
        json!({
            "id": Uuid::from_u128(90), "user_id": Uuid::from_u128(10),
            "channel_id": ch1, "message": "later", "scheduled_at": 1_800_000_000_000_u64
        }),
    )?));
    let _ = press(&mut state, KeyCode::Char('m'), KeyModifiers::ALT);
    assert!(matches!(state.overlay, Overlay::PriorityPicker(_)));
    state.dismiss_overlay();
    state.editing_scheduled = None;
    Ok(())
}

#[test]
fn alt_m_blocks_preview_channel_and_deactivated_dm() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, _) = setup_state()?;

    state.preview_channel = Some(serde_json::from_value(json!({
        "id": Uuid::from_u128(300), "name": "preview", "display_name": "Preview", "type": "O"
    }))?);
    let _ = press(&mut state, KeyCode::Char('m'), KeyModifiers::ALT);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );
    state.preview_channel = None;

    let dm_id = Uuid::from_u128(400);
    let peer_id = Uuid::from_u128(20);
    state.channels.push(serde_json::from_value(json!({
        "id": dm_id, "name": format!("{}__{peer_id}", Uuid::from_u128(10)),
        "display_name": "", "type": "D"
    }))?);
    state.users = HashMap::from([(
        peer_id,
        User {
            id: peer_id,
            user_id: Some(2),
            username: "departed".to_owned(),
            first_name: None,
            last_name: None,
            nickname: None,
            is_bot: false,
            delete_at: 1_700_000_000_000,
            public_picture_url: None,
        },
    )]);
    state.active_channel_id = Some(dm_id);
    let _ = press(&mut state, KeyCode::Char('m'), KeyModifiers::ALT);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );
    Ok(())
}

#[test]
fn slash_priority_handles_bare_valid_invalid_and_thread() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, ch1, _) = setup_state()?;

    state.replace_composer_text("/priority");
    let _ = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(matches!(state.overlay, Overlay::PriorityPicker(_)));
    state.dismiss_overlay();

    state.replace_composer_text("/priority urgent ack persistent");
    let _ = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(
        state.composer_priority,
        ComposerPriority {
            level: PostPriorityLevel::Urgent,
            requested_ack: true,
            persistent_notifications: true,
        }
    );

    for bad in [
        "/priority important persistent",
        "/priority standard ack",
        "/priority bogus",
    ] {
        state.replace_composer_text(bad);
        let _ = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(state.composer_priority.level, PostPriorityLevel::Urgent);
        assert_eq!(
            state.banner.as_ref().map(|b| b.kind),
            Some(BannerKind::Error)
        );
    }

    state.replace_composer_text("/priority standard");
    let _ = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(state.composer_priority.is_standard());

    let root = sample_post(55, ch1, Uuid::from_u128(10))?;
    state.open_thread(ch1, root);
    state.focus = FocusPane::ThreadComposer;
    state.replace_thread_composer_text("/priority urgent");
    let _ = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(state.composer_priority.is_standard());
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );
    Ok(())
}

#[test]
fn priority_picker_keyboard_cancel_leaves_composer_unchanged() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, _) = setup_state()?;

    let _ = press(&mut state, KeyCode::Char('m'), KeyModifiers::ALT);
    for code in [
        KeyCode::Char('j'),
        KeyCode::Char('j'),
        KeyCode::Char(' '),
        KeyCode::Down,
        KeyCode::Char(' '),
        KeyCode::End,
        KeyCode::Char(' '),
    ] {
        let _ = press(&mut state, code, KeyModifiers::NONE);
    }
    assert!(matches!(
        state.overlay,
        Overlay::PriorityPicker(PriorityPickerState {
            draft: ComposerPriority {
                level: PostPriorityLevel::Urgent,
                requested_ack: true,
                persistent_notifications: true,
            },
            ..
        })
    ));
    let _ = press(&mut state, KeyCode::Char('q'), KeyModifiers::NONE);
    assert_eq!(state.overlay, Overlay::None);
    assert!(state.composer_priority.is_standard());
    Ok(())
}

#[test]
fn priority_picker_mouse_selection_clears_incompatible_flags_and_outside_click_cancels()
-> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, _, _) = setup_state()?;
    let mut terminal = Terminal::new(TestBackend::new(80, 24))?;

    let _ = press(&mut state, KeyCode::Char('m'), KeyModifiers::ALT);
    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    let list = state.layout.get().overlay_list;

    // Click Urgent (2), Ack (3), Persistent (4), then downgrade to Important (1).
    for offset in [2_u16, 3, 4, 1] {
        click(&mut state, (list.x + 2, list.y + offset));
    }
    let _ = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state.composer_priority,
        ComposerPriority {
            level: PostPriorityLevel::Important,
            requested_ack: true,
            persistent_notifications: false,
        }
    );

    // Re-open, select Standard, then outside-click cancels without applying.
    let _ = press(&mut state, KeyCode::Char('m'), KeyModifiers::ALT);
    let _ = terminal.draw(|frame| ui::draw(frame, &state))?;
    let _ = press(&mut state, KeyCode::Home, KeyModifiers::NONE);
    let _ = press(&mut state, KeyCode::Char(' '), KeyModifiers::NONE);
    click(&mut state, (0, 0));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.composer_priority.level, PostPriorityLevel::Important);
    Ok(())
}

#[test]
fn send_message_and_attachments_forward_priority_and_reset_state() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, ch1, _) = setup_state()?;

    state.composer_priority = ComposerPriority {
        level: PostPriorityLevel::Urgent,
        requested_ack: true,
        persistent_notifications: true,
    };
    state.replace_composer_text("Deploy now");
    let effects = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(state.composer_priority.is_standard());
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage {
            channel_id,
            message,
            priority: Some(PostPriority {
                priority: PostPriorityLevel::Urgent,
                requested_ack: true,
                persistent_notifications: true,
            }),
            ..
        }) if *channel_id == ch1 && message == "Deploy now"
    )));

    state.composer_priority = ComposerPriority {
        level: PostPriorityLevel::Important,
        requested_ack: true,
        persistent_notifications: false,
    };
    state.pending_attachments.push(PendingAttachment {
        filename: "report.pdf".to_owned(),
        size: 1024,
        source: AttachmentSource::Bytes(vec![1, 2, 3]),
    });
    state.replace_composer_text("See attached");
    let effects = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(state.composer_priority.is_standard());
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessageWithAttachments(params))
            if params.channel_id == ch1
                && params.message == "See attached"
                && params.priority
                    == Some(PostPriority {
                        priority: PostPriorityLevel::Important,
                        requested_ack: true,
                        persistent_notifications: false,
                    })
    )));
    Ok(())
}

#[test]
fn ctrl_u_and_channel_switch_reset_priority_while_broadcast_confirm_preserves_it() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, ch1, ch2) = setup_state()?;

    state
        .composer_priority
        .set_level(PostPriorityLevel::Important);
    state.replace_composer_text("draft");
    let _ = press(&mut state, KeyCode::Char('u'), KeyModifiers::CONTROL);
    assert!(state.composer_priority.is_standard());

    state.channel_member_counts.insert(ch1, 25);
    state.composer_priority = ComposerPriority {
        level: PostPriorityLevel::Urgent,
        requested_ack: true,
        persistent_notifications: false,
    };
    state.replace_composer_text("Heads up @all");
    let effects = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(effects, Vec::new());
    assert!(matches!(state.overlay, Overlay::BroadcastConfirm(_)));
    assert_eq!(state.composer_priority.level, PostPriorityLevel::Urgent);

    let effects = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(state.overlay, Overlay::None);
    assert!(state.composer_priority.is_standard());
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendMessage {
            message,
            priority: Some(PostPriority {
                priority: PostPriorityLevel::Urgent,
                requested_ack: true,
                persistent_notifications: false,
            }),
            ..
        }) if message == "Heads up @all"
    )));

    state
        .composer_priority
        .set_level(PostPriorityLevel::Important);
    let _ = super::workspace::open_channel_by_id(&mut state, ch2);
    assert!(state.composer_priority.is_standard());
    Ok(())
}

#[test]
fn channel_draft_saves_and_restores_priority_without_textless_drafts() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, ch1, ch2) = setup_state()?;
    let urgent = PostPriority {
        priority: PostPriorityLevel::Urgent,
        requested_ack: true,
        persistent_notifications: true,
    };

    let _ = press(&mut state, KeyCode::Char('m'), KeyModifiers::ALT);
    for code in [KeyCode::Char('j'), KeyCode::Char(' '), KeyCode::Enter] {
        let fx = press(&mut state, code, KeyModifiers::NONE);
        assert!(
            !fx.iter()
                .any(|e| matches!(e, Effect::Post(PostEffect::UpsertDraft(_))))
        );
    }
    assert!(!state.has_channel_draft(ch1));

    state.replace_composer_text("Deploy checklist");
    let _ = press(&mut state, KeyCode::Char('m'), KeyModifiers::ALT);
    for code in [
        KeyCode::Char('j'),
        KeyCode::Char(' '),
        KeyCode::Down,
        KeyCode::Char(' '),
        KeyCode::End,
        KeyCode::Char(' '),
    ] {
        let _ = press(&mut state, code, KeyModifiers::NONE);
    }
    let fx = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpsertDraft(p))
            if p.channel_id == ch1
                && p.root_id.is_none()
                && p.message == "Deploy checklist"
                && p.priority.as_ref() == Some(&urgent)
    )));

    let _ = super::workspace::open_channel_by_id(&mut state, ch2);
    assert!(state.composer_priority.is_standard());
    let _ = super::workspace::open_channel_by_id(&mut state, ch1);
    assert_eq!(state.composer.lines().join("\n"), "Deploy checklist");
    assert_eq!(state.composer_priority.to_api_priority(), Some(urgent));
    Ok(())
}

#[test]
fn channel_draft_failed_delete_rollback_preserves_priority() -> TestResult {
    let _locale = TestLocaleGuard::set("en");
    let (mut state, ch1, _) = setup_state()?;
    let urgent = PostPriority {
        priority: PostPriorityLevel::Urgent,
        requested_ack: true,
        persistent_notifications: true,
    };
    state.drafts.upsert_local(
        ch1,
        None,
        "Deploy checklist".to_owned(),
        Some(urgent.clone()),
    );

    let del_fx = super::drafts::clear_draft_and_emit(&mut state, ch1, None);
    let del = del_fx
        .into_iter()
        .find_map(|e| match e {
            Effect::Post(PostEffect::DeleteDraft(p)) => Some(p),
            _ => None,
        })
        .ok_or("expected DeleteDraft effect")?;
    assert_eq!(del.priority, Some(urgent.clone()));

    let _ = reduce(
        &mut state,
        Action::Post(super::PostAction::DraftDeleteFailed(Box::new(
            super::DraftDeleteFailure {
                generation: del.generation,
                subdomain: del.subdomain,
                user_id: del.user_id,
                channel_id: del.channel_id,
                root_id: del.root_id,
                message: del.message,
                priority: del.priority,
                update_at: del.update_at,
            },
        ))),
    );
    let restored = state
        .drafts
        .get(ch1, None)
        .ok_or("missing rolled-back draft")?;
    assert!(restored.delete_failed);
    assert_eq!(restored.priority, Some(urgent));
    Ok(())
}
