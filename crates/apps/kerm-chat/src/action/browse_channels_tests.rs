//! State and reducer tests for `/browse`, Public Channel Preview Mode, and Quick Switcher
//! unjoined public channel auto-join.

use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    post::Post,
    server::Server,
    user::CurrentUser,
};
use kerm_chat_core::channel_lifecycle::BrowseChannelFilter;
use kerm_tui::{
    ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseButton, MouseEvent, MouseEventKind},
};
use ratatui::layout::Rect;
use uuid::Uuid;

use super::{
    Action, ChannelLifecycleAction, Effect, PostEffect, QueryEffect, SessionEffect, ThreadAction,
    WorkspaceAction, reduce,
};
use crate::state::{
    AppState, FocusPane, LoadStatus, LoadedThreadPage, Overlay, QuickSwitcherState,
};

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, Modifiers::NONE))
}

fn ctrl(c: char) -> Action {
    Action::Key(KeyEvent::new(KeyCode::Char(c), Modifiers::CONTROL))
}

pub(crate) fn fixture_channel(
    id: u128,
    kind: ChannelType,
    name: &str,
    display_name: &str,
) -> Channel {
    let kind_str = match kind {
        ChannelType::Public => "O",
        ChannelType::Private => "P",
        ChannelType::Direct => "D",
        ChannelType::Group => "G",
    };
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(id),
        "team_id": Uuid::from_u128(1),
        "type": kind_str,
        "name": name,
        "display_name": display_name,
        "delete_at": 0,
    }))
    .unwrap_or_else(|e| unreachable!("{e}"))
}

pub(crate) fn seeded_browse_state() -> (AppState, Channel, Channel) {
    let mut state = AppState::new(ThemePreset::Kerm);
    state.load_status = LoadStatus::Ready;
    let team_id = Uuid::from_u128(1);
    let server: Server = serde_json::from_value(serde_json::json!({
        "id": team_id,
        "team_id": team_id,
        "name": "acme",
        "display_name": "Acme",
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));
    let me: CurrentUser = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(10),
        "user_id": 100,
        "username": "alice",
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));
    let general = fixture_channel(100, ChannelType::Public, "general", "General");
    let unjoined = fixture_channel(200, ChannelType::Public, "announcements", "Announcements");
    state.servers = vec![server];
    state.me = Some(me);
    state.channels = vec![general.clone()];
    state.active_channel_id = Some(general.id);
    state.rebuild_sidebar();
    (state, general, unjoined)
}

#[test]
fn browse_modal_fences_stale_results_hides_joined_and_enters_preview() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, unjoined) = seeded_browse_state();

    state.replace_composer_text("/browse");
    let open_effects = reduce(&mut state, key(KeyCode::Enter));
    let search_gen = open_effects
        .iter()
        .find_map(|e| match e {
            Effect::Query(QueryEffect::BrowseChannels(p)) => Some(p.search_gen),
            _ => None,
        })
        .unwrap_or(0);
    assert!(search_gen > 0);

    let generation = state.workspace_generation;
    let outdated = ChannelLifecycleAction::BrowseLoaded {
        generation,
        search_gen: search_gen + 99,
        channels: vec![general.clone()],
    };
    reduce(&mut state, Action::ChannelLifecycle(outdated));
    assert!(state.is_browse_channels_loading());

    let fresh = ChannelLifecycleAction::BrowseLoaded {
        generation,
        search_gen,
        channels: vec![general.clone(), unjoined.clone()],
    };
    reduce(&mut state, Action::ChannelLifecycle(fresh));
    assert!(!state.is_browse_channels_loading());

    reduce(&mut state, ctrl('h'));
    assert!(matches!(
        &state.overlay,
        Overlay::BrowseChannels(m) if m.hide_joined && state.browse_channels_rows(m).len() == 1
    ));

    let preview_effects = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    assert_eq!(state.active_channel_id, Some(unjoined.id));
    assert_eq!(state.preview_return_channel_id, Some(general.id));
    assert!(preview_effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == unjoined.id
    )));
    assert!(
        !preview_effects
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::WatchChannel { .. })))
    );
}

fn seeded_preview_state() -> (AppState, Channel, Channel) {
    let (mut state, general, unjoined) = seeded_browse_state();
    state.preview_channel = Some(unjoined.clone());
    state.preview_return_channel_id = Some(general.id);
    state.active_channel_id = Some(unjoined.id);
    (state, general, unjoined)
}

fn assert_join_and_complete(
    state: &mut AppState,
    join_effects: &[Effect],
    channel: &Channel,
) -> Vec<Effect> {
    assert!(matches!(
        join_effects,
        [Effect::Session(SessionEffect::JoinChannel { channel: ch, open_after_join: true, .. })]
            if ch.id == channel.id
    ));
    let joined = ChannelLifecycleAction::Joined {
        generation: state.workspace_generation,
        channel: Box::new(channel.clone()),
        open_after_join: true,
    };
    reduce(state, Action::ChannelLifecycle(joined))
}

#[test]
fn preview_mode_guards_mutations_and_join_succeeds() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _general, unjoined) = seeded_preview_state();
    let post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(500), "channel_id": unjoined.id,
        "user_id": Uuid::from_u128(10), "message": "Welcome!", "create_at": 1_000,
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));
    state.stream.selected_post_id = Some(post.id);
    state.stream.buffer.posts.push(post);

    state.focus = FocusPane::Composer;
    assert_eq!(reduce(&mut state, key(KeyCode::Char('h'))).len(), 0);
    assert_eq!(state.composer.lines().join(""), "");
    assert!(state.banner.is_some());

    state.focus = FocusPane::Messages;
    for ch in ['r', 'P', 'm', 'U', 'e', 'd', 'b'] {
        state.clear_banner();
        assert_eq!(reduce(&mut state, key(KeyCode::Char(ch))).len(), 0);
        assert_eq!(state.overlay, Overlay::None);
        assert!(state.banner.is_some());
    }

    state.focus = FocusPane::Composer;
    let join_effects = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.joining_channel_id, Some(unjoined.id));
    let joined_effects = assert_join_and_complete(&mut state, &join_effects, &unjoined);
    assert!(!state.is_previewing_channel());
    assert_eq!(state.joining_channel_id, None);
    assert_eq!(state.focus, FocusPane::Composer);
    assert!(
        joined_effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );
}

#[test]
fn preview_escape_restores_previous_joined_channel() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, _unjoined) = seeded_preview_state();
    state.focus = FocusPane::Composer;

    let effects = reduce(&mut state, key(KeyCode::Escape));
    assert!(!state.is_previewing_channel());
    assert_eq!(state.active_channel_id, Some(general.id));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == general.id
    )));
}

#[test]
fn quick_switcher_join_loads_posts_and_watches_channel() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _general, unjoined) = seeded_browse_state();

    state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState {
        query: "ann".to_owned(),
        unjoined_channels: vec![unjoined.clone()],
        ..QuickSwitcherState::default()
    }));

    let effects = reduce(&mut state, key(KeyCode::Enter));
    assert_eq!(state.overlay, Overlay::None);
    let after_join = assert_join_and_complete(&mut state, &effects, &unjoined);
    assert_eq!(state.active_channel_id, Some(unjoined.id));
    assert!(state.has_channel_entry(unjoined.id));
    assert!(after_join.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == unjoined.id
    )));
    assert!(after_join.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::WatchChannel { channel_id, .. })
            if *channel_id == unjoined.id
    )));
}

fn channels_refreshed_action(generation: u64, channels: Vec<Channel>) -> Action {
    Action::Workspace(WorkspaceAction::ChannelsRefreshed {
        generation,
        snapshot: Box::new(kerm_chat_core::loader::ChannelsRefreshSnapshot {
            channels,
            members: Vec::new(),
            categories: Vec::new(),
            category_order: Vec::new(),
            unread_threads_totals: kerm_chat_core::loader::UnreadThreadsTotals::default(),
            users: Vec::new(),
            statuses: std::collections::HashMap::new(),
        }),
    })
}

#[test]
fn background_channels_refresh_preserves_active_preview_mode() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, unjoined) = seeded_preview_state();
    let generation = state.workspace_generation;

    reduce(
        &mut state,
        channels_refreshed_action(generation, vec![general]),
    );
    assert!(state.is_previewing_channel());
    assert_eq!(state.active_channel_id, Some(unjoined.id));
}

#[test]
fn preview_mode_blocks_thread_mutations_read_receipts_paste_and_drafts() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _general, unjoined) = seeded_preview_state();
    let root: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(600), "channel_id": unjoined.id,
        "user_id": Uuid::from_u128(10), "message": "Root", "create_at": 2_000,
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));
    let request_id = state.open_thread(unjoined.id, root.clone());

    let loaded = ThreadAction::Loaded(Box::new(LoadedThreadPage {
        channel_id: unjoined.id,
        root_post_id: root.id,
        request_id,
        posts: kerm_chat_api::models::post::PostList {
            order: vec![root.id],
            posts: std::collections::BTreeMap::from([(root.id, root)]),
            next_post_id: None,
            prev_post_id: None,
            has_next: false,
            has_limitation: false,
        },
        users: Vec::new(),
        is_older_page: false,
    }));
    let load_effects = reduce(&mut state, Action::Thread(loaded));
    assert!(
        !load_effects
            .iter()
            .any(|e| matches!(e, Effect::Post(PostEffect::MarkThreadRead(_))))
    );

    state.focus = FocusPane::ThreadMessages;
    assert_eq!(reduce(&mut state, key(KeyCode::Char('r'))).len(), 0);
    assert_eq!(state.overlay, Overlay::None);

    state.focus = FocusPane::ThreadComposer;
    assert_eq!(
        reduce(&mut state, Action::Paste("reply text".to_owned())).len(),
        0
    );
    state.focus = FocusPane::Messages;
    assert_eq!(
        reduce(&mut state, Action::Paste("/tmp/photo.png".to_owned())).len(),
        0
    );
    assert_eq!(state.pending_attachments.len(), 0);
    assert_eq!(super::drafts::flush_active_drafts(&mut state).len(), 0);
}

#[test]
fn dismissing_switcher_and_browse_cancels_inflight_searches() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _general, _unjoined) = seeded_browse_state();

    reduce(&mut state, ctrl('k'));
    let esc_effects = reduce(&mut state, key(KeyCode::Escape));
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        &esc_effects[..],
        [Effect::Query(QueryEffect::CancelSwitcherChannelSearch)]
    ));

    state.replace_composer_text("/browse");
    reduce(&mut state, key(KeyCode::Enter));
    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(10, 5, 50, 12);
    state.layout.set(regions);
    let outside_click = Action::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 0,
        row: 0,
        modifiers: Modifiers::NONE,
    });
    let click_effects = reduce(&mut state, outside_click);
    assert_eq!(state.overlay, Overlay::None);
    assert!(matches!(
        &click_effects[..],
        [Effect::Query(QueryEffect::CancelBrowseChannels)]
    ));
}

#[test]
fn jump_to_post_in_preview_preserves_preview_and_exits_when_jumping_to_joined() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, unjoined) = seeded_preview_state();

    // Jumping to an unbuffered post inside the previewed channel skips WatchChannel.
    let target_in_preview = Uuid::from_u128(701);
    let in_preview_effects =
        super::jump::jump_to_post(&mut state, unjoined.id, target_in_preview, None);
    assert!(state.is_previewing_channel());
    assert!(state.suppress_channel_read_receipt);
    assert!(
        !in_preview_effects
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::WatchChannel { .. })))
    );

    // Jumping to a joined channel clears preview mode and watches the joined channel.
    let target_in_joined = Uuid::from_u128(702);
    let to_joined_effects =
        super::jump::jump_to_post(&mut state, general.id, target_in_joined, None);
    assert!(!state.is_previewing_channel());
    assert_eq!(state.preview_return_channel_id, None);
    assert_eq!(state.active_channel_id, Some(general.id));
    assert!(to_joined_effects.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::WatchChannel { channel_id, .. }) if *channel_id == general.id
    )));
}

#[test]
fn pinned_modal_in_preview_preserves_label_and_blocks_unpin() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _general, unjoined) = seeded_preview_state();
    let pinned_post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(801), "channel_id": unjoined.id,
        "user_id": Uuid::from_u128(10), "message": "Pinned info", "create_at": 3_000,
        "is_pinned": true,
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));

    super::pinned_modal::open_pinned_modal(&mut state, None);
    if let Overlay::PinnedPosts(modal) = &mut state.overlay {
        assert_eq!(modal.channel_label, "#Announcements");
        modal.loading = false;
        modal.posts = vec![pinned_post];
    } else {
        assert!(matches!(state.overlay, Overlay::PinnedPosts(_)));
    }

    for ch in ['d', 'P'] {
        state.clear_banner();
        assert_eq!(reduce(&mut state, key(KeyCode::Char(ch))).len(), 0);
        assert!(state.banner.is_some());
    }
}

#[test]
fn open_thread_in_preview_focuses_thread_messages_and_enter_in_composer_joins() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _general, unjoined) = seeded_preview_state();
    let root: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(901), "channel_id": unjoined.id,
        "user_id": Uuid::from_u128(10), "message": "Thread root", "create_at": 4_000,
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));

    state.open_thread(unjoined.id, root);
    assert_eq!(state.focus, FocusPane::ThreadMessages);

    state.focus = FocusPane::ThreadComposer;
    let effects = reduce(&mut state, key(KeyCode::Enter));
    assert!(matches!(
        &effects[..],
        [Effect::Session(SessionEffect::JoinChannel { channel, open_after_join: true, .. })]
            if channel.id == unjoined.id
    ));
}

#[test]
fn reconnect_in_preview_mode_skips_watch_channel() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _general, _unjoined) = seeded_preview_state();
    let generation = state.workspace_generation;
    let effects = reduce(
        &mut state,
        Action::Realtime {
            generation,
            event: kerm_chat_rt::RealtimeEvent::Lagged { dropped: 1 },
        },
    );
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Session(SessionEffect::WatchChannel { .. })))
    );
}

#[test]
fn browse_error_clears_stale_channels_and_blocks_confirm() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, unjoined) = seeded_browse_state();
    let search_gen = state.next_browse_channels_gen();
    state.open_overlay(Overlay::BrowseChannels(Box::new(
        crate::state::BrowseChannelsModalState {
            channels: vec![general, unjoined],
            selected: 1,
            loading: true,
            search_gen,
            ..crate::state::BrowseChannelsModalState::default()
        },
    )));
    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::BrowseFailed {
            generation,
            search_gen,
            message: "Server timeout".to_owned(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::BrowseChannels(m)
            if m.channels.is_empty() && m.selected == 0 && m.error.as_deref() == Some("Server timeout")
    ));
    assert_eq!(reduce(&mut state, key(KeyCode::Down)).len(), 0);
    assert_eq!(reduce(&mut state, key(KeyCode::Enter)).len(), 0);
    assert!(matches!(state.overlay, Overlay::BrowseChannels(_)));
}

#[test]
fn switcher_channels_loaded_clamps_selection_when_list_shrinks() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _general, unjoined_a) = seeded_browse_state();
    let unjoined_b = fixture_channel(201, ChannelType::Public, "beta", "Beta");
    let search_gen = state.next_switcher_channels_gen();
    state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState {
        query: String::new(),
        selected: 2,
        unjoined_channels: vec![unjoined_a, unjoined_b],
        loading_unjoined: true,
        search_gen,
    }));
    let generation = state.workspace_generation;
    reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::SwitcherChannelsLoaded {
            generation,
            search_gen,
            channels: Vec::new(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::QuickSwitcher(sw) if sw.selected == 0 && !sw.loading_unjoined
    ));
}

#[test]
fn joined_thread_from_threads_view_is_not_preview_locked() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, _unjoined) = seeded_preview_state();
    state.main_view = crate::state::MainView::Threads;
    let root: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(960), "channel_id": general.id,
        "user_id": Uuid::from_u128(10), "message": "Joined root", "create_at": 6_000,
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));

    state.open_thread(general.id, root);
    assert!(state.is_previewing_channel());
    assert!(!state.is_thread_previewing());
    assert!(!state.is_composer_read_only(true));
    assert_eq!(state.focus, FocusPane::ThreadComposer);

    reduce(&mut state, key(KeyCode::Char('h')));
    assert_eq!(
        state.thread.as_deref().map(|t| t.composer.lines().join("")),
        Some("h".to_owned())
    );
}

#[test]
fn channels_refreshed_promotes_out_of_preview_when_channel_joined_elsewhere() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, unjoined) = seeded_preview_state();
    state.joining_channel_id = Some(unjoined.id);
    let generation = state.workspace_generation;

    let effects = reduce(
        &mut state,
        channels_refreshed_action(generation, vec![general, unjoined.clone()]),
    );
    assert!(!state.is_previewing_channel());
    assert_eq!(state.preview_return_channel_id, None);
    assert_eq!(state.joining_channel_id, None);
    assert!(!state.suppress_channel_read_receipt);
    assert_eq!(state.active_channel_id, Some(unjoined.id));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Session(SessionEffect::WatchChannel { channel_id, .. })
            if *channel_id == unjoined.id
    )));
}

#[test]
fn enter_preview_clears_composer_and_does_not_leak_draft_to_previewed_channel() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, unjoined) = seeded_browse_state();
    state.replace_composer_text("general draft");

    super::channel_preview::enter_channel_preview(&mut state, unjoined.clone());
    assert_eq!(state.composer.lines().join(""), "");

    let esc_effects = reduce(&mut state, key(KeyCode::Escape));
    assert_eq!(state.active_channel_id, Some(general.id));
    assert_eq!(state.composer.lines().join(""), "general draft");
    assert!(!esc_effects.iter().any(
        |e| matches!(e, Effect::Post(PostEffect::UpsertDraft(p)) if p.channel_id == unjoined.id)
    ));

    super::channel_preview::enter_channel_preview(&mut state, unjoined.clone());
    assert_eq!(state.composer.lines().join(""), "");
    let generation = state.workspace_generation;
    let join_effects = reduce(
        &mut state,
        Action::ChannelLifecycle(ChannelLifecycleAction::Joined {
            generation,
            channel: Box::new(unjoined.clone()),
            open_after_join: true,
        }),
    );
    assert_eq!(state.composer.lines().join(""), "");
    assert!(!join_effects.iter().any(
        |e| matches!(e, Effect::Post(PostEffect::UpsertDraft(p)) if p.channel_id == unjoined.id)
    ));
}

#[test]
fn pinned_modal_for_joined_channel_allows_unpin_while_previewing_another() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, general, _unjoined) = seeded_preview_state();
    let pinned_post: Post = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(812), "channel_id": general.id,
        "user_id": Uuid::from_u128(10), "message": "Joined pinned", "create_at": 3_100,
        "is_pinned": true,
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));

    super::pinned_modal::open_pinned_modal(&mut state, Some(general.id));
    if let Overlay::PinnedPosts(modal) = &mut state.overlay {
        modal.loading = false;
        modal.posts = vec![pinned_post.clone()];
    }
    let effects = reduce(&mut state, key(KeyCode::Char('d')));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SetPostPinned(p)) if p.post_id == pinned_post.id && !p.pinned
    )));
}

#[test]
fn browse_channels_filter_cycles_with_tab() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _general, _unjoined) = seeded_browse_state();
    state.replace_composer_text("/browse");
    reduce(&mut state, key(KeyCode::Enter));

    let effects = reduce(&mut state, key(KeyCode::Tab));
    assert!(matches!(
        &state.overlay,
        Overlay::BrowseChannels(m) if m.filter == BrowseChannelFilter::Public && m.loading
    ));
    assert!(matches!(
        &effects[..],
        [Effect::Query(QueryEffect::BrowseChannels(p))]
            if p.filter == BrowseChannelFilter::Public && !p.debounced
    ));
}

#[test]
fn browse_channels_ctrl_u_clears_non_empty_query_in_vim_preset() {
    let _locale = crate::i18n::TestLocaleGuard::set("en");
    let (mut state, _general, _unjoined) = seeded_browse_state();
    state.apply_keymap(kerm_tui::KeymapPreset::Vim);
    state.replace_composer_text("/browse");
    reduce(&mut state, key(KeyCode::Enter));
    if let Overlay::BrowseChannels(m) = &mut state.overlay {
        m.loading = false;
        m.query = "eng".to_owned();
    }

    let effects = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('u'), Modifiers::CONTROL)),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::BrowseChannels(m) if m.query.is_empty()
    ));
    assert!(matches!(
        &effects[..],
        [Effect::Query(QueryEffect::BrowseChannels(p))] if p.query.is_empty()
    ));
}
