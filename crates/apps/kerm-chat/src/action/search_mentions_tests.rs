//! Unit tests for the Recent Mentions tab (`Ctrl+Shift+M`, `/mentions`, OR-search pagination,
//! local filtering, jump-to-post, and 4-tab keyboard/mouse navigation).

use std::collections::BTreeMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use kerm_chat_api::{
    PostPageCursor, PostSearchResults,
    models::{
        channel::Channel,
        post::Post,
        server::Server,
        user::{CurrentUser, User},
    },
};
use kerm_tui::ThemePreset;
use ratatui::layout::Rect;
use uuid::Uuid;

use super::{Action, Effect, QueryEffect, SearchAction, reduce};
use crate::state::{AppState, FocusPane, LoadStatus, Overlay, SearchTab};

fn mentions_state() -> Result<(AppState, Uuid, Uuid), serde_json::Error> {
    let mut state = AppState::new(ThemePreset::Charm);
    let team_id = Uuid::from_u128(202);
    let ch_ops = Uuid::from_u128(221);
    let alice_id = Uuid::from_u128(211);
    state.servers = vec![serde_json::from_value::<Server>(serde_json::json!({
        "id": Uuid::from_u128(201), "name": "acme", "display_name": "Acme", "team_id": team_id
    }))?];
    state.me = Some(serde_json::from_value::<CurrentUser>(serde_json::json!({
        "id": Uuid::from_u128(210), "user_id": 42, "username": "jdoe", "first_name": "Jane",
        "email": "jdoe@acme.test",
        "notify_props": { "mention_keys": "oncall,release team", "first_name": "true" }
    }))?);
    state.users.insert(
        alice_id,
        serde_json::from_value::<User>(serde_json::json!({
            "id": alice_id, "username": "alice", "nickname": "Alice Ops"
        }))?,
    );
    state.channels = serde_json::from_value::<Vec<Channel>>(serde_json::json!([
        {"id": Uuid::from_u128(220), "team_id": team_id, "type": "O", "display_name": "General", "name": "general"},
        {"id": ch_ops, "team_id": team_id, "type": "O", "display_name": "Ops Alerts", "name": "ops-alerts"}
    ]))?;
    state.active_channel_id = Some(Uuid::from_u128(220));
    state.load_status = LoadStatus::Ready;
    state.rebuild_sidebar();
    Ok((state, ch_ops, alice_id))
}

fn mentions_page(
    posts: Vec<Post>,
    has_next: bool,
    matches: BTreeMap<Uuid, Vec<String>>,
) -> PostSearchResults {
    PostSearchResults {
        order: posts.iter().map(|p| p.id).collect(),
        posts: posts.into_iter().map(|p| (p.id, p)).collect(),
        next_post_id: None,
        prev_post_id: None,
        has_next,
        has_limitation: false,
        matches,
    }
}

fn deliver_mentions(state: &mut AppState, request_id: u64, page: u32, results: PostSearchResults) {
    let generation = state.workspace_generation;
    let _ = reduce(
        state,
        Action::Search(SearchAction::MentionsLoaded {
            generation,
            request_id,
            page,
            results: Box::new(results),
            users: Vec::new(),
        }),
    );
}

fn open_mentions_and_get_req_id(state: &mut AppState) -> Result<u64, String> {
    let fx = reduce(
        state,
        Action::Key(KeyEvent::new(
            KeyCode::Char('M'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        )),
    );
    match fx.as_slice() {
        [Effect::Query(QueryEffect::SearchMentions(p))] if p.is_or_search && p.page == 0 => {
            Ok(p.request_id)
        }
        other => Err(format!("expected OR SearchMentions page 0, got {other:?}")),
    }
}

#[test]
fn ctrl_shift_m_and_slash_mentions_open_mentions_tab_with_or_search()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = mentions_state()?;
    let _req0 = open_mentions_and_get_req_id(&mut state)?;
    let expected = "oncall \"release team\" @jdoe jdoe Jane";
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m) if m.tab == SearchTab::Mentions && m.loading && m.mentions.query == expected
    ));
    assert!(state.needs_tick());

    state.dismiss_overlay();
    state.focus = FocusPane::Composer;
    state.clear_composer();
    state.composer.insert_str("/mentions");
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::SearchMentions(p)) if p.is_or_search && p.terms == expected
    )));
    Ok(())
}

#[test]
fn mentions_without_current_user_shows_empty_state_without_api_call()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = mentions_state()?;
    state.me = None;
    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(
            KeyCode::Char('M'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        )),
    );
    assert_eq!(fx, Vec::new());
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.tab == SearchTab::Mentions && !m.loading && m.mentions.loaded && m.mentions.posts.is_empty()
    ));
    Ok(())
}

fn seed_twenty_mentions(
    state: &mut AppState,
    ch_ops: Uuid,
    alice_id: Uuid,
) -> Result<Vec<Post>, Box<dyn std::error::Error>> {
    let req0 = open_mentions_and_get_req_id(state)?;
    let page0: Vec<Post> = (1..=20)
        .map(|i| {
            crate::test_helpers::test_post(
                Uuid::from_u128(i),
                ch_ops,
                alice_id,
                &format!("ping @jdoe #{i}"),
            )
        })
        .collect();
    let mut matches0 = BTreeMap::new();
    matches0.insert(page0[0].id, vec!["@jdoe".to_owned()]);
    deliver_mentions(state, req0, 0, mentions_page(page0.clone(), true, matches0));
    deliver_mentions(
        state,
        req0.wrapping_sub(1),
        0,
        mentions_page(Vec::new(), false, BTreeMap::new()),
    );
    assert!(matches!(&state.overlay, Overlay::Search(m) if m.mentions.posts.len() == 20));
    Ok(page0)
}

#[test]
fn mentions_pagination_dedups_and_guards_non_es_duplicates()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_ops, alice_id) = mentions_state()?;
    let page0 = seed_twenty_mentions(&mut state, ch_ops, alice_id)?;
    let down = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);

    for _ in 0..15 {
        assert_eq!(reduce(&mut state, Action::Key(down)), Vec::new());
    }
    let fx = reduce(&mut state, Action::Key(down));
    let req1 = match fx.as_slice() {
        [Effect::Query(QueryEffect::SearchMentions(p))] if p.is_or_search && p.page == 1 => {
            p.request_id
        }
        other => return Err(format!("expected page 1 OR SearchMentions, got {other:?}").into()),
    };
    let p21 =
        crate::test_helpers::test_post(Uuid::from_u128(21), ch_ops, alice_id, "oncall escalation");
    deliver_mentions(
        &mut state,
        req1,
        1,
        mentions_page(vec![page0[0].clone(), p21], true, BTreeMap::new()),
    );
    assert!(
        matches!(&state.overlay, Overlay::Search(m) if m.mentions.posts.len() == 21 && m.mentions.pagination.has_more)
    );

    let fx = reduce(&mut state, Action::Key(down));
    let req2 = match fx.as_slice() {
        [Effect::Query(QueryEffect::SearchMentions(p))] if p.page == 2 => p.request_id,
        other => return Err(format!("expected page 2 prefetch, got {other:?}").into()),
    };
    deliver_mentions(
        &mut state,
        req2,
        2,
        mentions_page(page0, true, BTreeMap::new()),
    );
    assert!(
        matches!(&state.overlay, Overlay::Search(m) if m.mentions.posts.len() == 21 && !m.mentions.pagination.has_more)
    );
    Ok(())
}

#[test]
fn mentions_loading_more_failure_preserves_loaded_posts() -> Result<(), Box<dyn std::error::Error>>
{
    let (mut state, ch_ops, alice_id) = mentions_state()?;
    let _page0 = seed_twenty_mentions(&mut state, ch_ops, alice_id)?;
    let down = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
    for _ in 0..15 {
        let _ = reduce(&mut state, Action::Key(down));
    }
    let fx = reduce(&mut state, Action::Key(down));
    let req1 = match fx.as_slice() {
        [Effect::Query(QueryEffect::SearchMentions(p))] => p.request_id,
        other => return Err(format!("expected page 1 prefetch, got {other:?}").into()),
    };
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::Search(SearchAction::MentionsFailed {
            generation,
            request_id: req1,
            message: "network timeout".to_owned(),
        }),
    );
    assert!(matches!(
        &state.overlay,
        Overlay::Search(m)
            if m.mentions.posts.len() == 20 && !m.mentions.pagination.loading_more && !m.mentions.pagination.has_more
    ));
    assert!(
        state
            .banner
            .as_ref()
            .is_some_and(|b| b.text.contains("network timeout"))
    );
    Ok(())
}

#[test]
fn mentions_local_filter_no_operator_completion_and_jump_to_post()
-> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ch_ops, alice_id) = mentions_state()?;
    let req0 = open_mentions_and_get_req_id(&mut state)?;
    let p1 = crate::test_helpers::test_post(
        Uuid::from_u128(101),
        ch_ops,
        alice_id,
        "Hey @jdoe check deploy",
    );
    let p2 = crate::test_helpers::test_post(
        Uuid::from_u128(102),
        ch_ops,
        alice_id,
        "Hey @jdoe check billing",
    );
    deliver_mentions(
        &mut state,
        req0,
        0,
        mentions_page(vec![p1, p2.clone()], false, BTreeMap::new()),
    );

    for ch in "billing".chars() {
        let ev = Action::Key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        assert_eq!(reduce(&mut state, ev), Vec::new());
    }
    let Overlay::Search(m) = &state.overlay else {
        return Err("expected Search overlay".into());
    };
    assert_eq!(state.search_modal_visible_len(m), 1);
    assert!(state.search_operator_completion(m).is_none());

    let fx = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
    );
    assert_eq!(state.overlay, Overlay::None);
    assert!(fx.iter().any(|e| matches!(
        e,
        Effect::Query(QueryEffect::LoadChannelPosts(p))
            if p.channel_id == ch_ops && p.cursor == PostPageCursor::Around(p2.id)
    )));
    Ok(())
}

#[test]
fn alt_1_to_4_and_mouse_clicks_switch_all_four_tabs() -> Result<(), Box<dyn std::error::Error>> {
    let (mut state, ..) = mentions_state()?;
    let _ = reduce(
        &mut state,
        Action::Key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL)),
    );

    for (ch, expected) in [
        ('2', SearchTab::Files),
        ('3', SearchTab::Mentions),
        ('4', SearchTab::Saved),
        ('1', SearchTab::Search),
    ] {
        let _ = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::ALT)),
        );
        assert!(matches!(&state.overlay, Overlay::Search(m) if m.tab == expected));
    }

    let mut regions = state.layout.get();
    regions.overlay_modal = Rect::new(2, 2, 74, 20);
    regions.search_tabs = [
        Rect::new(4, 3, 10, 1),
        Rect::new(15, 3, 7, 1),
        Rect::new(23, 3, 10, 1),
        Rect::new(34, 3, 7, 1),
    ];
    state.layout.set(regions);

    for (col, expected) in [
        (16, SearchTab::Files),
        (25, SearchTab::Mentions),
        (36, SearchTab::Saved),
        (6, SearchTab::Search),
    ] {
        let click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: col,
            row: 3,
            modifiers: KeyModifiers::NONE,
        };
        let _ = reduce(&mut state, Action::Mouse(click));
        assert!(matches!(&state.overlay, Overlay::Search(m) if m.tab == expected));
    }
    Ok(())
}
