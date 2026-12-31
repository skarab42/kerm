//! Unit tests for the dedicated Threads view (`All` / `Unread`), shortcuts, pagination, and realtime.

use kerm_chat_api::models::thread::{ThreadSummary, UserThreadsResponse};
use kerm_chat_core::loader::UnreadThreadsTotals;
use kerm_chat_rt::{EventScope, RealtimeEvent};
use kerm_tui::{
    KeymapPreset, ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::layout::Rect;
use uuid::Uuid;

use super::{
    Action, Effect, PostEffect, QueryEffect, SessionEffect, ThreadAction, WorkspaceAction,
    WorkspaceSnapshot, reduce,
};
use crate::state::{AppState, FocusPane, MainView, SidebarRow, THREADS_PAGE_SIZE, ThreadsFilter};

struct Seeded {
    state: AppState,
    ch_a: Uuid,
    ch_b: Uuid,
    user_id: Uuid,
}

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, Modifiers::NONE))
}

fn ctrl(ch: char) -> Action {
    Action::Key(KeyEvent::new(KeyCode::Char(ch), Modifiers::CONTROL))
}

fn make_summary(
    id_num: u128,
    channel_id: Uuid,
    user_id: Uuid,
    message: &str,
    unreads: (u64, u64),
) -> Result<ThreadSummary, serde_json::Error> {
    let id = Uuid::from_u128(id_num);
    serde_json::from_value(serde_json::json!({
        "id": id,
        "reply_count": 3,
        "last_reply_at": 1_700_000_050_000_u64 + u64::try_from(id_num).unwrap_or(0),
        "last_viewed_at": 1_700_000_000_000_u64,
        "unread_replies": unreads.0,
        "unread_mentions": unreads.1,
        "post": {
            "id": id,
            "channel_id": channel_id,
            "user_id": user_id,
            "message": message,
            "create_at": 1_700_000_000_000_u64
        }
    }))
}

fn seeded_state() -> Result<Seeded, Box<dyn std::error::Error>> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let (team_id, ch_a, ch_b) = (
        Uuid::from_u128(100),
        Uuid::from_u128(101),
        Uuid::from_u128(102),
    );
    let (user_id, me_id) = (Uuid::from_u128(201), Uuid::from_u128(200));
    let snapshot = build_test_snapshot((team_id, ch_a, ch_b), (user_id, me_id))?;
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation,
            snapshot: Box::new(snapshot),
        }),
    );
    Ok(Seeded {
        state,
        ch_a,
        ch_b,
        user_id,
    })
}

fn build_test_snapshot(
    (team_id, ch_a, ch_b): (Uuid, Uuid, Uuid),
    (user_id, me_id): (Uuid, Uuid),
) -> Result<WorkspaceSnapshot, serde_json::Error> {
    Ok(WorkspaceSnapshot {
        servers: vec![serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(1), "name": "acme", "display_name": "Acme", "team_id": team_id
        }))?],
        active_server_idx: 0,
        me: serde_json::from_value(serde_json::json!({
            "id": me_id, "user_id": 42, "username": "me", "first_name": "Me", "last_name": "User"
        }))?,
        channels: serde_json::from_value(serde_json::json!([
            {"id": ch_a, "team_id": team_id, "type": "O", "display_name": "General", "name": "general"},
            {"id": ch_b, "team_id": team_id, "type": "O", "display_name": "Dev", "name": "dev"}
        ]))?,
        members: Vec::new(),
        categories: Vec::new(),
        category_order: Vec::new(),
        users: vec![serde_json::from_value(serde_json::json!({
            "id": user_id, "username": "alice", "first_name": "Alice", "last_name": "Smith"
        }))?],
        statuses: std::collections::HashMap::new(),
        unread_threads_totals: UnreadThreadsTotals {
            unread_threads: 2,
            unread_mentions: 1,
        },
        drafts: Vec::new(),
        scheduled_posts: Vec::new(),
        flagged_post_ids: std::collections::HashSet::new(),
        custom_emojis: Vec::new(),
        server_commands: Vec::new(),
        reminder_custom_date: true,
        sidebar_categories_limit: None,
        show_unread_section: false,
        hidden_conversations: kerm_chat_core::sidebar::HiddenConversations::default(),
        collapse_previews: false,
        max_post_size: kerm_chat_core::DEFAULT_MAX_POST_SIZE,
        has_image_proxy: false,
        active_conferences: Vec::new(),
    })
}

fn open_threads_and_load(
    state: &mut AppState,
    threads: Vec<ThreadSummary>,
) -> Result<(), &'static str> {
    let fx = reduce(state, ctrl('t'));
    let request_id = fx
        .iter()
        .find_map(|e| match e {
            Effect::Query(QueryEffect::LoadThreadsList(p)) => Some(p.request_id),
            _ => None,
        })
        .ok_or("expected LoadThreadsList")?;
    let generation = state.workspace_generation;
    let _ = reduce(
        state,
        Action::Thread(ThreadAction::ListLoaded {
            generation,
            request_id,
            filter: ThreadsFilter::All,
            append: false,
            response: Box::new(UserThreadsResponse {
                total: u64::try_from(threads.len()).unwrap_or(0),
                total_unread_threads: 1,
                total_unread_mentions: 0,
                threads,
            }),
            users: Vec::new(),
        }),
    );
    Ok(())
}

#[test]
fn entry_points_open_threads_view_without_auto_opening_a_thread()
-> Result<(), Box<dyn std::error::Error>> {
    for preset in KeymapPreset::ALL {
        let Seeded { mut state, .. } = seeded_state()?;
        state.apply_keymap(*preset);
        assert!(matches!(
            state.sidebar_rows.first(),
            Some(SidebarRow::ThreadsView)
        ));
        assert_eq!(state.threads_view.inbox.unread_threads_count, 2);
        assert_eq!(state.threads_view.inbox.unread_threads_mentions, 1);

        let fx = reduce(&mut state, ctrl('t'));
        assert_eq!(state.main_view, MainView::Threads);
        assert_eq!(state.focus, FocusPane::ThreadsList);
        assert!(state.thread.is_none());
        assert!(fx.iter().any(|e| matches!(
            e,
            Effect::Query(QueryEffect::LoadThreadsList(p)) if p.filter == ThreadsFilter::All && p.before.is_none()
        )));
    }

    let Seeded { mut state, .. } = seeded_state()?;
    state.replace_composer_text("/threads unread");
    let fx = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.main_view, MainView::Threads);
    assert_eq!(state.threads_view.inbox.filter, ThreadsFilter::Unread);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadThreadsList(p)) if p.filter == ThreadsFilter::Unread
    )));

    state.main_view = MainView::Channel;
    state.focus = FocusPane::Composer;
    state.replace_composer_text("/threads bogus");
    let fx = reduce(&mut state, key(KeyCode::Enter));
    assert!(fx.iter().all(|e| !matches!(e, Effect::Query(_))));
    assert!(state.banner.is_some());
    Ok(())
}

#[test]
fn threads_list_navigation_filter_toggle_open_and_escape_flow()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded {
        mut state,
        ch_a,
        ch_b,
        user_id,
    } = seeded_state()?;
    let active_before = state.active_channel_id;
    let t1 = make_summary(501, ch_b, user_id, "thread in dev", (2, 0))?;
    let t2 = make_summary(502, ch_a, user_id, "thread in general", (0, 0))?;
    open_threads_and_load(&mut state, vec![t1.clone(), t2])?;
    assert_eq!(state.threads_view.inbox.threads.len(), 2);
    assert!(state.thread.is_none());

    let open_fx = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.main_view, MainView::Threads);
    assert_eq!(state.active_channel_id, active_before);
    assert_eq!(
        state.thread.as_deref().map(|t| t.session.root_post_id),
        Some(t1.id)
    );
    assert_eq!(state.focus, FocusPane::ThreadComposer);
    assert!(open_fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadPostThread(p)) if p.root_post_id == t1.id && p.channel_id == ch_b
    )));

    let _ = reduce(&mut state, key(KeyCode::Escape));
    assert!(state.thread.is_none());
    assert_eq!(state.main_view, MainView::Threads);
    assert_eq!(state.focus, FocusPane::ThreadsList);

    let tab_fx = reduce(&mut state, key(KeyCode::Right));
    assert_eq!(state.threads_view.inbox.filter, ThreadsFilter::Unread);
    assert!(tab_fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadThreadsList(p)) if p.filter == ThreadsFilter::Unread
    )));

    let _ = reduce(&mut state, key(KeyCode::Escape));
    assert_eq!(state.main_view, MainView::Channel);
    assert_eq!(state.focus, FocusPane::Composer);
    Ok(())
}

#[test]
fn threads_actions_toggle_read_mark_all_unfollow_and_open_in_channel()
-> Result<(), Box<dyn std::error::Error>> {
    let mut seeded = seeded_state()?;
    let (ch_a, ch_b, user_id) = (seeded.ch_a, seeded.ch_b, seeded.user_id);
    let state = &mut seeded.state;
    let _ = reduce(state, ctrl('t'));
    let t1 = make_summary(601, ch_b, user_id, "unread one", (2, 1))?;
    let t2 = make_summary(602, ch_a, user_id, "read two", (0, 0))?;
    state.threads_view.inbox.threads = vec![t1.clone(), t2.clone()];
    state.threads_view.inbox.load_phase = crate::state::ThreadsLoadPhase::Loaded;
    state.apply_unread_threads_totals(1, 1);

    let fx = reduce(state, key(KeyCode::Char('m')));
    assert!(
        fx.iter().any(
            |e| matches!(e, Effect::Post(PostEffect::MarkThreadRead(p)) if p.thread_id == t1.id)
        )
    );
    assert_eq!(state.threads_view.inbox.unread_threads_count, 0);
    assert_eq!(state.threads_view.inbox.unread_threads_mentions, 0);

    let fx = reduce(state, key(KeyCode::Char('m')));
    assert!(fx.iter().any(|e| matches!(e, Effect::Post(PostEffect::MarkThreadUnread(p)) if p.thread_id == t1.id && p.post_id == t1.post.id)));
    assert_eq!(state.threads_view.inbox.unread_threads_count, 1);

    let fx = reduce(state, key(KeyCode::Char('a')));
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::MarkAllThreadsRead { .. })))
    );
    assert_eq!(state.threads_view.inbox.unread_threads_count, 0);

    let _ = reduce(state, key(KeyCode::Enter));
    state.focus = FocusPane::ThreadsList;
    let fx = reduce(state, key(KeyCode::Char('f')));
    assert!(fx.iter().any(|e| matches!(e, Effect::Post(PostEffect::SetThreadFollowing(p)) if p.thread_id == t1.id && !p.following)));
    assert!(state.thread.is_none());
    assert_eq!(state.threads_view.inbox.threads.len(), 1);

    let fx = reduce(state, key(KeyCode::Char('o')));
    assert_eq!(
        (state.main_view, state.active_channel_id),
        (MainView::Channel, Some(ch_a))
    );
    assert_eq!(
        state.thread.as_deref().map(|t| t.session.root_post_id),
        Some(t2.id)
    );
    assert!(fx.iter().any(
        |e| matches!(e, Effect::Query(QueryEffect::LoadPostThread(p)) if p.root_post_id == t2.id)
    ));
    Ok(())
}

#[test]
fn pagination_triggers_before_cursor() -> Result<(), Box<dyn std::error::Error>> {
    let Seeded {
        mut state,
        ch_b,
        user_id,
        ..
    } = seeded_state()?;
    let page: Vec<ThreadSummary> = (0..usize::from(THREADS_PAGE_SIZE))
        .map(|i| make_summary(700 + i as u128, ch_b, user_id, "thread", (0, 0)))
        .collect::<Result<_, _>>()?;
    let last_id = page.last().map(|t| t.id).ok_or("last")?;
    open_threads_and_load(&mut state, page)?;
    assert!(state.threads_view.inbox.has_more);

    let more_fx = reduce(&mut state, key(KeyCode::End));
    assert!(more_fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadThreadsList(p)) if p.before == Some(last_id)
    )));
    Ok(())
}

#[test]
fn realtime_refreshes_threads_view_and_cross_channel_open_thread()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded {
        mut state,
        ch_a,
        ch_b,
        user_id,
    } = seeded_state()?;
    let t1 = make_summary(750, ch_b, user_id, "cross-channel thread", (0, 0))?;
    open_threads_and_load(&mut state, vec![t1.clone()])?;
    state.active_channel_id = Some(ch_a);
    let _ = reduce(&mut state, key(KeyCode::Enter));

    let generation = state.workspace_generation;
    let rt_fx = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Posts,
                channel: Some("private-channel".to_owned()),
                event_name: "posted".to_owned(),
                data: Some(serde_json::json!({ "channel_id": ch_b })),
            },
        },
    );
    assert!(rt_fx.iter().any(|e| matches!(e, Effect::Query(QueryEffect::LoadPostThread(p)) if p.root_post_id == t1.id && p.channel_id == ch_b)));
    assert!(
        rt_fx
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadThreadsList(_))))
    );

    state.clear_banner();
    let _ = reduce(
        &mut state,
        Action::Thread(ThreadAction::ReplyFailed {
            generation,
            channel_id: ch_b,
            root_post_id: t1.id,
            message: "boom".to_owned(),
        }),
    );
    assert!(state.banner.as_ref().is_some_and(|b| b.text == "boom"));
    Ok(())
}

#[test]
fn focus_cycling_mouse_tabs_and_window_title_badge_include_threads()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded { mut state, .. } = seeded_state()?;
    assert_eq!(super::notify::total_unread_badge_count(&state), 2);

    let _ = reduce(&mut state, ctrl('t'));
    assert_eq!(state.focus, FocusPane::ThreadsList);
    let _ = reduce(&mut state, key(KeyCode::Tab));
    assert_eq!(state.focus, FocusPane::Sidebar);
    let _ = reduce(&mut state, key(KeyCode::Tab));
    assert_eq!(state.focus, FocusPane::ThreadsList);

    let mut regions = state.layout.get();
    regions.threads_tab_unread = Rect::new(40, 0, 10, 1);
    state.layout.set(regions);
    let fx = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 42,
            row: 0,
            modifiers: Modifiers::NONE,
        }),
    );
    assert_eq!(state.threads_view.inbox.filter, ThreadsFilter::Unread);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadThreadsList(p)) if p.filter == ThreadsFilter::Unread
    )));

    let fx = reduce(&mut state, key(KeyCode::Char('a')));
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::SetWindowTitle(_))))
    );
    Ok(())
}

#[test]
fn open_thread_from_threads_view_preserves_webhook_props_on_fallback_root_post()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded {
        mut state,
        ch_a,
        user_id,
        ..
    } = seeded_state()?;
    let _ = reduce(&mut state, ctrl('t'));
    let summary: ThreadSummary = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(901),
        "reply_count": 1,
        "last_reply_at": 2_000,
        "unread_replies": 1,
        "post": {
            "id": Uuid::from_u128(901),
            "channel_id": ch_a,
            "user_id": user_id,
            "message": "",
            "create_at": 1_000,
            "props": { "attachments": [{ "title": "[FIRING:1] DiskFull" }] }
        }
    }))?;
    state.threads_view.inbox.threads = vec![summary];
    state.threads_view.selected_index = 0;
    let _ = reduce(&mut state, key(KeyCode::Enter));
    let root_summary = state
        .thread
        .as_deref()
        .and_then(|p| p.root_post())
        .and_then(kerm_chat_api::models::post::Post::attachment_summary);
    assert_eq!(root_summary.as_deref(), Some("[FIRING:1] DiskFull"));

    let fx = reduce(&mut state, key(KeyCode::Escape));
    assert_eq!(fx, Vec::new());
    Ok(())
}

#[test]
fn jump_to_post_from_threads_view_exits_to_channel_view() -> Result<(), Box<dyn std::error::Error>>
{
    let Seeded {
        mut state,
        ch_a,
        ch_b,
        user_id,
    } = seeded_state()?;
    let post_a: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(910), "channel_id": ch_a, "user_id": user_id,
        "message": "in active channel", "create_at": 1_000_u64
    }))?;
    state.active_channel_id = Some(ch_a);
    state.stream.buffer.posts = vec![post_a.clone()];

    // Same-channel fast path from MainView::Threads
    let _ = reduce(&mut state, ctrl('t'));
    assert_eq!(state.main_view, MainView::Threads);
    let _ = super::jump::jump_to_post(&mut state, ch_a, post_a.id, None);
    assert_eq!(state.main_view, MainView::Channel);
    assert_eq!(state.focus, FocusPane::Messages);
    assert_eq!(state.stream.selected_post_id, Some(post_a.id));

    // Cross-channel path from MainView::Threads
    let _ = reduce(&mut state, ctrl('t'));
    let fx = super::jump::jump_to_post(&mut state, ch_b, Uuid::from_u128(911), None);
    assert_eq!(state.main_view, MainView::Channel);
    assert_eq!(state.active_channel_id, Some(ch_b));
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == ch_b
    )));
    Ok(())
}

#[test]
fn thread_mutation_failed_surfaces_error_and_reconciles_state()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded { mut state, .. } = seeded_state()?;
    let _ = reduce(&mut state, ctrl('t'));
    let generation = state.workspace_generation;

    // Stale generation is ignored.
    let stale = reduce(
        &mut state,
        Action::Thread(ThreadAction::MutationFailed {
            generation: generation + 99,
            message: "stale".to_owned(),
        }),
    );
    assert_eq!(stale, Vec::new());
    assert!(state.banner.is_none());

    // Active generation surfaces banner + refreshes channels & threads list.
    let fx = reduce(
        &mut state,
        Action::Thread(ThreadAction::MutationFailed {
            generation,
            message: "server error".to_owned(),
        }),
    );
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text == "server error")
    );
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadThreadsList(_))))
    );
    Ok(())
}

#[test]
fn esc_on_threads_list_closes_open_thread_before_leaving_view()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded {
        mut state,
        ch_a,
        ch_b,
        user_id,
    } = seeded_state()?;
    state.active_channel_id = Some(ch_a);
    let t1 = make_summary(920, ch_b, user_id, "cross-channel", (1, 0))?;
    open_threads_and_load(&mut state, vec![t1])?;
    let _ = reduce(&mut state, key(KeyCode::Enter));
    assert!(state.thread.is_some());

    // Move focus back to ThreadsList while cross-channel thread remains open.
    state.focus = FocusPane::ThreadsList;
    let _ = reduce(&mut state, key(KeyCode::Escape));
    assert!(state.thread.is_none());
    assert_eq!(state.main_view, MainView::Threads);
    assert_eq!(state.focus, FocusPane::ThreadsList);

    // Second Esc leaves Threads view cleanly.
    let _ = reduce(&mut state, key(KeyCode::Escape));
    assert_eq!(state.main_view, MainView::Channel);
    assert_eq!(state.focus, FocusPane::Composer);
    assert!(state.thread.is_none());
    Ok(())
}

#[test]
fn stale_threads_list_loaded_does_not_overwrite_unread_totals()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded { mut state, .. } = seeded_state()?;
    let _ = reduce(&mut state, ctrl('t'));
    state.apply_unread_threads_totals(5, 2);
    let extra_user_id = Uuid::from_u128(999);
    let extra_user: kerm_chat_api::models::user::User =
        serde_json::from_value(serde_json::json!({ "id": extra_user_id, "username": "bob" }))?;

    let generation = state.workspace_generation;
    let stale_req = state.threads_view.inbox.request_id.wrapping_add(10);
    let fx = reduce(
        &mut state,
        Action::Thread(ThreadAction::ListLoaded {
            generation,
            request_id: stale_req,
            filter: ThreadsFilter::All,
            append: false,
            response: Box::new(UserThreadsResponse {
                total: 0,
                total_unread_threads: 0,
                total_unread_mentions: 0,
                threads: Vec::new(),
            }),
            users: vec![extra_user],
        }),
    );
    assert_eq!(fx, Vec::new());
    assert_eq!(state.threads_view.inbox.unread_threads_count, 5);
    assert_eq!(state.threads_view.inbox.unread_threads_mentions, 2);
    assert!(state.users.contains_key(&extra_user_id));
    Ok(())
}

#[test]
fn channel_switches_from_threads_list_reset_focus_to_composer()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded {
        mut state, ch_b, ..
    } = seeded_state()?;

    let _ = reduce(&mut state, ctrl('t'));
    assert_eq!(
        (state.main_view, state.focus),
        (MainView::Threads, FocusPane::ThreadsList)
    );
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Down, Modifiers::ALT)),
    );
    assert_eq!(
        (state.main_view, state.focus),
        (MainView::Channel, FocusPane::Composer)
    );

    let _ = reduce(&mut state, ctrl('t'));
    let mut regions = state.layout.get();
    regions.sidebar_list = Rect::new(0, 2, 24, 10);
    state.layout.set(regions);
    let ch_row = state
        .sidebar_rows
        .iter()
        .position(|r| matches!(r, SidebarRow::Channel(c) if c.channel.id == ch_b))
        .ok_or("channel row")?;
    let visual_row = crate::ui::sidebar_visual_index(&state.sidebar_rows, ch_row);
    let _ = reduce(
        &mut state,
        Action::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 4,
            row: 2 + u16::try_from(visual_row)?,
            modifiers: Modifiers::NONE,
        }),
    );
    assert_eq!(
        (state.main_view, state.focus, state.active_channel_id),
        (MainView::Channel, FocusPane::Composer, Some(ch_b))
    );
    Ok(())
}

#[test]
fn workspace_reload_from_threads_list_resets_view_and_focus()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded {
        mut state,
        ch_a,
        ch_b,
        user_id,
    } = seeded_state()?;
    let _ = reduce(&mut state, ctrl('t'));
    let snapshot = build_test_snapshot(
        (Uuid::from_u128(100), ch_a, ch_b),
        (user_id, Uuid::from_u128(200)),
    )?;
    let generation = state.workspace_generation;
    let fx = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::Loaded {
            generation,
            snapshot: Box::new(snapshot),
        }),
    );
    assert_eq!(
        (state.main_view, state.focus),
        (MainView::Channel, FocusPane::Composer)
    );
    assert!(state.active_channel_id.is_some());
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(_))))
    );
    Ok(())
}

#[test]
fn channel_read_receipt_deferred_in_threads_view_and_flushed_on_leave()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded {
        mut state,
        ch_a,
        user_id,
        ..
    } = seeded_state()?;
    state.active_channel_id = Some(ch_a);
    let post_id = Uuid::from_u128(930);
    let post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": post_id, "channel_id": ch_a, "user_id": user_id,
        "message": "new msg", "create_at": 5_000_u64
    }))?;
    let _ = reduce(&mut state, ctrl('t'));
    assert_eq!(state.main_view, MainView::Threads);

    let req_id = state.next_posts_request_id();
    let load_fx = reduce(
        &mut state,
        Action::Post(super::PostAction::ChannelLoaded {
            channel_id: ch_a,
            request_id: req_id,
            posts: kerm_chat_api::models::post::PostList {
                order: vec![post_id],
                posts: std::collections::BTreeMap::from([(post_id, post)]),
                next_post_id: None,
                prev_post_id: None,
                has_next: false,
                has_limitation: false,
            },
            users: Vec::new(),
            reset_scroll: true,
            is_around: false,
        }),
    );
    assert!(
        !load_fx
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::MarkChannelViewed { .. }))),
        "must not emit MarkChannelViewed while viewing MainView::Threads"
    );

    let leave_fx = reduce(&mut state, key(KeyCode::Escape));
    assert_eq!(state.main_view, MainView::Channel);
    assert!(leave_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::MarkChannelViewed { channel_id, post_id: pid, .. })
            if *channel_id == ch_a && *pid == post_id
    )));
    Ok(())
}

#[test]
fn same_channel_exit_from_threads_view_flushes_deferred_read_receipt()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded {
        mut state,
        ch_a,
        user_id,
        ..
    } = seeded_state()?;
    state.active_channel_id = Some(ch_a);
    let post_id = Uuid::from_u128(940);
    let post: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": post_id, "channel_id": ch_a, "user_id": user_id,
        "message": "root", "create_at": 6_000_u64
    }))?;
    state.stream.buffer.posts = vec![post];

    // Exit via `o` on same channel flushes deferred read receipt.
    let t1 = make_summary(940, ch_a, user_id, "root", (0, 0))?;
    open_threads_and_load(&mut state, vec![t1])?;
    let open_fx = reduce(&mut state, key(KeyCode::Char('o')));
    assert_eq!(state.main_view, MainView::Channel);
    assert!(open_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::MarkChannelViewed { channel_id, post_id: pid, .. })
            if *channel_id == ch_a && *pid == post_id
    )));

    // Exit via `jump_to_post` on same channel also flushes deferred read receipt.
    state.last_viewed_post.remove(&ch_a);
    let _ = reduce(&mut state, ctrl('t'));
    let jump_fx = super::jump::jump_to_post(&mut state, ch_a, post_id, None);
    assert_eq!(state.main_view, MainView::Channel);
    assert!(jump_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::MarkChannelViewed { channel_id, post_id: pid, .. })
            if *channel_id == ch_a && *pid == post_id
    )));
    Ok(())
}

fn make_thread_page(
    channel_id: Uuid,
    root_id: Uuid,
    request_id: u64,
    user_id: Uuid,
    reply_timestamps: &[(u128, u64)],
) -> Result<crate::state::LoadedThreadPage, serde_json::Error> {
    let root: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
        "id": root_id, "channel_id": channel_id, "user_id": user_id,
        "message": "root", "create_at": 1_000_u64
    }))?;
    let mut order = vec![root_id];
    let mut posts = std::collections::BTreeMap::from([(root_id, root)]);
    for &(id_num, ts) in reply_timestamps {
        let rid = Uuid::from_u128(id_num);
        let reply: kerm_chat_api::models::post::Post = serde_json::from_value(serde_json::json!({
            "id": rid, "channel_id": channel_id, "user_id": user_id,
            "root_id": root_id, "message": "reply", "create_at": ts
        }))?;
        order.push(rid);
        posts.insert(rid, reply);
    }
    Ok(crate::state::LoadedThreadPage {
        channel_id,
        root_post_id: root_id,
        request_id,
        is_older_page: false,
        posts: kerm_chat_api::models::post::PostList {
            order,
            posts,
            next_post_id: None,
            prev_post_id: None,
            has_next: false,
            has_limitation: false,
        },
        users: Vec::new(),
    })
}

fn open_and_load_single_thread(
    seeded: &mut Seeded,
    root_num: u128,
    reply: (u128, u64),
    unread: (u64, u64),
) -> Result<(Uuid, u64), Box<dyn std::error::Error>> {
    let summary = make_summary(root_num, seeded.ch_b, seeded.user_id, "root", unread)?;
    open_threads_and_load(&mut seeded.state, vec![summary])?;
    let _ = reduce(&mut seeded.state, key(KeyCode::Enter));
    let (root_id, req_id) = seeded
        .state
        .thread
        .as_ref()
        .map(|t| (t.session.root_post_id, t.session.request_id))
        .ok_or("open thread")?;
    let page = make_thread_page(seeded.ch_b, root_id, req_id, seeded.user_id, &[reply])?;
    let fx = reduce(
        &mut seeded.state,
        Action::Thread(ThreadAction::Loaded(Box::new(page))),
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::MarkThreadRead(p))
            if p.thread_id == root_id && p.timestamp_ms == reply.1
    )));
    Ok((root_id, req_id))
}

#[test]
fn thread_loaded_deduplicates_mark_thread_read_for_same_timestamp()
-> Result<(), Box<dyn std::error::Error>> {
    let mut seeded = seeded_state()?;
    let (root_id, req_id) = open_and_load_single_thread(&mut seeded, 950, (951, 2_000), (1, 0))?;
    let Seeded {
        mut state,
        ch_b,
        user_id,
        ..
    } = seeded;

    // Second load with the same ts = 2_000 does NOT re-emit MarkThreadRead.
    let page2 = make_thread_page(ch_b, root_id, req_id, user_id, &[(951, 2_000)])?;
    let fx2 = reduce(
        &mut state,
        Action::Thread(ThreadAction::Loaded(Box::new(page2))),
    );
    assert!(
        !fx2.iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::MarkThreadRead(_))))
    );

    // Load with a genuinely newer reply (ts = 3_000) DOES emit MarkThreadRead again.
    let page3 = make_thread_page(
        ch_b,
        root_id,
        req_id,
        user_id,
        &[(951, 2_000), (952, 3_000)],
    )?;
    let fx3 = reduce(
        &mut state,
        Action::Thread(ThreadAction::Loaded(Box::new(page3))),
    );
    assert!(fx3.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::MarkThreadRead(p))
            if p.thread_id == root_id && p.timestamp_ms == 3_000
    )));
    Ok(())
}

#[test]
fn thread_read_changed_realtime_does_not_reload_posts_or_flicker_loading()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded {
        mut state,
        ch_a,
        ch_b,
        user_id,
    } = seeded_state()?;
    state.active_channel_id = Some(ch_a);
    let summary = make_summary(960, ch_b, user_id, "root", (1, 0))?;
    open_threads_and_load(&mut state, vec![summary])?;
    assert!(state.threads_view.inbox.has_loaded());
    assert!(!state.threads_view.inbox.is_loading());

    // Open thread in Threads view so an open thread exists alongside active_channel_id.
    let _ = reduce(&mut state, key(KeyCode::Enter));
    assert!(state.thread.is_some());

    // Simulate Pusher `thread_read_changed` event (EventScope::Posts).
    let generation = state.workspace_generation;
    let fx = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: RealtimeEvent::Domain {
                scope: EventScope::Posts,
                channel: Some("private-user".to_owned()),
                event_name: "thread_read_changed".to_owned(),
                data: Some(serde_json::json!({})),
            },
        },
    );

    assert!(
        !fx.iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadPostThread(_)))),
        "thread_read_changed must not reload open thread posts"
    );
    assert!(
        !fx.iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadChannelPosts(_)))),
        "thread_read_changed must not reload active channel posts"
    );
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
    assert!(
        fx.iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadThreadsList(_))))
    );
    assert!(
        !state.threads_view.inbox.is_loading(),
        "silent background refresh must not flip loading=true after initial load"
    );
    Ok(())
}

#[test]
fn mark_open_thread_unread_clears_dedup_guard_so_reload_reemits_mark_read()
-> Result<(), Box<dyn std::error::Error>> {
    let mut seeded = seeded_state()?;
    let (root_id, req_id) = open_and_load_single_thread(&mut seeded, 970, (971, 2_000), (0, 0))?;
    let Seeded {
        mut state,
        ch_b,
        user_id,
        ..
    } = seeded;

    // Move focus to ThreadsList and press `m` to mark the open thread unread.
    state.focus = FocusPane::ThreadsList;
    let mark_fx = reduce(&mut state, key(KeyCode::Char('m')));
    assert!(mark_fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::MarkThreadUnread(p)) if p.thread_id == root_id
    )));
    assert_eq!(
        state
            .thread
            .as_ref()
            .and_then(|t| t.session.last_marked_read_at),
        None
    );

    // Reloading with the same ts = 2_000 now re-emits MarkThreadRead.
    let page2 = make_thread_page(ch_b, root_id, req_id, user_id, &[(971, 2_000)])?;
    let fx2 = reduce(
        &mut state,
        Action::Thread(ThreadAction::Loaded(Box::new(page2))),
    );
    assert!(fx2.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::MarkThreadRead(p))
            if p.thread_id == root_id && p.timestamp_ms == 2_000
    )));
    Ok(())
}

#[test]
fn threads_list_respects_common_nav_overrides_and_vim_gg_chord()
-> Result<(), Box<dyn std::error::Error>> {
    let Seeded {
        mut state,
        ch_a,
        ch_b,
        user_id,
    } = seeded_state()?;
    let t1 = make_summary(981, ch_a, user_id, "first thread", (0, 0))?;
    let t2 = make_summary(982, ch_b, user_id, "second thread", (0, 0))?;
    let t3 = make_summary(983, ch_a, user_id, "third thread", (0, 0))?;
    open_threads_and_load(&mut state, vec![t1, t2, t3])?;
    assert_eq!(state.focus, FocusPane::ThreadsList);
    assert_eq!(state.threads_view.selected_index, 0);

    // Custom [common.nav] move_down override
    let custom = kerm_tui::KeymapFile::parse_toml(
        r#"[common.nav]
move_down = "n"
"#,
    );
    state.reload_keymap(&custom);
    let _ = reduce(&mut state, key(KeyCode::Char('n')));
    assert_eq!(state.threads_view.selected_index, 1);

    // Vim preset `G` then `g g` chord in ThreadsList
    state.apply_keymap(KeymapPreset::Vim);
    let _ = reduce(&mut state, key(KeyCode::Char('G')));
    assert_eq!(state.threads_view.selected_index, 2);
    let _ = reduce(&mut state, key(KeyCode::Char('g')));
    assert_eq!(
        state.threads_view.selected_index, 2,
        "first `g` should wait for chord"
    );
    let _ = reduce(&mut state, key(KeyCode::Char('g')));
    assert_eq!(
        state.threads_view.selected_index, 0,
        "`g g` chord should jump to top"
    );
    Ok(())
}
