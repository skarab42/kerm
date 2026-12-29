//! Unit tests for global workspace search, saved/flagged posts, and bookmark toggling.

use std::collections::BTreeMap;

use kerm_chat_api::{
    PostPageCursor, PostSearchResults,
    models::{
        channel::{Channel, ChannelType},
        post::{Post, PostList},
        server::Server,
        user::{CurrentUser, User},
    },
};
use kerm_tui::{
    ThemePreset,
    event::{KeyCode, KeyEvent, Modifiers, MouseEvent, MouseEventKind},
};
use uuid::Uuid;

use super::{Action, Effect, PostEffect, QueryEffect, SearchAction, reduce};
use crate::state::{AppState, FocusPane, LoadStatus, Overlay, SearchTab};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

fn ctrl(ch: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(ch), Modifiers::CONTROL)
}

fn backtab() -> KeyEvent {
    KeyEvent::new(KeyCode::BackTab, Modifiers::SHIFT)
}

fn make_post(id: u128, channel_id: Uuid, user_id: Uuid, message: &str) -> Post {
    crate::test_helpers::test_post(Uuid::from_u128(id), channel_id, user_id, message)
}

fn post_list(posts: Vec<Post>, has_limitation: bool) -> PostList {
    let order = posts.iter().map(|p| p.id).collect();
    let map = posts.into_iter().map(|p| (p.id, p)).collect();
    PostList {
        order,
        posts: map,
        next_post_id: None,
        prev_post_id: None,
        has_next: false,
        has_limitation,
    }
}

fn search_results(
    posts: Vec<Post>,
    has_next: bool,
    has_limitation: bool,
    matches: BTreeMap<Uuid, Vec<String>>,
) -> PostSearchResults {
    let order = posts.iter().map(|p| p.id).collect();
    let map = posts.into_iter().map(|p| (p.id, p)).collect();
    PostSearchResults {
        order,
        posts: map,
        next_post_id: None,
        prev_post_id: None,
        has_next,
        has_limitation,
        matches,
    }
}

fn seeded_state() -> Result<(AppState, Uuid, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Kerm);
    let server: Server = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(1),
        "name": "acme",
        "display_name": "Acme",
        "team_id": Uuid::from_u128(2)
    }))?;
    let me: CurrentUser = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(10),
        "user_id": 42,
        "username": "me",
        "email": "me@acme.test"
    }))?;
    let alice: User = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(11),
        "username": "alice",
        "nickname": "Alice Ops"
    }))?;
    let ch_gen = Uuid::from_u128(20);
    let ch_ops = Uuid::from_u128(21);
    let channels: Vec<Channel> = serde_json::from_value(serde_json::json!([
        {"id": ch_gen, "team_id": Uuid::from_u128(2), "type": "O", "display_name": "General", "name": "general"},
        {"id": ch_ops, "team_id": Uuid::from_u128(2), "type": "O", "display_name": "Ops Alerts", "name": "ops-alerts"}
    ]))?;
    state.servers = vec![server];
    state.me = Some(me);
    state.users.insert(alice.id, alice);
    state.channels = channels;
    state.active_channel_id = Some(ch_gen);
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    assert_eq!(state.channels[0].kind, ChannelType::Public);
    Ok((state, ch_gen, ch_ops, Uuid::from_u128(11)))
}

fn submit_command(state: &mut AppState, cmd: &str) -> Vec<Effect> {
    state.focus = FocusPane::Composer;
    state.clear_composer();
    state.composer.insert_str(cmd);
    reduce(state, Action::Key(key(KeyCode::Enter)))
}

#[test]
fn ctrl_f_and_slash_search_and_saved_open_modal_and_emit_queries()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_state()?;

    let effects = reduce(&mut state, Action::Key(ctrl('f')));
    assert_eq!(effects, Vec::new());
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.tab == SearchTab::Search && !m.loading
    ));
    assert!(!state.needs_tick());

    // Esc closes overlay
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Escape)));
    assert_eq!(state.overlay, Overlay::None);

    // /search deploy submits immediately and activates spinner tick
    let effects = submit_command(&mut state, "/search deploy");
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::SearchPosts(p)) if p.terms == "deploy"
    )));
    assert!(state.needs_tick());

    // /flagged alias opens Saved tab and loads flagged posts
    state.dismiss_overlay();
    let effects = submit_command(&mut state, "/flagged");
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadFlaggedPosts(_))))
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.tab == SearchTab::Saved && m.loading
    ));
    Ok(())
}

#[test]
fn search_submit_vs_jump_on_enter_and_stale_response_fencing()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _ch_gen, ch_ops, alice_id) = seeded_state()?;
    let _ = reduce(&mut state, Action::Key(ctrl('f')));
    for ch in "deploy".chars() {
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(ch))));
    }

    // First Enter submits server search
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let req_id = match effects.first() {
        Some(Effect::Query(QueryEffect::SearchPosts(p))) => p.request_id,
        other => return Err(format!("expected SearchPosts, got {other:?}").into()),
    };

    // Stale request_id is ignored
    let p1 = make_post(100, ch_ops, alice_id, "deploy v2 ready");
    dispatch_search_loaded(&mut state, req_id.wrapping_add(99), vec![p1.clone()], false);
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.loading && m.results.is_empty()));

    // Matching response populates results and stops spinner
    dispatch_search_loaded(&mut state, req_id, vec![p1.clone()], true);
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if !m.loading && m.results.len() == 1 && m.limitations.search
    ));

    // Second Enter with unchanged query jumps to selected result
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(state.overlay, Overlay::None);
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p))
            if p.channel_id == ch_ops && p.cursor == PostPageCursor::Around(p1.id)
    )));
    Ok(())
}

#[test]
fn saved_tab_fuzzy_filters_and_ctrl_d_unsaves_without_hijacking_letter_d()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, ch_ops, alice_id) = seeded_state()?;
    let _ = reduce(&mut state, Action::Key(ctrl('f')));

    // Shift+Tab switches from Search to Saved and triggers LoadFlaggedPosts once
    let effects = reduce(&mut state, Action::Key(backtab()));
    let req_id = match effects.first() {
        Some(Effect::Query(QueryEffect::LoadFlaggedPosts(p))) => p.request_id,
        other => return Err(format!("expected LoadFlaggedPosts, got {other:?}").into()),
    };

    let generation = state.workspace_generation;
    let p1 = make_post(201, ch_gen, alice_id, "deploy checklist");
    let p2 = make_post(202, ch_ops, alice_id, "incident postmortem");
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::FlaggedLoaded {
            generation,
            request_id: req_id,
            posts: post_list(vec![p1.clone(), p2.clone()], false),
            users: Vec::new(),
            background: false,
        }),
    );
    assert!(state.flagged_post_ids.contains(&p1.id));
    assert!(state.flagged_post_ids.contains(&p2.id));

    // Typing 'd' filters saved posts instead of unsaving
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('d'))));
    assert_eq!(effects, Vec::new());
    assert!(state.flagged_post_ids.contains(&p1.id));

    // Multi-term fuzzy filter matching channel + body
    for ch in "eploy".chars() {
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(ch))));
    }
    if let Overlay::Search(modal) = &state.overlay {
        let filtered = state.filtered_saved_posts(modal);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, p1.id);
    } else {
        return Err("expected Search overlay".into());
    }

    // Ctrl+D unsaves the filtered selected post
    let effects = reduce(&mut state, Action::Key(ctrl('d')));
    assert!(!state.flagged_post_ids.contains(&p1.id));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SetPostFlagged(p)) if p.post_id == p1.id && !p.flagged
    )));

    // Switch away to Search and back to Saved does not re-fetch once saved_loaded == true
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    let effects = reduce(&mut state, Action::Key(backtab()));
    assert_eq!(effects, Vec::new());
    Ok(())
}

#[test]
fn bookmark_key_toggles_and_rolls_back_on_error_and_guards_unavailable_channel()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, _ch_ops, alice_id) = seeded_state()?;
    let post = make_post(301, ch_gen, alice_id, "important note");
    state.stream.buffer.posts.push(post.clone());
    state.stream.selected_post_id = Some(post.id);
    state.focus = FocusPane::Messages;

    // Press 'b' to flag
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Char('b'))));
    assert!(state.flagged_post_ids.contains(&post.id));
    let Some(Effect::Post(PostEffect::SetPostFlagged(p))) = effects.first() else {
        return Err(format!("expected SetPostFlagged, got {effects:?}").into());
    };
    assert_eq!(p.post_id, post.id);
    assert!(p.flagged);
    let flag_req_id = p.request_id;

    // Failure rolls back optimistic flag and sets error banner
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::SetFlaggedFailed(
            generation,
            flag_req_id,
            post.id,
            "boom".to_owned(),
        )),
    );
    assert!(!state.flagged_post_ids.contains(&post.id));
    assert!(state.banner.is_some());

    // Unavailable channel guard when jumping from search modal
    let unknown_ch = Uuid::from_u128(999);
    let inaccessible = make_post(302, unknown_ch, alice_id, "secret post");
    let _ = submit_command(&mut state, "/search secret");
    let req_id = match &state.overlay {
        Overlay::Search(m) => m.request_id,
        _ => return Err("expected Search overlay".into()),
    };
    dispatch_search_loaded(&mut state, req_id, vec![inaccessible], false);
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(effects, Vec::new());
    assert_eq!(state.overlay, Overlay::None);
    assert!(state.banner.is_some());
    Ok(())
}

#[test]
fn research_clears_stale_results_and_enter_while_loading_is_noop()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _ch_gen, ch_ops, alice_id) = seeded_state()?;
    let generation = state.workspace_generation;
    let _ = submit_command(&mut state, "/search deploy");
    let req1 = match &state.overlay {
        Overlay::Search(m) => m.request_id,
        _ => return Err("expected Search overlay".into()),
    };
    let p1 = make_post(401, ch_ops, alice_id, "deploy v1");
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::SearchLoaded {
            generation,
            request_id: req1,
            page: 0,
            results: Box::new(search_results(vec![p1], false, true, BTreeMap::new())),
            users: Vec::new(),
        }),
    );

    // Edit query and re-search: previous results & search_has_limitation must be cleared
    let _ = reduce(&mut state, Action::Key(ctrl('u')));
    for ch in "rollback".chars() {
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(ch))));
    }
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(
        effects.iter().any(
            |e| matches!(e, Effect::Query(QueryEffect::SearchPosts(p)) if p.terms == "rollback")
        )
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.loading && m.results.is_empty() && !m.limitations.search
    ));

    // Pressing Enter while loading must not jump or fire duplicate requests
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert_eq!(effects, Vec::new());
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.loading));
    Ok(())
}

fn dispatch_flagged(state: &mut AppState, request_id: u64, posts: Vec<Post>) {
    let generation = state.workspace_generation;
    let _ = reduce(
        state,
        Action::Search(SearchAction::FlaggedLoaded {
            generation,
            request_id,
            posts: post_list(posts, false),
            users: Vec::new(),
            background: false,
        }),
    );
}

#[test]
fn stale_flagged_response_is_fenced_and_unsave_rollback_reloads_saved_tab()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, ch_ops, alice_id) = seeded_state()?;
    let generation = state.workspace_generation;
    let p1 = make_post(501, ch_gen, alice_id, "alpha note");
    let p2 = make_post(502, ch_ops, alice_id, "alpha second");
    let p3 = make_post(503, ch_ops, alice_id, "beta other");
    let p2_id = p2.id;
    state.flagged_post_ids.insert(p1.id);

    let effects = submit_command(&mut state, "/saved");
    let Some(Effect::Query(QueryEffect::LoadFlaggedPosts(p))) = effects.first() else {
        return Err(format!("expected LoadFlaggedPosts, got {effects:?}").into());
    };
    let req_id = p.request_id;

    // Stale FlaggedLoaded must NOT overwrite flagged_post_ids
    dispatch_flagged(&mut state, req_id.wrapping_add(7), Vec::new());
    assert!(state.flagged_post_ids.contains(&p1.id));

    // Valid FlaggedLoaded populates 3 posts; filter to 2 "alpha" posts, select idx 1, unsave
    dispatch_flagged(&mut state, req_id, vec![p1, p2, p3]);
    for ch in "alpha".chars() {
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(ch))));
    }
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let unsave_effects = reduce(&mut state, Action::Key(ctrl('d')));
    let Some(Effect::Post(PostEffect::SetPostFlagged(unsave_params))) = unsave_effects.first()
    else {
        return Err(format!("expected SetPostFlagged, got {unsave_effects:?}").into());
    };
    let unsave_req_id = unsave_params.request_id;
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.selected == 0));

    // SetFlaggedFailed rollback while Saved tab is open restores ID and reloads saved posts
    let effects = reduce(
        &mut state,
        Action::Search(SearchAction::SetFlaggedFailed(
            generation,
            unsave_req_id,
            p2_id,
            "server err".to_owned(),
        )),
    );
    assert!(state.flagged_post_ids.contains(&p2_id));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadFlaggedPosts(_))))
    );
    Ok(())
}

#[test]
fn stale_search_and_flagged_failures_do_not_surface_error_banner()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_state()?;
    let generation = state.workspace_generation;
    let _ = submit_command(&mut state, "/search deploy");
    let req_id = match &state.overlay {
        Overlay::Search(m) => m.request_id,
        _ => return Err("expected Search overlay".into()),
    };

    // Stale SearchFailed and FlaggedFailed must be ignored completely
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::SearchFailed {
            generation,
            request_id: req_id.wrapping_add(1),
            message: "stale search err".to_owned(),
        }),
    );
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::FlaggedFailed {
            generation,
            request_id: req_id.wrapping_add(2),
            message: "stale flagged err".to_owned(),
            background: false,
        }),
    );
    assert_eq!(state.banner, None);
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.loading));

    // Matching request_id clears loading and surfaces the error banner
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::SearchFailed {
            generation,
            request_id: req_id,
            message: "real err".to_owned(),
        }),
    );
    assert!(matches!(&state.overlay, Overlay::Search(m) if !m.loading));
    assert!(state.banner.as_ref().is_some_and(|b| b.text == "real err"));
    Ok(())
}

fn dispatch_search_loaded(
    state: &mut AppState,
    request_id: u64,
    posts: Vec<Post>,
    has_limitation: bool,
) {
    let generation = state.workspace_generation;
    let _ = reduce(
        state,
        Action::Search(SearchAction::SearchLoaded {
            generation,
            request_id,
            page: 0,
            results: Box::new(search_results(
                posts,
                false,
                has_limitation,
                BTreeMap::new(),
            )),
            users: Vec::new(),
        }),
    );
}

#[test]
fn typing_on_search_tab_clears_stale_results_fences_inflight_and_debounces()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::SEARCH_DEBOUNCE_TICKS;

    let (mut state, _ch_gen, ch_ops, alice_id) = seeded_state()?;
    let _ = submit_command(&mut state, "/search old");
    let old_req = match &state.overlay {
        Overlay::Search(m) => m.request_id,
        _ => return Err("expected Search overlay".into()),
    };
    let old_post = make_post(601, ch_ops, alice_id, "old result");
    dispatch_search_loaded(&mut state, old_req, vec![old_post.clone()], true);
    assert!(!state.needs_tick());

    // Typing a new character clears previous results and starts 300ms debounce
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('x'))));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.results.is_empty()
                && !m.limitations.search
                && m.debounce_ticks == SEARCH_DEBOUNCE_TICKS
    ));
    assert!(state.needs_tick());

    // Stale in-flight response for old_req is fenced out
    dispatch_search_loaded(&mut state, old_req, vec![old_post], false);
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.results.is_empty()));

    // First tick decrements without firing; second tick submits search
    assert_eq!(reduce(&mut state, Action::Tick), Vec::new());
    let effects = reduce(&mut state, Action::Tick);
    let new_req = match effects.first() {
        Some(Effect::Query(QueryEffect::SearchPosts(p))) if p.terms == "oldx" => p.request_id,
        other => return Err(format!("expected debounced SearchPosts, got {other:?}").into()),
    };

    // Once loaded, needs_tick returns false
    dispatch_search_loaded(&mut state, new_req, Vec::new(), false);
    assert!(!state.needs_tick());
    Ok(())
}

#[test]
fn enter_before_debounce_submits_immediately_and_ctrl_u_cancels_debounce()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_state()?;
    let _ = reduce(&mut state, Action::Key(ctrl('f')));
    for ch in "ops".chars() {
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(ch))));
    }
    assert!(state.needs_tick());

    // Ctrl+U cancels debounce and never submits on Tick
    let _ = reduce(&mut state, Action::Key(ctrl('u')));
    assert!(!state.needs_tick());
    assert_eq!(reduce(&mut state, Action::Tick), Vec::new());
    assert_eq!(reduce(&mut state, Action::Tick), Vec::new());

    // Typing again and pressing Enter before debounce fires submits immediately
    for ch in "alert".chars() {
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(ch))));
    }
    let effects = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::SearchPosts(p)) if p.terms == "alert"
    )));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.loading && m.debounce_ticks == 0
    ));
    Ok(())
}

#[test]
fn editing_or_clearing_query_on_saved_tab_resets_stale_search_results_on_return()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::SEARCH_DEBOUNCE_TICKS;

    let (mut state, _ch_gen, ch_ops, alice_id) = seeded_state()?;
    let _ = submit_command(&mut state, "/search deploy");
    let req1 = match &state.overlay {
        Overlay::Search(m) => m.request_id,
        _ => return Err("expected Search overlay".into()),
    };
    dispatch_search_loaded(
        &mut state,
        req1,
        vec![make_post(701, ch_ops, alice_id, "deploy v1")],
        true,
    );

    // Switch to Saved, replace query with "ops", and switch back to Search
    let _ = reduce(&mut state, Action::Key(backtab()));
    let _ = reduce(&mut state, Action::Key(ctrl('u')));
    for ch in "ops".chars() {
        let _ = reduce(&mut state, Action::Key(key(KeyCode::Char(ch))));
    }
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.tab == SearchTab::Search
                && m.results.is_empty()
                && !m.limitations.search
                && m.debounce_ticks == SEARCH_DEBOUNCE_TICKS
    ));

    // Let debounce fire and load "ops", then switch to Saved, clear query, and return to Search
    assert_eq!(reduce(&mut state, Action::Tick), Vec::new());
    let effects = reduce(&mut state, Action::Tick);
    let Some(Effect::Query(QueryEffect::SearchPosts(p))) = effects.first() else {
        return Err(format!("expected debounced SearchPosts for ops, got {effects:?}").into());
    };
    assert_eq!(p.terms, "ops");
    dispatch_search_loaded(
        &mut state,
        p.request_id,
        vec![make_post(702, ch_ops, alice_id, "ops incident")],
        false,
    );

    let _ = reduce(&mut state, Action::Key(backtab()));
    let _ = reduce(&mut state, Action::Key(ctrl('u')));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.tab == SearchTab::Search && m.results.is_empty() && m.debounce_ticks == 0
    ));
    assert!(!state.needs_tick());
    Ok(())
}

#[test]
fn tab_from_inflight_search_to_unloaded_saved_and_back_rearms_debounce()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::state::SEARCH_DEBOUNCE_TICKS;

    let (mut state, ..) = seeded_state()?;
    let _ = submit_command(&mut state, "/search deploy");
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.tab == SearchTab::Search && m.loading && m.submitted_query == "deploy"
    ));

    // Switch to unloaded Saved while Search is still in-flight
    let effects = reduce(&mut state, Action::Key(backtab()));
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Query(QueryEffect::LoadFlaggedPosts(_))))
    );

    // Switch back to Search: submitted_query was cleared so debounce re-arms instead of showing "No results"
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.tab == SearchTab::Search
                && m.submitted_query.is_empty()
                && m.debounce_ticks == SEARCH_DEBOUNCE_TICKS
    ));
    assert!(state.needs_tick());

    // Also verify when Saved is ALREADY loaded (saved_loaded == true)
    if let Overlay::Search(m) = &mut state.overlay {
        m.saved_loaded = true;
    }
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Enter))); // starts in-flight search
    let _ = reduce(&mut state, Action::Key(backtab())); // to loaded Saved
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab))); // back to Search
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.tab == SearchTab::Search
                && m.submitted_query.is_empty()
                && m.debounce_ticks == SEARCH_DEBOUNCE_TICKS
    ));
    Ok(())
}

#[test]
fn abandoned_inflight_search_and_flagged_responses_are_fenced_after_tab_switch()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _ch_gen, ch_ops, alice_id) = seeded_state()?;
    let generation = state.workspace_generation;

    // 1. Search (in-flight) -> Saved (already loaded): abandoned SearchLoaded & SearchFailed fenced
    let _ = submit_command(&mut state, "/search deploy");
    let search_req = match &mut state.overlay {
        Overlay::Search(m) => {
            m.saved_loaded = true;
            m.request_id
        }
        _ => return Err("expected Search overlay".into()),
    };
    let _ = reduce(&mut state, Action::Key(backtab()));
    dispatch_search_loaded(
        &mut state,
        search_req,
        vec![make_post(801, ch_ops, alice_id, "late")],
        false,
    );
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::SearchFailed {
            generation,
            request_id: search_req,
            message: "late search err".to_owned(),
        }),
    );
    assert_eq!(state.banner, None);
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.results.is_empty()));

    // 2. Saved (in-flight) -> Search (query == submitted_query): abandoned FlaggedFailed fenced
    state.dismiss_overlay();
    let _ = submit_command(&mut state, "/saved");
    let flagged_req = match &state.overlay {
        Overlay::Search(m) => m.request_id,
        _ => return Err("expected Search overlay".into()),
    };
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Tab)));
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::FlaggedFailed {
            generation,
            request_id: flagged_req,
            message: "late flagged err".to_owned(),
            background: false,
        }),
    );
    assert_eq!(state.banner, None);
    Ok(())
}

#[test]
fn search_input_supports_cursor_editing_delete_and_cursor_paste()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _ch_gen, ch_ops, alice_id) = seeded_state()?;
    let _ = submit_command(&mut state, "/search deploy");
    let req = match &state.overlay {
        Overlay::Search(m) => m.request_id,
        _ => return Err("expected Search overlay".into()),
    };
    dispatch_search_loaded(
        &mut state,
        req,
        vec![make_post(810, ch_ops, alice_id, "deploy v1")],
        false,
    );

    // Cursor movement (Left / Home) must NOT clear search results or arm debounce
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Left)));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Home)));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.results.len() == 1 && m.debounce_ticks == 0
    ));

    // Delete forward removes 'd' -> "eploy" and triggers debounce
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Delete)));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.query() == "eploy" && m.results.is_empty() && m.debounce_ticks > 0
    ));

    // Paste inserts at cursor position (index 0) and collapses newlines to spaces
    let _ = reduce(&mut state, Action::Paste("re\nd".to_owned()));
    // Ctrl+M and raw '\n'/'\r' must not insert newlines into the single-line input
    let _ = reduce(&mut state, Action::Key(ctrl('m')));
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('\n'))));
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.query() == "re deploy" && m.input.lines().len() == 1
    ));
    Ok(())
}

#[test]
fn multiline_search_command_flattens_query_and_loading_blocks_overlay_click()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_tui::event::{MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;

    let (mut state, _ch_gen, ch_ops, alice_id) = seeded_state()?;
    let effects = submit_command(&mut state, "/search foo\nbar");
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.input.lines().len() == 1 && m.query() == "foo bar"
    ));
    assert!(effects.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::SearchPosts(p)) if p.terms == "foo bar"
    )));

    // Clicking the overlay list while `loading == true` (e.g. during a Saved reload) is a no-op
    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(4, 2, 70, 18);
    regions.overlay_list = Rect::new(6, 7, 66, 10);
    regions.overlay_list_offset = 0;
    state.layout.set(regions);

    if let Overlay::Search(m) = &mut state.overlay {
        m.tab = SearchTab::Saved;
        m.saved_posts = vec![make_post(820, ch_ops, alice_id, "saved item")];
        m.loading = true;
    }
    let click = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 8,
        row: 7,
        modifiers: Modifiers::NONE,
    };
    assert_eq!(reduce(&mut state, Action::Mouse(click)), Vec::new());
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.loading));
    Ok(())
}

#[test]
fn search_paste_preserves_unicode_and_strips_controls() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = seeded_state()?;
    let _ = submit_command(&mut state, "/search");
    let _ = reduce(
        &mut state,
        Action::Paste("\x1b[31mn\u{0303}\x1b[0m\nمی\u{200c}خواهم\x07".to_owned()),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.query() == "n\u{0303} می\u{200c}خواهم" && m.input.lines().len() == 1
    ));
    Ok(())
}

fn dispatch_thread_page(
    state: &mut AppState,
    channel_id: Uuid,
    root_post_id: Uuid,
    (request_id, is_older_page, has_next): (u64, bool, bool),
    posts: Vec<Post>,
) -> Vec<Effect> {
    let mut list = post_list(posts, false);
    list.has_next = has_next;
    reduce(
        state,
        Action::Thread(super::ThreadAction::Loaded(Box::new(
            crate::state::LoadedThreadPage {
                channel_id,
                root_post_id,
                request_id,
                is_older_page,
                posts: list,
                users: Vec::new(),
            },
        ))),
    )
}

fn find_thread_req(effects: &[Effect], root_id: Uuid, from_post: Option<Uuid>) -> Option<u64> {
    effects.iter().find_map(|e| match e {
        Effect::Query(QueryEffect::LoadPostThread(p))
            if p.root_post_id == root_id && p.from_post == from_post =>
        {
            Some(p.request_id)
        }
        _ => None,
    })
}

#[test]
fn search_jump_to_older_thread_reply_paginates_until_selected_and_scrolled()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, _ch_gen, ch_ops, alice_id) = seeded_state()?;
    let root_id = Uuid::from_u128(900);
    let mut root = make_post(900, ch_ops, alice_id, "thread root");
    root.create_at = 1_700_000_000_000;
    let mut target_reply = make_post(901, ch_ops, alice_id, "older reply match");
    target_reply.root_id = Some(root_id);
    target_reply.create_at = 1_700_000_001_000;
    let mut latest_reply = make_post(902, ch_ops, alice_id, "newer reply");
    latest_reply.root_id = Some(root_id);
    latest_reply.create_at = 1_700_000_002_000;
    let (target_id, latest_reply_id) = (target_reply.id, latest_reply.id);

    let _ = submit_command(&mut state, "/search older reply");
    let Overlay::Search(modal) = &state.overlay else {
        return Err("expected Search overlay".into());
    };
    let search_req = modal.request_id;
    dispatch_search_loaded(&mut state, search_req, vec![target_reply.clone()], false);

    let jump_fx = reduce(&mut state, Action::Key(key(KeyCode::Enter)));
    let req1 = find_thread_req(&jump_fx, root_id, None).ok_or("expected initial LoadPostThread")?;
    let page1_fx = dispatch_thread_page(
        &mut state,
        ch_ops,
        root_id,
        (req1, false, true),
        vec![latest_reply, root],
    );
    let req2 = find_thread_req(&page1_fx, root_id, Some(latest_reply_id))
        .ok_or("expected automatic older LoadPostThread")?;
    let _ = dispatch_thread_page(
        &mut state,
        ch_ops,
        root_id,
        (req2, true, false),
        vec![target_reply],
    );

    let thread = state.thread.as_deref().ok_or("thread should stay open")?;
    assert_eq!(thread.stream.selected_post_id, Some(target_id));
    assert!(thread.stream.pending_scroll_to_selected.get());
    assert_eq!(thread.session.pending_select_post_id, None);
    Ok(())
}

#[test]
fn optimistic_bookmark_toggle_fences_out_inflight_flagged_posts_load()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, _, alice_id) = seeded_state()?;
    let post = make_post(910, ch_gen, alice_id, "save me");
    state.stream.buffer.posts.push(post.clone());
    state.stream.selected_post_id = Some(post.id);

    // Start a LoadFlaggedPosts snapshot before the user toggles a bookmark.
    let load_fx = submit_command(&mut state, "/saved");
    let Some(Effect::Query(QueryEffect::LoadFlaggedPosts(load_params))) = load_fx.first() else {
        return Err(format!("expected LoadFlaggedPosts, got {load_fx:?}").into());
    };
    let (generation, load_req_id) = (load_params.generation, load_params.request_id);

    // Dismiss modal and optimistically bookmark the post while LoadFlaggedPosts is in flight.
    state.dismiss_overlay();
    state.focus = FocusPane::Messages;
    let _ = reduce(&mut state, Action::Key(key(KeyCode::Char('b'))));
    assert!(state.flagged_post_ids.contains(&post.id));

    // Deliver the earlier LoadFlaggedPosts snapshot (empty) — must be fenced out.
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::FlaggedLoaded {
            generation,
            request_id: load_req_id,
            posts: post_list(Vec::new(), false),
            users: Vec::new(),
            background: false,
        }),
    );
    assert!(state.flagged_post_ids.contains(&post.id));
    Ok(())
}

fn bookmark_toggle_req_id(state: &mut AppState) -> Result<u64, Box<dyn std::error::Error>> {
    let fx = reduce(state, Action::Key(key(KeyCode::Char('b'))));
    match fx.as_slice() {
        [Effect::Post(PostEffect::SetPostFlagged(p))] => Ok(p.request_id),
        _ => Err(format!("expected SetPostFlagged, got {fx:?}").into()),
    }
}

#[test]
fn bookmark_completion_updates_baseline_and_rapid_double_toggle_preserves_original_baseline()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, _, alice_id) = seeded_state()?;
    let post = make_post(911, ch_gen, alice_id, "baseline bookmark");
    state.stream.buffer.posts.push(post.clone());
    state.stream.selected_post_id = Some(post.id);
    state.focus = FocusPane::Messages;
    let generation = state.workspace_generation;

    // 1. Toggle 1 (false -> true) succeeds and clears its tracker entry.
    let req1 = bookmark_toggle_req_id(&mut state)?;
    assert!(state.flagged_post_ids.contains(&post.id));
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::SetFlaggedSucceeded {
            generation,
            request_id: req1,
            post_id: post.id,
        }),
    );
    assert!(state.bookmark_requests.is_empty());

    // 2. Later toggle 2 (true -> false) fails -> rolls back to confirmed `true`, not `false`.
    let req2 = bookmark_toggle_req_id(&mut state)?;
    assert!(!state.flagged_post_ids.contains(&post.id));
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::SetFlaggedFailed(
            generation,
            req2,
            post.id,
            "unsave failed".to_owned(),
        )),
    );
    assert!(state.flagged_post_ids.contains(&post.id));

    // 3. Rapid double-toggle without completion (true -> false -> true): if the 2nd fails,
    //    it rolls back to the original confirmed baseline `true` (not intermediate `false`).
    let _ = bookmark_toggle_req_id(&mut state)?;
    let req4 = bookmark_toggle_req_id(&mut state)?;
    assert!(state.flagged_post_ids.contains(&post.id));
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::SetFlaggedFailed(
            generation,
            req4,
            post.id,
            "resave failed".to_owned(),
        )),
    );
    assert!(state.flagged_post_ids.contains(&post.id));
    assert!(state.bookmark_requests.is_empty());
    Ok(())
}

fn seed_search_page0(
    state: &mut AppState,
    ch_id: Uuid,
    user_id: Uuid,
    base_id: u128,
    query: &str,
) -> Result<Vec<Post>, Box<dyn std::error::Error>> {
    let generation = state.workspace_generation;
    let effects = submit_command(state, &format!("/search {query}"));
    let req0 = match effects.first() {
        Some(Effect::Query(QueryEffect::SearchPosts(p))) => {
            assert_eq!(p.page, 0);
            assert!(p.time_zone_offset.is_some());
            p.request_id
        }
        other => return Err(format!("expected page 0 SearchPosts, got {other:?}").into()),
    };
    let posts: Vec<Post> = (0_u128..20)
        .map(|i| make_post(base_id + i, ch_id, user_id, &format!("{query} item {i}")))
        .collect();
    let mut matches = BTreeMap::new();
    matches.insert(posts[0].id, vec![query.to_owned()]);
    let _ = reduce(
        state,
        Action::Search(SearchAction::SearchLoaded {
            generation,
            request_id: req0,
            page: 0,
            results: Box::new(search_results(posts.clone(), false, false, matches)),
            users: Vec::new(),
        }),
    );
    Ok(posts)
}

fn dispatch_search_page(
    state: &mut AppState,
    request_id: u64,
    page: u32,
    posts: Vec<Post>,
    matches: BTreeMap<Uuid, Vec<String>>,
) {
    let generation = state.workspace_generation;
    let _ = reduce(
        state,
        Action::Search(SearchAction::SearchLoaded {
            generation,
            request_id,
            page,
            results: Box::new(search_results(posts, false, false, matches)),
            users: Vec::new(),
        }),
    );
}

#[test]
fn search_pagination_prefetches_at_threshold_dedups_and_preserves_selection()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, _, alice_id) = seeded_state()?;
    let page0_posts = seed_search_page0(&mut state, ch_gen, alice_id, 1000, "deploy")?;

    for _ in 0..15 {
        assert_eq!(
            reduce(&mut state, Action::Key(key(KeyCode::Down))),
            Vec::new()
        );
    }
    let fx = reduce(&mut state, Action::Key(key(KeyCode::Down)));
    let req1 = match fx.as_slice() {
        [Effect::Query(QueryEffect::SearchPosts(p))] if p.page == 1 && p.terms == "deploy" => {
            p.request_id
        }
        other => return Err(format!("expected page 1 SearchPosts, got {other:?}").into()),
    };
    assert!(state.needs_tick());

    let p_new = make_post(1020, ch_gen, alice_id, "deploy item 20");
    dispatch_search_page(
        &mut state,
        req1.wrapping_add(5),
        1,
        vec![p_new.clone()],
        BTreeMap::new(),
    );
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.results.len() == 20));

    let page1_matches = BTreeMap::from([(p_new.id, vec!["deploy".to_owned()])]);
    dispatch_search_page(
        &mut state,
        req1,
        1,
        vec![page0_posts[19].clone(), p_new.clone(), p_new.clone()],
        page1_matches,
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.results.len() == 21
                && m.pagination.page == 1
                && m.selected == 16
                && !m.pagination.has_more
                && !m.pagination.loading_more
                && m.matches.contains_key(&p_new.id)
    ));
    Ok(())
}

#[test]
fn search_pagination_guards_non_es_duplicate_page_even_with_next_flags()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, _, alice_id) = seeded_state()?;
    let generation = state.workspace_generation;
    let page0_posts = seed_search_page0(&mut state, ch_gen, alice_id, 2000, "alert")?;

    let scroll_up = MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: 10,
        row: 10,
        modifiers: Modifiers::NONE,
    };
    let req1 = match reduce(&mut state, Action::Mouse(scroll_up)).as_slice() {
        [Effect::Query(QueryEffect::SearchPosts(p))] if p.page == 1 => p.request_id,
        other => return Err(format!("expected page 1 prefetch on wheel, got {other:?}").into()),
    };

    let mut dup_results = search_results(page0_posts, true, false, BTreeMap::new());
    dup_results.next_post_id = Some(Uuid::from_u128(9999));
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::SearchLoaded {
            generation,
            request_id: req1,
            page: 1,
            results: Box::new(dup_results),
            users: Vec::new(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.results.len() == 20 && !m.pagination.has_more
    ));
    Ok(())
}

#[test]
fn search_pagination_failure_preserves_loaded_results_and_clears_has_more()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, _, alice_id) = seeded_state()?;
    let generation = state.workspace_generation;
    let _ = seed_search_page0(&mut state, ch_gen, alice_id, 2100, "alert")?;

    if let Overlay::Search(m) = &mut state.overlay {
        m.selected = 17;
    }
    let req1 = match reduce(&mut state, Action::Key(key(KeyCode::Down))).as_slice() {
        [Effect::Query(QueryEffect::SearchPosts(p))] => p.request_id,
        other => return Err(format!("expected page 1 prefetch, got {other:?}").into()),
    };
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::SearchFailed {
            generation,
            request_id: req1,
            message: "network error".to_owned(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.results.len() == 20 && !m.pagination.loading_more && !m.pagination.has_more
    ));
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text == "network error")
    );
    Ok(())
}

#[test]
fn ctrl_d_in_search_modal_only_unsaves_on_saved_tab() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_gen, _, alice_id) = seeded_state()?;
    let _ = seed_search_page0(&mut state, ch_gen, alice_id, 2200, "alert")?;
    let post = make_post(2299, ch_gen, alice_id, "saved alert item");
    state.flagged_post_ids.insert(post.id);
    if let Overlay::Search(m) = &mut state.overlay {
        m.saved_posts = vec![post.clone()];
        m.saved_loaded = true;
    }

    // On Search tab, Ctrl+D must not trigger UnsavePost.
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('d'), Modifiers::CONTROL)),
    );
    assert_eq!(fx, Vec::new());
    assert!(state.flagged_post_ids.contains(&post.id));

    // Switch to Saved tab (`Alt+4`): Ctrl+D now unsaves the selected saved post.
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('4'), Modifiers::ALT)),
    );
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('d'), Modifiers::CONTROL)),
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Post(PostEffect::SetPostFlagged(p)) if p.post_id == post.id && !p.flagged
    )));
    Ok(())
}
