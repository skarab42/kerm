//! Deterministic TEA reducer tests for debounced server-side `@mention` user search fallback.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kerm_chat_api::models::{post::Post, server::Server, user::User};
use uuid::Uuid;

use super::{Action, Effect, MentionSearchAction, QueryEffect, WorkspaceAction, reduce};
use crate::state::{AppState, CompletionVisibility, FocusPane};

fn key(code: KeyCode) -> Action {
    Action::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn type_str_collect(state: &mut AppState, text: &str) -> Vec<Effect> {
    let mut effects = Vec::new();
    for ch in text.chars() {
        effects.extend(reduce(state, key(KeyCode::Char(ch))));
    }
    effects
}

fn make_user(
    id: u128,
    username: &str,
    first: Option<&str>,
    last: Option<&str>,
    nick: Option<&str>,
) -> User {
    User {
        id: Uuid::from_u128(id),
        user_id: None,
        username: username.to_owned(),
        first_name: first.map(str::to_owned),
        last_name: last.map(str::to_owned),
        nickname: nick.map(str::to_owned),
        is_bot: false,
        delete_at: 0,
        public_picture_url: None,
    }
}

fn make_post(id: u128, channel_id: Uuid, user_id: Uuid, message: &str) -> Post {
    serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(id),
        "channel_id": channel_id,
        "user_id": user_id,
        "message": message,
        "create_at": 1_765_026_000_000_u64,
    }))
    .unwrap_or_else(|err| unreachable!("valid post fixture: {err}"))
}

fn ready_server_state() -> (AppState, Uuid) {
    let (mut state, ch_id) = crate::test_helpers::ready_general_state();
    let server: Server = serde_json::from_value(serde_json::json!({
        "id": Uuid::from_u128(1),
        "name": "acme",
        "display_name": "Acme"
    }))
    .unwrap_or_else(|err| unreachable!("valid server fixture: {err}"));
    state.servers = vec![server];
    (state, ch_id)
}

fn mention_search_queries(effects: &[Effect]) -> Vec<&str> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Query(QueryEffect::SearchMentionUsers(params)) => Some(params.query.as_str()),
            _ => None,
        })
        .collect()
}

fn has_cancel(effects: &[Effect]) -> bool {
    effects
        .iter()
        .any(|effect| matches!(effect, Effect::Query(QueryEffect::CancelMentionSearch)))
}

#[test]
fn main_and_thread_composers_trigger_mention_search_at_two_chars_and_cancel_on_exit() {
    let (mut state, ch_id) = ready_server_state();

    // < 2 chars does not trigger server search
    let effects = type_str_collect(&mut state, "hi @a");
    assert_eq!(mention_search_queries(&effects), Vec::<&str>::new());
    assert!(!has_cancel(&effects));

    // >= 2 chars triggers normalized lowercase search
    let effects = reduce(&mut state, key(KeyCode::Char('L')));
    assert_eq!(mention_search_queries(&effects), vec!["al"]);
    assert_eq!(state.mention_search.pending_query.as_deref(), Some("al"));

    // Typing another char updates the debounced query
    let effects = reduce(&mut state, key(KeyCode::Char('i')));
    assert_eq!(mention_search_queries(&effects), vec!["ali"]);
    assert_eq!(state.mention_search.pending_query.as_deref(), Some("ali"));

    // Backspacing back to < 2 chars cancels pending search
    let _ = reduce(&mut state, key(KeyCode::Backspace)); // @aL
    let effects = reduce(&mut state, key(KeyCode::Backspace)); // @a
    assert!(has_cancel(&effects));
    assert!(state.mention_search.pending_query.is_none());

    // Accented Unicode query >= 2 chars triggers search with lowercase normalized term
    state.clear_composer();
    let effects = type_str_collect(&mut state, "@Ré");
    assert_eq!(mention_search_queries(&effects), vec!["ré"]);

    // Esc dismisses completions (when non-empty) or clears composer, cancelling pending search
    let effects = reduce(&mut state, key(KeyCode::Esc));
    assert!(has_cancel(&effects));
    assert!(state.mention_search.pending_query.is_none());

    // Slash command mode never triggers mention search
    state.clear_composer();
    let effects = type_str_collect(&mut state, "/msg @alice");
    assert_eq!(mention_search_queries(&effects), Vec::<&str>::new());

    // Thread composer triggers at >= 2 chars and cancels on space / Esc
    let root = make_post(99, ch_id, Uuid::from_u128(101), "root");
    state.open_thread(ch_id, root);
    assert_eq!(state.focus, FocusPane::ThreadComposer);

    let effects = type_str_collect(&mut state, "@r");
    assert_eq!(mention_search_queries(&effects), Vec::<&str>::new());
    let effects = reduce(&mut state, key(KeyCode::Char('e')));
    assert_eq!(mention_search_queries(&effects), vec!["re"]);

    let effects = reduce(&mut state, key(KeyCode::Char(' ')));
    assert!(has_cancel(&effects));
    assert!(state.mention_search.pending_query.is_none());
}

#[test]
fn loaded_users_merge_into_state_appear_in_completions_and_deduplicate_queries() {
    let (mut state, _) = ready_server_state();
    let existing = make_user(10, "existing", Some("Existing"), None, None);
    let existing_id = existing.id;
    state.users.insert(existing_id, existing);

    let effects = type_str_collect(&mut state, "@re");
    assert_eq!(mention_search_queries(&effects), vec!["re"]);

    let rene = make_user(20, "rdupont", Some("René"), Some("Côté"), Some("Héloïse"));
    let generation = state.workspace_generation;
    let _ = reduce(
        &mut state,
        Action::MentionSearch(MentionSearchAction::Loaded {
            generation,
            query: "re".to_owned(),
            users: vec![rene],
        }),
    );

    // Existing users preserved and newly returned user merged
    assert!(state.users.contains_key(&existing_id));
    assert!(state.users.contains_key(&Uuid::from_u128(20)));
    assert!(state.mention_search.searched_queries.contains("re"));
    assert!(state.mention_search.pending_query.is_none());

    // Newly merged accented user immediately appears in completions_for
    let completions = state.completions_for(false);
    assert!(
        completions.iter().any(|c| c.label == "@rdupont"),
        "expected @rdupont in completions: {completions:?}"
    );

    // Re-typing the exact same query in the same workspace does NOT re-fetch
    state.clear_composer();
    let effects = type_str_collect(&mut state, "@re");
    assert_eq!(mention_search_queries(&effects), Vec::<&str>::new());

    // Typing an accented query matches the merged user too
    state.clear_composer();
    let _ = type_str_collect(&mut state, "@rené");
    let accented = state.completions_for(false);
    assert!(
        accented.iter().any(|c| c.label == "@rdupont"),
        "expected @rdupont for accented @rené: {accented:?}"
    );
}

#[test]
fn workspace_reset_clears_cache_and_fences_stale_responses() {
    let (mut state, _) = ready_server_state();
    let old_gen = state.workspace_generation;

    let _ = type_str_collect(&mut state, "@al");
    let _ = reduce(
        &mut state,
        Action::MentionSearch(MentionSearchAction::Loaded {
            generation: old_gen,
            query: "al".to_owned(),
            users: vec![make_user(30, "alice", None, None, None)],
        }),
    );
    assert!(state.mention_search.searched_queries.contains("al"));

    // Simulate logout/workspace reset -> generation advances and cache clears
    let _ = reduce(
        &mut state,
        Action::Workspace(WorkspaceAction::LoggedOut {
            generation: old_gen,
            message: "logged out".to_owned(),
            is_error: false,
            env_path_display: "/tmp/.env".to_owned(),
        }),
    );
    assert!(state.mention_search.searched_queries.is_empty());
    assert!(state.mention_search.pending_query.is_none());

    // Stale response from old generation is ignored
    let _ = reduce(
        &mut state,
        Action::MentionSearch(MentionSearchAction::Loaded {
            generation: old_gen,
            query: "stale".to_owned(),
            users: vec![make_user(31, "ghost", None, None, None)],
        }),
    );
    assert!(!state.mention_search.searched_queries.contains("stale"));
    assert!(!state.users.contains_key(&Uuid::from_u128(31)));
}

#[test]
fn failed_mention_search_clears_pending_without_banner_or_permanent_cache() {
    let (mut state, _) = ready_server_state();
    let generation = state.workspace_generation;

    let effects = type_str_collect(&mut state, "@al");
    assert_eq!(mention_search_queries(&effects), vec!["al"]);
    assert_eq!(state.mention_search.pending_query.as_deref(), Some("al"));

    let _ = reduce(
        &mut state,
        Action::MentionSearch(MentionSearchAction::Failed {
            generation,
            query: "al".to_owned(),
        }),
    );
    assert!(state.banner.is_none());
    assert!(state.mention_search.pending_query.is_none());
    assert!(!state.mention_search.searched_queries.contains("al"));

    // Retrying the same query after transient failure triggers a fresh search
    state.clear_composer();
    let effects = type_str_collect(&mut state, "@al");
    assert_eq!(mention_search_queries(&effects), vec!["al"]);

    // Dismissed visibility prevents triggering search until typing re-enables it
    state.completion_visibility = CompletionVisibility::Dismissed;
    let effects = reduce(&mut state, key(KeyCode::Esc));
    assert_eq!(mention_search_queries(&effects), Vec::<&str>::new());
}
