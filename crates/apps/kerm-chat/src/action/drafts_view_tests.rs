//! Unit tests for scheduled messages, schedule modal, `/schedule`, `/drafts`, and realtime refresh.

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::{
    channel::Channel,
    post::{PostPriority, PostPriorityLevel},
    scheduled::ScheduledPost,
    server::Server,
    user::CurrentUser,
};
use kerm_chat_core::{messages::ComposerPriority, scheduled::ScheduledPostEntry};
use kerm_chat_rt::{EventScope, RealtimeEvent};
use kerm_tui::ThemePreset;
use uuid::Uuid;

use super::{
    Action, Effect, PostEffect, QueryEffect, ScheduledAction, WorkspaceAction, WorkspaceSnapshot,
    reduce,
};
use crate::state::{
    AppState, BannerKind, DraftsTab, FocusPane, MainView, Overlay, ScheduleModalFocus,
    ScheduleSource,
};

fn seeded_state() -> Result<(AppState, Uuid, Uuid), Box<dyn std::error::Error>> {
    let (team_id, ch_id, me_id) = (
        Uuid::from_u128(10),
        Uuid::from_u128(20),
        Uuid::from_u128(30),
    );
    let server: Server = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme", "team_id": team_id
    }))?;
    let me: CurrentUser = serde_json::from_value(serde_json::json!({
        "id": me_id, "user_id": 7, "username": "me"
    }))?;
    let channel: Channel = serde_json::from_value(serde_json::json!({
        "id": ch_id, "team_id": team_id, "type": "O", "display_name": "General", "name": "general"
    }))?;
    let mut state = AppState::new(ThemePreset::Charm);
    let snapshot = WorkspaceSnapshot {
        channels: vec![channel],
        ..WorkspaceSnapshot::minimal(vec![server], me)
    };
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation,
            snapshot: Box::new(snapshot),
        }),
    );
    Ok((state, ch_id, me_id))
}

fn sample_scheduled_api_post(id: u128, user_id: Uuid, channel_id: Uuid) -> ScheduledPost {
    ScheduledPost {
        id: Uuid::from_u128(id),
        user_id,
        channel_id,
        root_id: None,
        message: "Deploy at 18:00".to_owned(),
        file_ids: Vec::new(),
        props: BTreeMap::new(),
        priority: None,
        create_at: 100,
        update_at: 100,
        delete_at: None,
        scheduled_at: 1_900_000_000_000,
        processed_at: 0,
        error_code: String::new(),
    }
}

fn press(state: &mut AppState, code: KeyCode, mods: KeyModifiers) -> Vec<Effect> {
    reduce(state, Action::Key(KeyEvent::new(code, mods)))
}

#[test]
fn alt_s_opens_schedule_modal_preserves_composer_on_403_and_clears_on_success()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    let _ = press(&mut state, KeyCode::Char('s'), KeyModifiers::ALT);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Info)
    );

    state.replace_composer_text("Deploy at 18:00");
    state.upsert_local_draft(ch_id, None, "Deploy at 18:00".to_owned());
    let _ = press(&mut state, KeyCode::Char('s'), KeyModifiers::ALT);
    assert!(matches!(state.overlay, Overlay::ScheduleModal(_)));

    let effects = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.composer.lines().join("\n"), "Deploy at 18:00");
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::CreateScheduledPost(p))
            if p.channel_id == ch_id && p.message == "Deploy at 18:00"
    )));
    let generation = state.workspace_generation;
    let fail = Action::Scheduled(ScheduledAction::Failed {
        generation,
        send_now_id: None,
        message: "HTTP 403".to_owned(),
    });
    let _ = reduce(&mut state, fail);
    assert_eq!(state.composer.lines().join("\n"), "Deploy at 18:00");
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );

    let mut created = sample_scheduled_api_post(500, me_id, ch_id);
    created.message = "Deploy at 18:00".to_owned();
    let fx_ok = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::Created {
            generation,
            post: Box::new(created),
            source: Some(ScheduleSource::ChannelComposer),
        }),
    );
    assert_eq!(state.composer.lines().join("\n"), "");
    assert!(!state.has_channel_draft(ch_id) && state.scheduled.len() == 1);
    assert!(
        fx_ok
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::DeleteDraft(_))))
    );
    Ok(())
}

#[test]
fn schedule_modal_custom_input_rejects_past_timestamp_and_keeps_modal_open()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_state()?;
    state.replace_composer_text("Reminder");
    let _ = press(&mut state, KeyCode::Char('s'), KeyModifiers::ALT);
    let _ = press(&mut state, KeyCode::Tab, KeyModifiers::NONE);
    assert!(matches!(
        &state.overlay,
        Overlay::ScheduleModal(m) if m.focus == ScheduleModalFocus::CustomInput
    ));
    let _ = reduce(&mut state, Action::Paste("2020-01-01 09:00".to_owned()));
    let fx = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(fx, Vec::new());
    assert!(matches!(&state.overlay, Overlay::ScheduleModal(m) if m.error.is_some()));
    Ok(())
}

#[test]
fn drafts_view_scheduled_actions_and_realtime_refresh_work()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    let sched_id = Uuid::from_u128(600);
    state
        .scheduled
        .upsert(ScheduledPostEntry::from_api(sample_scheduled_api_post(
            600, me_id, ch_id,
        )));

    let fx_open = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    assert_eq!(state.main_view, MainView::Drafts);
    assert_eq!(state.focus, FocusPane::DraftsList);
    assert!(
        fx_open
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadScheduledPosts { .. })))
    );

    let _ = press(&mut state, KeyCode::Right, KeyModifiers::NONE);
    assert_eq!(state.drafts_view.tab, DraftsTab::Scheduled);
    let _ = press(&mut state, KeyCode::Char('r'), KeyModifiers::NONE);
    assert!(matches!(&state.overlay, Overlay::ScheduleModal(m) if m.is_reschedule()));
    state.dismiss_overlay();

    let fx_send = press(&mut state, KeyCode::Char('s'), KeyModifiers::NONE);
    assert!(fx_send.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendScheduledNow(p)) if p.scheduled_id == sched_id
    )));

    let fx_del = press(&mut state, KeyCode::Char('d'), KeyModifiers::NONE);
    assert!(fx_del.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::DeleteScheduledPost(p)) if p.id == sched_id
    )));

    let generation = state.workspace_generation;
    let fx_rt = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Posts,
                event_name: "scheduled_post_updated".to_owned(),
                channel: None,
                data: None,
            },
        },
    );
    assert!(
        fx_rt
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadScheduledPosts { .. })))
    );
    Ok(())
}

#[test]
fn editing_scheduled_lifecycle_clears_on_channel_switch_and_thread_close()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    let ch_entry = ScheduledPostEntry::from_api(sample_scheduled_api_post(701, me_id, ch_id));
    state.editing_scheduled = Some(ch_entry);
    state.replace_composer_text("/help");
    assert!(!state.is_slash_completion_mode(false));

    state.reset_active_channel_state();
    assert!(state.editing_scheduled.is_none());
    assert_eq!(state.composer.lines().join("\n"), "");

    let root_id = Uuid::from_u128(702);
    let root_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": root_id, "channel_id": ch_id, "user_id": me_id, "message": "Root", "create_at": 100
    }))?;
    state.open_thread(ch_id, root_post);
    let mut thread_sched = sample_scheduled_api_post(703, me_id, ch_id);
    thread_sched.root_id = Some(root_id);
    state.editing_scheduled = Some(ScheduledPostEntry::from_api(thread_sched));
    state.close_thread();
    assert!(state.editing_scheduled.is_none());
    Ok(())
}

#[test]
fn slash_schedule_preserves_attachments_on_403_and_clears_on_created()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    state
        .pending_attachments
        .push(kerm_chat_core::attachments::PendingAttachment::from_bytes(
            "report.txt".to_owned(),
            b"data".to_vec(),
        ));
    state.replace_composer_text("/schedule +30m Ship it");
    let fx = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::CreateScheduledPost(p))
            if p.attachments.len() == 1 && p.source == Some(ScheduleSource::SlashCommand)
    )));
    assert_eq!(state.pending_attachments.len(), 1);

    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::Failed {
            generation,
            send_now_id: None,
            message: "HTTP 403".to_owned(),
        }),
    );
    assert_eq!(state.pending_attachments.len(), 1);

    let mut post = sample_scheduled_api_post(704, me_id, ch_id);
    post.file_ids = vec!["f1".to_owned()];
    let _ = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::Created {
            generation,
            post: Box::new(post),
            source: Some(ScheduleSource::SlashCommand),
        }),
    );
    assert_eq!(state.pending_attachments.len(), 0);
    Ok(())
}

#[test]
fn empty_submit_with_attachments_preserves_editing_scheduled()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    state.editing_scheduled = Some(ScheduledPostEntry::from_api(sample_scheduled_api_post(
        705, me_id, ch_id,
    )));
    state
        .pending_attachments
        .push(kerm_chat_core::attachments::PendingAttachment::from_bytes(
            "img.png".to_owned(),
            b"png".to_vec(),
        ));
    state.clear_composer();
    let fx = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(fx, Vec::new());
    assert!(state.editing_scheduled.is_some());
    Ok(())
}

#[test]
fn leaving_drafts_view_emits_read_receipt_and_jump_syncs_sidebar()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    let post_id = Uuid::from_u128(706);
    let post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": post_id, "channel_id": ch_id, "user_id": me_id, "message": "Hello", "create_at": 200
    }))?;
    state.upsert_post(post);
    state.members.insert(
        ch_id,
        serde_json::from_value(serde_json::json!({
            "channel_id": ch_id, "user_id": me_id, "msg_count": 0, "mention_count": 0,
            "msg_count_root": 0, "last_viewed_at": 100
        }))?,
    );
    if let Some(ch) = state.channels.iter_mut().find(|c| c.id == ch_id) {
        ch.total_msg_count = 1;
        ch.total_msg_count_root = 1;
    }

    let _ = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    assert_eq!(state.main_view, MainView::Drafts);

    let fx_leave = press(&mut state, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(state.main_view, MainView::Channel);
    assert!(fx_leave.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::MarkChannelViewed { channel_id, .. }) if *channel_id == ch_id
    )));

    let _ = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    assert_eq!(state.main_view, MainView::Drafts);
    let _ = super::jump::jump_to_post(&mut state, ch_id, post_id, None);
    assert_eq!(state.main_view, MainView::Channel);
    let selected_row = state.sidebar_rows.get(state.selected_row);
    assert!(matches!(
        selected_row,
        Some(crate::state::SidebarRow::Channel(entry)) if entry.channel.id == ch_id
    ));
    Ok(())
}

#[test]
fn editing_regular_post_clears_editing_scheduled() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    let post_id = Uuid::from_u128(707);
    let post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": post_id, "channel_id": ch_id, "user_id": me_id, "message": "Own message", "create_at": 200
    }))?;
    state.upsert_post(post);
    state.editing_scheduled = Some(ScheduledPostEntry::from_api(sample_scheduled_api_post(
        708, me_id, ch_id,
    )));
    state.focus = FocusPane::Messages;
    state.stream.selected_post_id = Some(post_id);

    let _ = press(&mut state, KeyCode::Char('e'), KeyModifiers::NONE);
    assert!(state.editing_scheduled.is_none());
    assert!(state.editing_post.is_some_and(|e| e.post_id == post_id));
    Ok(())
}

#[test]
fn channel_switch_from_drafts_view_resets_focus_to_composer()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _ch_id, _me_id) = seeded_state()?;
    let _ = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    assert_eq!(state.main_view, MainView::Drafts);
    assert_eq!(state.focus, FocusPane::DraftsList);

    let _ = press(&mut state, KeyCode::Down, KeyModifiers::ALT);
    assert_eq!(state.main_view, MainView::Channel);
    assert_eq!(state.focus, FocusPane::Composer);
    Ok(())
}

#[test]
fn hidden_thread_is_not_focusable_while_drafts_view_is_active()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    let root_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(709), "channel_id": ch_id, "user_id": me_id,
        "message": "Root", "create_at": 100
    }))?;
    let _ = state.open_thread(ch_id, root_post);
    let mut regions = state.layout.get();
    regions.narrow_thread_only = true;
    state.layout.set(regions);

    let _ = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    assert_eq!(state.main_view, MainView::Drafts);
    assert_eq!(state.focus, FocusPane::DraftsList);

    // Alt+4 / Alt+5 must not focus hidden ThreadMessages / ThreadComposer.
    let _ = press(&mut state, KeyCode::Char('4'), KeyModifiers::ALT);
    assert_eq!(state.focus, FocusPane::DraftsList);
    let _ = press(&mut state, KeyCode::Char('5'), KeyModifiers::ALT);
    assert_eq!(state.focus, FocusPane::DraftsList);

    // Alt+2 keeps focus on DraftsList even with stale narrow_thread_only.
    let _ = press(&mut state, KeyCode::Char('2'), KeyModifiers::ALT);
    assert_eq!(state.focus, FocusPane::DraftsList);

    // Alt+3 leaves Drafts view to the channel composer rather than hidden ThreadComposer.
    let _ = press(&mut state, KeyCode::Char('3'), KeyModifiers::ALT);
    assert_eq!(state.main_view, MainView::Channel);
    assert_eq!(state.focus, FocusPane::Composer);

    // Closing a thread while in Drafts view restores DraftsList, not hidden Messages.
    let _ = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    state.focus = FocusPane::ThreadMessages;
    state.close_thread();
    assert_eq!(state.focus, FocusPane::DraftsList);
    Ok(())
}

#[test]
fn async_sent_draft_removal_clamps_drafts_view_selection() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, ch_id, me_id) = seeded_state()?;
    let ch2 = Uuid::from_u128(21);
    let _ = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    state
        .drafts
        .upsert_local_at((ch_id, None), "First draft".into(), None, 200);
    state
        .drafts
        .upsert_local_at((ch2, None), "Second draft".into(), None, 100);
    state.drafts_view.selected_index = 1;
    assert_eq!(state.drafts.len(), 2);

    let sent_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(710), "channel_id": ch_id, "user_id": me_id,
        "message": "First draft", "create_at": 300
    }))?;
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Post(super::PostAction::Sent {
            generation,
            sent: Box::new(super::SentPost {
                post: sent_post,
                draft_policy: kerm_chat_core::drafts::DraftClearPolicy::IfUnchanged(None),
            }),
        }),
    );

    assert_eq!(state.drafts.len(), 1);
    assert_eq!(state.drafts_view.selected_index, 0);
    assert!(state.selected_drafts_view_draft().is_some());
    Ok(())
}

#[test]
fn vim_pending_nav_chord_in_drafts_list_cancels_on_escape_without_leaving()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _ch_id, _me_id) = seeded_state()?;
    state.keymap = crate::keymap::ChatKeymap::from_preset(kerm_tui::KeymapPreset::Vim);
    let _ = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    state
        .drafts
        .upsert_local(Uuid::from_u128(21), None, "Keep me".into(), None);
    assert_eq!(state.main_view, MainView::Drafts);

    // Start `g g` chord, then cancel with Esc -> must stay in Drafts view.
    let _ = press(&mut state, KeyCode::Char('g'), KeyModifiers::NONE);
    assert_eq!(state.keymap.pending_prefix().as_deref(), Some("g"));
    let _ = press(&mut state, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(state.keymap.pending_prefix(), None);
    assert_eq!(state.main_view, MainView::Drafts);

    // Start `g g` chord, then press `d` -> cancels chord without deleting draft.
    let _ = press(&mut state, KeyCode::Char('g'), KeyModifiers::NONE);
    let _ = press(&mut state, KeyCode::Char('d'), KeyModifiers::NONE);
    assert_eq!(state.keymap.pending_prefix(), None);
    assert_eq!(state.drafts.len(), 1);
    Ok(())
}

#[test]
fn stale_scheduled_list_loaded_is_ignored_after_mutation() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, ch_id, me_id) = seeded_state()?;
    let sched_post = sample_scheduled_api_post(801, me_id, ch_id);
    let sched_id = sched_post.id;
    state
        .scheduled
        .upsert(ScheduledPostEntry::from_api(sched_post.clone()));

    let fx_open = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    let stale_req_id = fx_open
        .iter()
        .find_map(|e| match e {
            Effect::Query(QueryEffect::LoadScheduledPosts { request_id, .. }) => Some(*request_id),
            _ => None,
        })
        .ok_or("expected LoadScheduledPosts effect")?;

    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::Deleted {
            generation,
            id: sched_id,
        }),
    );
    assert_eq!(state.scheduled.len(), 0);

    let _ = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::ListLoaded {
            generation,
            request_id: stale_req_id,
            posts: vec![sched_post],
        }),
    );
    assert_eq!(state.scheduled.len(), 0);
    Ok(())
}

#[test]
fn send_now_guards_duplicates_and_preserves_entry_when_delete_fails()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    let sched_id = Uuid::from_u128(802);
    state
        .scheduled
        .upsert(ScheduledPostEntry::from_api(sample_scheduled_api_post(
            802, me_id, ch_id,
        )));
    let _ = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    let _ = press(&mut state, KeyCode::Right, KeyModifiers::NONE);

    let fx1 = press(&mut state, KeyCode::Char('s'), KeyModifiers::NONE);
    assert_eq!(fx1.len(), 1);
    let fx2 = press(&mut state, KeyCode::Char('s'), KeyModifiers::NONE);
    assert_eq!(fx2, Vec::new());

    let sent_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(803), "channel_id": ch_id, "user_id": me_id,
        "message": "Scheduled hello", "create_at": 400
    }))?;
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::SentNow {
            generation,
            scheduled_id: sched_id,
            post: Box::new(sent_post),
            delete_failed: true,
        }),
    );
    assert_eq!(state.scheduled.len(), 1);
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );

    // Retry is unlocked after completion; a subsequent failed send unlocks retry too.
    let fx3 = press(&mut state, KeyCode::Char('s'), KeyModifiers::NONE);
    assert_eq!(fx3.len(), 1);
    let _ = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::Failed {
            generation,
            send_now_id: Some(sched_id),
            message: "HTTP 500".to_owned(),
        }),
    );
    let fx4 = press(&mut state, KeyCode::Char('s'), KeyModifiers::NONE);
    assert_eq!(fx4.len(), 1);
    Ok(())
}

#[test]
fn created_preserves_modified_composer_attachments_and_draft()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    state.replace_composer_text("Newer message typed while uploading");
    state.upsert_local_draft(ch_id, None, "Newer message typed while uploading".into());
    state
        .pending_attachments
        .push(kerm_chat_core::attachments::PendingAttachment::from_bytes(
            "later.txt".into(),
            b"x".to_vec(),
        ));

    let mut post = sample_scheduled_api_post(810, me_id, ch_id);
    post.message = "Original scheduled msg".to_owned();
    let generation = state.workspace_generation;
    let fx = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::Created {
            generation,
            post: Box::new(post),
            source: Some(ScheduleSource::ChannelComposer),
        }),
    );
    assert_eq!(
        state.composer.lines().join("\n"),
        "Newer message typed while uploading"
    );
    assert_eq!(state.pending_attachments.len(), 1);
    assert!(state.has_channel_draft(ch_id));
    assert_eq!(fx, Vec::new());
    Ok(())
}

#[test]
fn editing_scheduled_reconciles_on_update_delete_and_cross_composer_edit()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    state.upsert_local_draft(ch_id, None, "Saved channel draft".into());
    let mut sched = sample_scheduled_api_post(811, me_id, ch_id);
    state
        .scheduled
        .upsert(ScheduledPostEntry::from_api(sched.clone()));
    state.editing_scheduled = Some(ScheduledPostEntry::from_api(sched.clone()));
    state.replace_composer_text("Editing scheduled");

    // Concurrent reschedule updates editing_scheduled.scheduled_at in place.
    sched.scheduled_at = 1_900_000_000_000;
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::Updated {
            generation,
            post: Box::new(sched.clone()),
        }),
    );
    assert_eq!(
        state.editing_scheduled.as_ref().map(|e| e.scheduled_at),
        Some(1_900_000_000_000)
    );

    // Entering regular edit mode in thread restores the channel composer's saved draft.
    let root_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(812), "channel_id": ch_id, "user_id": me_id,
        "message": "Thread root", "create_at": 100
    }))?;
    state.open_thread(ch_id, root_post);
    let _ = super::composer_input::enter_edit_mode(
        &mut state,
        Uuid::from_u128(812),
        ch_id,
        "Thread root",
        true,
    );
    assert!(state.editing_scheduled.is_none());
    assert_eq!(state.composer.lines().join("\n"), "Saved channel draft");

    // Deleting a scheduled post while editing exits edit mode and restores draft.
    state.editing_scheduled = Some(ScheduledPostEntry::from_api(sched.clone()));
    state.replace_composer_text("Will be deleted");
    let _ = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::Deleted {
            generation,
            id: sched.id,
        }),
    );
    assert!(state.editing_scheduled.is_none());
    assert_eq!(state.composer.lines().join("\n"), "Saved channel draft");
    Ok(())
}

#[test]
fn scheduled_edit_submit_and_thread_composer_scheduling_work()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    let sched = sample_scheduled_api_post(813, me_id, ch_id);
    state
        .scheduled
        .upsert(ScheduledPostEntry::from_api(sched.clone()));
    let _ = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    let _ = press(&mut state, KeyCode::Right, KeyModifiers::NONE);
    let _ = press(&mut state, KeyCode::Char('e'), KeyModifiers::NONE);
    assert!(state.editing_scheduled.is_some());

    state.replace_composer_text("Updated scheduled body");
    let fx_upd = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(fx_upd.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateScheduledPost(p))
            if p.id == sched.id && p.message == "Updated scheduled body"
    )));

    // Thread composer Alt+s creates a thread-scoped scheduled post.
    let root_id = Uuid::from_u128(814);
    let root_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": root_id, "channel_id": ch_id, "user_id": me_id, "message": "Root", "create_at": 100
    }))?;
    state.open_thread(ch_id, root_post);
    state.replace_thread_composer_text("Thread scheduled reply");
    let _ = press(&mut state, KeyCode::Char('s'), KeyModifiers::ALT);
    let fx_thread = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(fx_thread.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::CreateScheduledPost(p))
            if p.root_id == Some(root_id)
                && p.source == Some(ScheduleSource::ThreadComposer)
                && p.message == "Thread scheduled reply"
    )));
    Ok(())
}

const fn urgent_priority() -> PostPriority {
    PostPriority {
        priority: PostPriorityLevel::Urgent,
        requested_ack: true,
        persistent_notifications: true,
    }
}

const fn important_priority() -> PostPriority {
    PostPriority {
        priority: PostPriorityLevel::Important,
        requested_ack: true,
        persistent_notifications: false,
    }
}

#[test]
fn scheduled_create_captures_and_resets_priority_on_confirm()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    let generation = state.workspace_generation;
    let urgent = urgent_priority();

    state.replace_composer_text("Deploy at 18:00");
    state.composer_priority = ComposerPriority::from_api_priority(Some(&urgent));
    let _ = press(&mut state, KeyCode::Char('s'), KeyModifiers::ALT);
    let fx = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::CreateScheduledPost(p))
            if p.channel_id == ch_id && p.priority.as_ref() == Some(&urgent)
    )));
    let mut created = sample_scheduled_api_post(820, me_id, ch_id);
    created.priority = Some(urgent);
    let _ = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::Created {
            generation,
            post: Box::new(created),
            source: Some(ScheduleSource::ChannelComposer),
        }),
    );
    assert!(state.composer_priority.is_standard());
    Ok(())
}

#[test]
fn slash_schedule_captures_and_resets_priority_on_confirm() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, ch_id, me_id) = seeded_state()?;
    let important = important_priority();
    state.composer_priority = ComposerPriority::from_api_priority(Some(&important));
    state.replace_composer_text("/schedule +30m Check metrics");
    let fx_slash = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(fx_slash.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::CreateScheduledPost(p))
            if p.message == "Check metrics" && p.priority.as_ref() == Some(&important)
    )));
    let mut slash_created = sample_scheduled_api_post(821, me_id, ch_id);
    slash_created.message = "Check metrics".to_owned();
    slash_created.priority = Some(important);
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::Created {
            generation,
            post: Box::new(slash_created),
            source: Some(ScheduleSource::SlashCommand),
        }),
    );
    assert!(state.composer_priority.is_standard());
    Ok(())
}

#[test]
fn scheduled_reschedule_and_send_now_preserve_priority() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    let urgent = urgent_priority();
    let mut post = sample_scheduled_api_post(822, me_id, ch_id);
    post.priority = Some(urgent.clone());
    state
        .scheduled
        .upsert(ScheduledPostEntry::from_api(post.clone()));

    let _ = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    let _ = press(&mut state, KeyCode::Right, KeyModifiers::NONE);
    let _ = press(&mut state, KeyCode::Char('r'), KeyModifiers::NONE);
    let fx_resched = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(fx_resched.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateScheduledPost(p))
            if p.id == post.id && p.priority.as_ref() == Some(&urgent)
    )));

    let fx_send_now = press(&mut state, KeyCode::Char('s'), KeyModifiers::NONE);
    assert!(fx_send_now.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SendScheduledNow(p))
            if p.scheduled_id == post.id && p.priority.as_ref() == Some(&urgent)
    )));
    Ok(())
}

#[test]
fn scheduled_edit_restores_and_updates_root_priority() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    let important = important_priority();
    let urgent = urgent_priority();

    let mut root_sched = sample_scheduled_api_post(830, me_id, ch_id);
    root_sched.priority = Some(important.clone());
    state
        .scheduled
        .upsert(ScheduledPostEntry::from_api(root_sched.clone()));

    let _ = press(&mut state, KeyCode::Char('d'), KeyModifiers::ALT);
    let _ = press(&mut state, KeyCode::Right, KeyModifiers::NONE);
    let _ = press(&mut state, KeyCode::Char('e'), KeyModifiers::NONE);
    assert_eq!(state.composer_priority.to_api_priority(), Some(important));

    // Edit priority via `/priority` while editing root scheduled post keeps edit mode & body.
    state.replace_composer_text("/priority urgent ack persistent");
    let _ = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(state.editing_scheduled.is_some());
    assert_eq!(state.composer.lines().join("\n"), "Deploy at 18:00");
    assert_eq!(
        state.composer_priority.to_api_priority(),
        Some(urgent.clone())
    );

    state.replace_composer_text("Deploy urgently");
    let fx_upd = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(fx_upd.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateScheduledPost(p))
            if p.id == root_sched.id
                && p.message == "Deploy urgently"
                && p.priority.as_ref() == Some(&urgent)
    )));
    assert!(state.composer_priority.is_standard());
    Ok(())
}

#[test]
fn scheduled_edit_blocks_and_strips_thread_priority() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_id, me_id) = seeded_state()?;
    let root_id = Uuid::from_u128(831);
    let root_post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": root_id, "channel_id": ch_id, "user_id": me_id, "message": "Root", "create_at": 100
    }))?;
    state.open_thread(ch_id, root_post);
    let mut thread_sched = sample_scheduled_api_post(832, me_id, ch_id);
    thread_sched.root_id = Some(root_id);
    state.editing_scheduled = Some(ScheduledPostEntry::from_api(thread_sched.clone()));
    state.focus = FocusPane::ThreadComposer;
    state.replace_thread_composer_text("/priority urgent");
    let _ = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(state.editing_scheduled.is_some());
    assert!(state.composer_priority.is_standard());

    state.replace_thread_composer_text("Updated thread reply");
    let fx_thread_upd = press(&mut state, KeyCode::Enter, KeyModifiers::NONE);
    assert!(fx_thread_upd.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateScheduledPost(p))
            if p.id == thread_sched.id && p.priority.is_none()
    )));
    Ok(())
}

#[test]
fn schedule_modal_presets_respect_common_nav_cancel_when_global_dismiss_unbound()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _, _) = seeded_state()?;
    let file = kerm_tui::KeymapFile::parse_toml(
        "[common.global]\ndismiss = []\n[common.nav]\ncancel = [\"q\"]\n",
    );
    state.keymap = crate::keymap::ChatKeymap::load(kerm_tui::KeymapPreset::Default, &file);
    state.replace_composer_text("Deploy at 5pm");
    let _ = press(&mut state, KeyCode::Char('s'), KeyModifiers::ALT);
    assert!(matches!(state.overlay, Overlay::ScheduleModal(_)));

    let _ = press(&mut state, KeyCode::Char('q'), KeyModifiers::NONE);
    assert_eq!(state.overlay, Overlay::None);
    Ok(())
}
