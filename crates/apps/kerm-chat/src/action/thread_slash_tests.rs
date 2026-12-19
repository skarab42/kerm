//! TEA unit tests for thread composer slash autocomplete, key interactions, and command dispatch.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::{
    channel::{Channel, ChannelMarkUnread},
    post::Post,
    scheduled::ScheduledPost,
    server::Server,
    user::CurrentUser,
};
use kerm_chat_core::{attachments::PendingAttachment, command::ServerCommand};
use kerm_tui::ThemePreset;
use uuid::Uuid;

use super::{
    Action, ClipboardTarget, DraftClearPolicy, Effect, MediaEffect, MeetEffect, PostEffect,
    ReplyOrigin, ScheduledAction, SentPost, SessionEffect, ThreadAction,
    params::ExecuteCommandParams, reduce,
};
use crate::state::{
    AppState, BannerKind, CompletionVisibility, EditingPost, FocusPane, MainView, ScheduleSource,
};

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn type_in_thread(state: &mut AppState, text: &str) {
    for ch in text.chars() {
        let _ = reduce(state, key(KeyCode::Char(ch)));
    }
}

fn thread_text(state: &AppState) -> String {
    state
        .thread
        .as_deref()
        .map_or_default(|t| t.composer.lines().join("\n"))
}

fn seeded_thread_state() -> Result<(AppState, Uuid, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Charm);
    let srv: Server = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440000","name":"acme","display_name":"Acme","team_id":"550e8400-e29b-41d4-a716-446655440000"}"#,
    )?;
    let me: CurrentUser = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440010","user_id":10,"username":"me"}"#,
    )?;
    let ch_gen: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
    )?;
    let ch_dev: Channel = serde_json::from_str(
        r#"{"id":"550e8400-e29b-41d4-a716-446655440002","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"Dev","name":"dev"}"#,
    )?;
    let root_id = Uuid::from_u128(0xABCD_0001);
    let root: Post = serde_json::from_value(serde_json::json!({
        "id": root_id,
        "channel_id": ch_dev.id,
        "user_id": me.id,
        "message": "Thread root",
        "create_at": 1_700_000_000_000_u64
    }))?;
    let (gen_id, dev_id) = (ch_gen.id, ch_dev.id);
    state.servers = vec![srv];
    state.active_server_idx = 0;
    state.me = Some(me);
    state.channels = vec![ch_gen, ch_dev];
    state.active_channel_id = Some(gen_id);
    state.server_commands = vec![ServerCommand {
        name: "shrug".to_owned(),
        hint: "[message]".to_owned(),
        description: "Append shrug".to_owned(),
    }];
    state.rebuild_sidebar();
    state.open_thread(dev_id, root);
    assert_eq!(state.focus, FocusPane::ThreadComposer);
    Ok((state, gen_id, dev_id, root_id))
}

#[test]
fn thread_slash_completions_support_local_server_args_and_suppression()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _, dev_id, root_id) = seeded_thread_state()?;

    // Bare `/` lists local + server commands
    state.replace_thread_composer_text("/");
    assert!(state.is_slash_completion_mode(true));
    let all = state.completions_for(true);
    assert!(all.iter().any(|c| c.label == "/help"));
    assert!(all.iter().any(|c| c.label == "/shrug"));

    // Fuzzy match on server command
    state.replace_thread_composer_text("/shr");
    assert_eq!(
        state
            .completions_for(true)
            .first()
            .map(|c| c.label.as_str()),
        Some("/shrug")
    );

    // Argument completion (`/status `)
    state.replace_thread_composer_text("/status ");
    let status_args = state.completions_for(true);
    assert!(status_args.iter().any(|c| c.insert == "/status dnd"));

    // Suppressed for `//` escape
    state.replace_thread_composer_text("//help");
    assert!(!state.is_slash_completion_mode(true));
    assert_eq!(state.completions_for(true), Vec::new());

    // Suppressed for multi-line input
    state.replace_thread_composer_text("/help\nsecond line");
    assert!(!state.is_slash_completion_mode(true));
    assert_eq!(state.completions_for(true), Vec::new());

    // Suppressed while editing a post in the thread
    state.replace_thread_composer_text("/help");
    state.editing_post = Some(EditingPost {
        post_id: root_id,
        channel_id: dev_id,
        in_thread: true,
    });
    assert!(!state.is_slash_completion_mode(true));
    assert_eq!(state.completions_for(true), Vec::new());
    Ok(())
}

#[test]
fn thread_slash_tab_backtab_right_ghost_and_esc_dismiss() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, _, _, _) = seeded_thread_state()?;

    // Type `/status ` -> Tab cycles forward, Shift+Tab cycles backward without leaving ThreadComposer
    type_in_thread(&mut state, "/status ");
    let _ = reduce(&mut state, key(KeyCode::Tab));
    assert_eq!(state.focus, FocusPane::ThreadComposer);
    let first = thread_text(&state);
    assert!(first.starts_with("/status "));
    let _ = reduce(&mut state, key(KeyCode::Tab));
    let second = thread_text(&state);
    assert_ne!(second, first);
    let _ = reduce(&mut state, key(KeyCode::BackTab));
    assert_eq!(thread_text(&state), first);

    // Esc dismisses completions without clearing buffer or closing thread
    let _ = reduce(&mut state, key(KeyCode::Esc));
    assert!(state.thread.is_some());
    assert_eq!(
        state.thread.as_deref().map(|t| t.completion_visibility),
        Some(CompletionVisibility::Dismissed)
    );
    assert_eq!(thread_text(&state), first);

    // Right arrow accepts inline ghost text for slash command after typing again
    state.clear_thread_composer();
    type_in_thread(&mut state, "/shr");
    let _ = reduce(&mut state, key(KeyCode::Right));
    assert_eq!(thread_text(&state), "/shrug ");
    Ok(())
}

#[test]
fn thread_double_slash_escape_sends_literal_slash_and_clears_on_ack()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _, dev_id, root_id) = seeded_thread_state()?;
    state.replace_thread_composer_text("//notacommand");

    let fx = reduce(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        fx.as_slice(),
        [Effect::Post(PostEffect::SendThreadReply(p))]
            if p.channel_id == dev_id && p.root_post_id == root_id && p.message == "/notacommand"
    ));

    // When the server acknowledges the reply, the thread composer clears even though text was `//...`
    let sent_post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(0xABCD_0002),
        "channel_id": dev_id,
        "root_id": root_id,
        "user_id": state.me.as_ref().map(|m| m.id),
        "message": "/notacommand",
        "create_at": 1_700_000_000_100_u64
    }))?;
    let generation = state.workspace_generation;
    let subdomain = state
        .active_server()
        .map(|s| s.name.clone())
        .ok_or("missing active server")?;
    let sender_user_id = state.me.as_ref().map(|m| m.id).ok_or("missing me")?;
    let _ = reduce(
        &mut state,
        Action::Thread(ThreadAction::ReplySent {
            origin: ReplyOrigin {
                generation,
                subdomain,
                sender_user_id,
            },
            sent: Box::new(SentPost {
                post: sent_post,
                draft_policy: DraftClearPolicy::Keep,
            }),
        }),
    );
    assert_eq!(thread_text(&state), "");
    Ok(())
}

#[test]
fn thread_me_and_attach_scope_to_thread_and_guard_in_flight_reply()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _, dev_id, root_id) = seeded_thread_state()?;

    // `/me waves` sends `_waves_` to thread with DraftClearPolicy::Keep
    state.replace_thread_composer_text("/me waves");
    let fx = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(thread_text(&state), "");
    assert!(matches!(
        fx.as_slice(),
        [Effect::Post(PostEffect::SendThreadReply(p))]
            if p.channel_id == dev_id
                && p.root_post_id == root_id
                && p.message == "_waves_"
                && p.draft_policy == DraftClearPolicy::Keep
    ));

    // While in_flight_reply is set, another `/me` must not overwrite or duplicate-send
    state.replace_thread_composer_text("/me again");
    let blocked = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(blocked, Vec::new());

    // `/attach clipboard` targets the open thread's (channel_id, Some(root_post_id))
    state.replace_thread_composer_text("/attach clipboard");
    let clip_fx = reduce(&mut state, key(KeyCode::Enter));
    assert!(clip_fx.iter().any(|e| matches!(
        e,
        Effect::Media(MediaEffect::ReadClipboardImage(ClipboardTarget {
            channel_id,
            root_post_id: Some(rid),
            ..
        })) if *channel_id == dev_id && *rid == root_id
    )));

    // `/attach <path>` queues onto thread.session.pending_attachments, not main composer
    let tmp = std::env::temp_dir().join(format!("kerm_thread_attach_{}.txt", std::process::id()));
    std::fs::write(&tmp, b"hello thread")?;
    state.replace_thread_composer_text(&format!("/attach {}", tmp.display()));
    let _ = reduce(&mut state, key(KeyCode::Enter));
    std::fs::remove_file(&tmp)?;
    assert_eq!(state.pending_attachments, Vec::new());
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.session.pending_attachments.len()),
        Some(1)
    );
    Ok(())
}

#[test]
fn thread_schedule_includes_root_id_and_clears_thread_attachments_on_created()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _, dev_id, root_id) = seeded_thread_state()?;
    let attachment = PendingAttachment::from_bytes("note.png".to_owned(), vec![1, 2, 3, 4]);
    if let Some(thread) = state.thread.as_deref_mut() {
        thread.session.pending_attachments.push(attachment);
    }

    state.replace_thread_composer_text("/schedule +30m Follow up");
    let fx = reduce(&mut state, key(KeyCode::Enter));
    let created_params = fx.iter().find_map(|e| match e {
        Effect::Post(PostEffect::CreateScheduledPost(p)) => Some(p),
        _ => None,
    });
    let params = created_params.ok_or("expected CreateScheduledPost effect")?;
    assert_eq!(params.channel_id, dev_id);
    assert_eq!(params.root_id, Some(root_id));
    assert_eq!(params.message, "Follow up");
    assert_eq!(params.attachments.len(), 1);
    assert_eq!(params.source, Some(ScheduleSource::SlashCommand));

    let scheduled: ScheduledPost = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(9001),
        "channel_id": dev_id,
        "root_id": root_id,
        "user_id": state.me.as_ref().map(|m| m.id),
        "message": "Follow up",
        "file_ids": [Uuid::from_u128(9002)],
        "scheduled_at": params.scheduled_at,
        "create_at": 1_700_000_000_000_u64
    }))?;
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Scheduled(ScheduledAction::Created {
            generation,
            post: Box::new(scheduled),
            source: Some(ScheduleSource::SlashCommand),
        }),
    );
    assert_eq!(
        state
            .thread
            .as_deref()
            .map(|t| t.session.pending_attachments.len()),
        Some(0)
    );
    Ok(())
}

#[test]
fn thread_mute_unmute_and_meet_default_to_thread_channel_in_threads_view()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, gen_id, dev_id, _) = seeded_thread_state()?;
    state.main_view = MainView::Threads;
    assert_eq!(state.active_channel_id, Some(gen_id));

    // `/mute` with no args mutes `dev_id` (the open thread's channel), NOT `gen_id`
    state.replace_thread_composer_text("/mute");
    let mute_fx = reduce(&mut state, key(KeyCode::Enter));
    assert!(mute_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateChannelNotifyProps(p))
            if p.request.channel_id == dev_id
                && p.request.mark_unread == Some(ChannelMarkUnread::Mention)
    )));

    // `/unmute` with no args unmutes `dev_id`
    state.replace_thread_composer_text("/unmute");
    let unmute_fx = reduce(&mut state, key(KeyCode::Enter));
    assert!(unmute_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::UpdateChannelNotifyProps(p))
            if p.request.channel_id == dev_id
                && p.request.mark_unread == Some(ChannelMarkUnread::All)
    )));

    // `/meet` with no args targets `dev_id` with subject `#Dev`
    state.replace_thread_composer_text("/meet");
    let meet_fx = reduce(&mut state, key(KeyCode::Enter));
    assert!(meet_fx.iter().any(|e| matches!(
        e,
        Effect::Meet(MeetEffect::StartOrJoin { channel_id, subject, web_only: false, .. })
            if *channel_id == dev_id && subject.as_deref() == Some("#Dev")
    )));

    // `/meet cancel` targets `dev_id`
    state.replace_thread_composer_text("/meet cancel");
    let cancel_fx = reduce(&mut state, key(KeyCode::Enter));
    assert!(cancel_fx.iter().any(|e| matches!(
        e,
        Effect::Meet(MeetEffect::Cancel { channel_id, .. }) if *channel_id == dev_id
    )));
    Ok(())
}

#[test]
fn thread_server_command_dispatch_web_only_bare_slash_and_history_persistence()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _, dev_id, root_id) = seeded_thread_state()?;

    // Server command executes with thread channel_id and Some(root_post_id)
    state.replace_thread_composer_text("/shrug hello");
    let fx = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(thread_text(&state), "");
    assert!(matches!(
        fx.as_slice(),
        [Effect::Post(PostEffect::ExecuteCommand(ExecuteCommandParams {
            channel_id,
            root_id: Some(rid),
            command,
            command_name,
            ..
        }))] if *channel_id == dev_id
            && *rid == root_id
            && command == "/shrug hello"
            && command_name == "/shrug"
    ));

    // Web-only command rejected locally with error banner
    state.replace_thread_composer_text("/settings");
    let web_only_fx = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(web_only_fx, Vec::new());
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );

    // Bare `/` rejected locally as unknown command
    state.clear_banner();
    state.replace_thread_composer_text("/");
    let bare_fx = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(bare_fx, Vec::new());
    assert_eq!(
        state.banner.as_ref().map(|b| b.kind),
        Some(BannerKind::Error)
    );

    // Persistable command from thread composer saves command history
    state.replace_thread_composer_text("/theme tokyo");
    let theme_fx = reduce(&mut state, key(KeyCode::Enter));
    assert!(theme_fx.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::SaveCommandHistory(cmds))
            if cmds.iter().any(|c| c == "/theme tokyo")
    )));
    Ok(())
}
