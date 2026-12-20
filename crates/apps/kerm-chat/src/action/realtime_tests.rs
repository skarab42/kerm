//! TEA reducer unit tests for Pusher v7 real-time event routing (user profiles, custom emojis,
//! and preference/bookmark resynchronization).

use kerm_chat_api::models::{
    channel::Channel,
    emoji::CustomEmoji,
    post::{Post, PostList},
    server::Server,
    user::{CurrentUser, CustomStatus, PresenceState, User},
};
use kerm_chat_rt::{
    EVENT_CUSTOM_STATUS_CHANGED, EVENT_EMOJI_ADDED, EVENT_PREFERENCE_CHANGED,
    EVENT_PREFERENCES_CHANGED, EVENT_PREFERENCES_DELETED, EVENT_STATUS_CHANGE, EVENT_USER_UPDATED,
    EventScope, RealtimeEvent,
};
use kerm_tui::ThemePreset;
use serde_json::json;
use uuid::Uuid;

use super::{Action, Effect, QueryEffect, SearchAction, WorkspaceAction, reduce};
use crate::state::{AppState, Overlay, SearchModalState, SearchTab};

fn seeded_state() -> Result<(AppState, Uuid, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Charm);
    let team_id = Uuid::from_u128(1);
    let me_id = Uuid::from_u128(10);
    let alice_id = Uuid::from_u128(11);
    let dm_name = format!("{me_id}__{alice_id}");
    let srv: Server = serde_json::from_value(json!({
        "id": team_id,
        "name": "acme",
        "display_name": "Acme",
        "team_id": team_id
    }))?;
    let me: CurrentUser = serde_json::from_value(json!({
        "id": me_id,
        "user_id": 10,
        "username": "me"
    }))?;
    let alice: User = serde_json::from_value(json!({
        "id": alice_id,
        "username": "alice",
        "nickname": "Alice Old"
    }))?;
    let ch_dm: Channel = serde_json::from_value(json!({
        "id": Uuid::from_u128(20),
        "team_id": team_id,
        "type": "D",
        "display_name": "",
        "name": dm_name
    }))?;
    state.servers = vec![srv];
    state.active_server_idx = 0;
    state.me = Some(me);
    state.users.insert(alice_id, alice);
    state.statuses.insert(me_id, PresenceState::Online);
    state.statuses.insert(alice_id, PresenceState::Online);
    state.channels = vec![ch_dm];
    state.active_channel_id = Some(Uuid::from_u128(20));
    state.rebuild_sidebar();
    Ok((state, team_id, me_id, alice_id))
}

fn dispatch_domain(
    state: &mut AppState,
    scope: EventScope,
    event_name: &str,
    data: Option<serde_json::Value>,
) -> Vec<Effect> {
    reduce(
        state,
        Action::Realtime {
            generation: state.workspace_generation,
            event: RealtimeEvent::Domain {
                scope,
                channel: Some("private-team.1".to_owned()),
                event_name: event_name.to_owned(),
                data,
            },
        },
    )
}

fn post_list_of(items: Vec<Post>) -> PostList {
    let order = items.iter().map(|p| p.id).collect();
    let posts = items.into_iter().map(|p| (p.id, p)).collect();
    PostList {
        order,
        posts,
        next_post_id: None,
        prev_post_id: None,
        has_next: false,
        has_limitation: false,
    }
}

fn single_post_list(post: Post) -> PostList {
    post_list_of(vec![post])
}

#[test]
fn status_change_and_custom_status_changed_route_to_distinct_refresh_effects()
-> Result<(), serde_json::Error> {
    let (mut state, _, me_id, alice_id) = seeded_state()?;

    let status_effects = dispatch_domain(&mut state, EventScope::Status, EVENT_STATUS_CHANGE, None);
    assert!(matches!(
        status_effects.as_slice(),
        [Effect::Query(QueryEffect::RefreshStatuses { .. })]
    ));

    let cs_unknown = dispatch_domain(
        &mut state,
        EventScope::Status,
        EVENT_CUSTOM_STATUS_CHANGED,
        None,
    );
    assert!(matches!(
        cs_unknown.as_slice(),
        [Effect::Query(QueryEffect::RefreshMe { .. })]
    ));

    let cs_me = dispatch_domain(
        &mut state,
        EventScope::Status,
        EVENT_CUSTOM_STATUS_CHANGED,
        Some(json!({ "user_id": me_id })),
    );
    assert!(matches!(
        cs_me.as_slice(),
        [Effect::Query(QueryEffect::RefreshMe { .. })]
    ));

    let cs_other = dispatch_domain(
        &mut state,
        EventScope::Status,
        EVENT_CUSTOM_STATUS_CHANGED,
        Some(json!({ "user_id": alice_id })),
    );
    assert!(matches!(
        cs_other.as_slice(),
        [Effect::Query(QueryEffect::RefreshUsers { user_ids, .. })] if user_ids == &[alice_id]
    ));
    Ok(())
}

#[test]
fn user_updated_for_me_emits_refresh_me_and_updates_profile_with_generation_fence()
-> Result<(), serde_json::Error> {
    let (mut state, _, me_id, _) = seeded_state()?;
    let me_updated = json!({ "user": json!({ "id": me_id, "username": "me" }).to_string() });
    let effects = dispatch_domain(
        &mut state,
        EventScope::Status,
        EVENT_USER_UPDATED,
        Some(me_updated),
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::Query(QueryEffect::RefreshMe { .. })]
    ));

    let refreshed_me: CurrentUser = serde_json::from_value(json!({
        "id": me_id,
        "user_id": 10,
        "username": "me",
        "nickname": "Me Updated",
        "props": { "customStatus": "{\"emoji\":\"rocket\",\"text\":\"Shipping\"}" }
    }))?;
    let gen_id = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::MeRefreshed {
            generation: gen_id.wrapping_add(99),
            me: Box::new(refreshed_me.clone()),
        }),
    );
    assert_eq!(state.my_custom_status, None);

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::MeRefreshed {
            generation: gen_id,
            me: Box::new(refreshed_me),
        }),
    );
    assert_eq!(
        state.me.as_ref().and_then(|m| m.nickname.as_deref()),
        Some("Me Updated")
    );
    assert_eq!(
        state.my_custom_status,
        Some(CustomStatus {
            emoji: "rocket".to_owned(),
            text: "Shipping".to_owned(),
        })
    );
    Ok(())
}

#[test]
fn user_updated_for_other_user_refreshes_users_and_sidebar_dm_label()
-> Result<(), serde_json::Error> {
    let (mut state, _, _, alice_id) = seeded_state()?;
    let effects = dispatch_domain(
        &mut state,
        EventScope::Status,
        EVENT_USER_UPDATED,
        Some(json!({ "user": { "id": alice_id } })),
    );
    assert!(matches!(
        effects.as_slice(),
        [Effect::Query(QueryEffect::RefreshUsers { user_ids, .. })] if user_ids == &[alice_id]
    ));

    let updated_alice: User = serde_json::from_value(json!({
        "id": alice_id,
        "username": "alice",
        "nickname": "Alice New"
    }))?;
    let gen_id = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::UsersRefreshed {
            generation: gen_id,
            users: vec![updated_alice],
        }),
    );
    assert_eq!(
        state
            .users
            .get(&alice_id)
            .and_then(|u| u.nickname.as_deref()),
        Some("Alice New")
    );
    assert_eq!(
        state.channel_entries.first().map(|e| e.label.as_str()),
        Some("Alice New")
    );
    Ok(())
}

#[test]
fn emoji_added_refreshes_custom_emojis_without_refreshing_channels() -> Result<(), serde_json::Error>
{
    let (mut state, ..) = seeded_state()?;
    let effects = dispatch_domain(&mut state, EventScope::Channels, EVENT_EMOJI_ADDED, None);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Query(QueryEffect::RefreshCustomEmojis { .. })]
    ));
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
    );

    let emoji: CustomEmoji = serde_json::from_value(json!({
        "id": Uuid::from_u128(500),
        "name": "partyparrot"
    }))?;
    let gen_id = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CustomEmojisRefreshed {
            generation: gen_id.wrapping_add(1),
            emojis: vec![emoji.clone()],
        }),
    );
    assert_eq!(state.custom_emojis.len(), 0);

    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::CustomEmojisRefreshed {
            generation: gen_id,
            emojis: vec![emoji],
        }),
    );
    assert_eq!(state.custom_emojis.len(), 1);
    assert_eq!(state.custom_emojis[0].name, "partyparrot");
    Ok(())
}

#[test]
fn preference_events_emit_channel_and_flagged_refreshes_without_clobbering_search_tab()
-> Result<(), serde_json::Error> {
    let (mut state, ..) = seeded_state()?;
    let mut modal = SearchModalState::open_search("deploy", &state.theme);
    let search_req_id = state.next_search_request_id();
    modal.request_id = search_req_id;
    modal.loading = true;
    state.open_overlay(Overlay::Search(Box::new(modal)));

    for event_name in [
        EVENT_PREFERENCE_CHANGED,
        EVENT_PREFERENCES_CHANGED,
        EVENT_PREFERENCES_DELETED,
    ] {
        let effects = dispatch_domain(&mut state, EventScope::Channels, event_name, None);
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::Query(QueryEffect::RefreshChannels { .. })))
        );
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::Query(QueryEffect::LoadFlaggedPosts(_))))
        );
        assert!(matches!(
            &state.overlay,
            Overlay::Search(m)
                if m.tab == SearchTab::Search && m.loading && m.request_id == search_req_id
        ));
    }
    Ok(())
}

#[test]
fn background_flagged_loaded_survives_search_edits_and_completes_both()
-> Result<(), serde_json::Error> {
    let (mut state, _, me_id, _) = seeded_state()?;
    let ch_id = Uuid::from_u128(20);
    let mut modal = SearchModalState::open_search("deploy", &state.theme);
    modal.request_id = state.next_search_request_id();
    modal.loading = true;
    state.open_overlay(Overlay::Search(Box::new(modal)));
    let _ = dispatch_domain(
        &mut state,
        EventScope::Channels,
        EVENT_PREFERENCE_CHANGED,
        None,
    );
    let (gen_id, flagged_req) = (state.workspace_generation, state.flagged_request_id);

    // Editing/submitting a new Search query bumps search_request_id, NOT flagged_request_id
    let newer_search_req = state.next_search_request_id();
    if let Overlay::Search(m) = &mut state.overlay {
        m.request_id = newer_search_req;
        m.loading = true;
    }

    let (saved_id, search_id) = (Uuid::from_u128(777), Uuid::from_u128(888));
    let saved = crate::test_helpers::test_post(saved_id, ch_id, me_id, "bookmarked");
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::FlaggedLoaded {
            generation: gen_id,
            request_id: flagged_req,
            posts: single_post_list(saved),
            users: Vec::new(),
            background: true,
        }),
    );
    assert!(state.flagged_post_ids.contains(&saved_id));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.loading && m.request_id == newer_search_req && m.saved_posts.len() == 1
    ));

    let found = crate::test_helpers::test_post(search_id, ch_id, me_id, "deploy ok");
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::SearchLoaded {
            generation: gen_id,
            request_id: newer_search_req,
            posts: single_post_list(found),
            users: Vec::new(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if !m.loading && m.results.len() == 1 && m.results[0].id == search_id
    ));
    Ok(())
}

#[test]
fn background_flagged_preserves_saved_selection_and_suppresses_error_banner()
-> Result<(), serde_json::Error> {
    let (mut state, _, me_id, _) = seeded_state()?;
    let ch_id = Uuid::from_u128(20);
    let mk = |id, body| crate::test_helpers::test_post(Uuid::from_u128(id), ch_id, me_id, body);
    let (p1, p2, p3) = (mk(701, "first"), mk(702, "second"), mk(703, "third"));

    let mut saved_modal = SearchModalState::open_saved(&state.theme);
    saved_modal.saved_posts = vec![p1.clone(), p2.clone(), p3];
    saved_modal.saved_loaded = true;
    saved_modal.selected = 2;
    state.open_overlay(Overlay::Search(Box::new(saved_modal)));

    let effects = dispatch_domain(
        &mut state,
        EventScope::Channels,
        EVENT_PREFERENCES_DELETED,
        None,
    );
    let bg_req = state.flagged_request_id;
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadFlaggedPosts(p)) if p.background && p.request_id == bg_req
    )));

    let gen_id = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::FlaggedLoaded {
            generation: gen_id,
            request_id: bg_req,
            posts: post_list_of(vec![p1, p2]),
            users: Vec::new(),
            background: true,
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.tab == SearchTab::Saved && m.selected == 1 && m.saved_posts.len() == 2
    ));

    if let Overlay::Search(m) = &mut state.overlay {
        m.loading = true;
    }
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::FlaggedFailed {
            generation: gen_id,
            request_id: bg_req,
            message: "transient error".to_owned(),
            background: true,
        }),
    );
    assert_eq!(state.banner, None);
    assert!(matches!(&state.overlay, Overlay::Search(m) if !m.loading));
    Ok(())
}

#[test]
fn background_flagged_started_on_search_tab_still_updates_after_switching_to_saved()
-> Result<(), serde_json::Error> {
    let (mut state, _, me_id, _) = seeded_state()?;
    let ch_id = Uuid::from_u128(20);
    let mk = |id, body| crate::test_helpers::test_post(Uuid::from_u128(id), ch_id, me_id, body);
    let (p1, p2) = (mk(801, "old saved"), mk(802, "new saved"));

    // Start on SearchTab::Search with saved_loaded == true and a higher search request_id
    let mut modal = SearchModalState::open_search("deploy", &state.theme);
    for _ in 0..4 {
        let _ = state.next_search_request_id();
    }
    modal.request_id = state.next_search_request_id();
    modal.saved_posts = vec![p1, p2.clone()];
    modal.saved_loaded = true;
    state.open_overlay(Overlay::Search(Box::new(modal)));

    // Realtime preference event dispatches background LoadFlaggedPosts with flagged_request_id = 1
    let _ = dispatch_domain(
        &mut state,
        EventScope::Channels,
        EVENT_PREFERENCE_CHANGED,
        None,
    );
    let bg_req = state.flagged_request_id;

    // User switches to Saved tab before FlaggedLoaded arrives (modal.request_id still != bg_req)
    if let Overlay::Search(m) = &mut state.overlay {
        m.tab = SearchTab::Saved;
        m.selected = 1;
    }

    let gen_id = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::FlaggedLoaded {
            generation: gen_id,
            request_id: bg_req,
            posts: single_post_list(p2.clone()),
            users: Vec::new(),
            background: true,
        }),
    );
    assert_eq!(
        state.flagged_post_ids.iter().copied().collect::<Vec<_>>(),
        vec![p2.id]
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.tab == SearchTab::Saved
                && m.saved_posts.len() == 1
                && m.saved_posts[0].id == p2.id
                && m.selected == 0
                && !m.loading
    ));
    Ok(())
}
