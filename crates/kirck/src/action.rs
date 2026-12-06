//! TEA actions, declarative effects, and pure reducer.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kchat_api::{
    BearerToken, Subdomain,
    models::{
        channel::{Channel, ChannelCategory, ChannelMember},
        post::{Post, PostList},
        server::Server,
        user::{CurrentUser, PresenceState, User},
    },
};
use kchat_realtime::{EventScope, RealtimeEvent, WorkspaceSubscription};
use rust_i18n::t;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    loader::ChannelsRefreshSnapshot,
    state::{AppState, FocusPane, LoadStatus, LoadedPostPage, OnboardingState, Screen},
};

/// Initial workspace data loaded asynchronously on startup.
#[derive(Debug)]
pub(crate) struct WorkspaceSnapshot {
    pub(crate) servers: Vec<Server>,
    pub(crate) active_server_idx: usize,
    pub(crate) me: CurrentUser,
    pub(crate) channels: Vec<Channel>,
    pub(crate) members: Vec<ChannelMember>,
    pub(crate) categories: Vec<ChannelCategory>,
    pub(crate) users: Vec<User>,
    pub(crate) statuses: HashMap<Uuid, PresenceState>,
}

/// Input events processed by [`reduce`].
#[derive(Debug)]
pub(crate) enum Action {
    Key(KeyEvent),
    Paste(String),
    WorkspaceLoaded(Box<WorkspaceSnapshot>),
    ChannelPostsLoaded {
        channel_id: Uuid,
        request_id: u64,
        posts: PostList,
        users: Vec<User>,
        reset_scroll: bool,
    },
    PostSent(Box<Post>),
    ChannelsRefreshed(Box<ChannelsRefreshSnapshot>),
    StatusesRefreshed(HashMap<Uuid, PresenceState>),
    MarkViewedFailed {
        channel_id: Uuid,
        post_id: Uuid,
    },
    Realtime(RealtimeEvent),
    Tick,
    AuthFailed {
        reason: String,
        env_path_display: String,
    },
    ApiError {
        channel_id: Option<Uuid>,
        request_id: Option<u64>,
        message: String,
    },
}

/// Side effects requested by [`reduce`] and executed by the async runtime.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    ConnectWithToken {
        token: BearerToken,
        save_token: bool,
    },
    StartRealtime(WorkspaceSubscription),
    StopRealtime,
    WatchChannel {
        subdomain: Subdomain,
        channel_id: Uuid,
    },
    SendTyping {
        channel_id: Uuid,
        user_id: Uuid,
    },
    LoadChannelPosts {
        subdomain: Subdomain,
        channel_id: Uuid,
        request_id: u64,
        reset_scroll: bool,
    },
    SendMessage {
        subdomain: Subdomain,
        channel_id: Uuid,
        message: String,
    },
    RefreshChannels {
        subdomain: Subdomain,
        team_id: Uuid,
    },
    RefreshStatuses {
        subdomain: Subdomain,
        user_ids: Vec<Uuid>,
    },
    MarkChannelViewed {
        subdomain: Subdomain,
        channel_id: Uuid,
        post_id: Uuid,
    },
}

/// Pure TEA reducer: updates [`AppState`] and returns declarative [`Effect`]s.
pub(crate) fn reduce(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::Key(key) => handle_key(state, key),
        Action::Paste(text) => handle_paste(state, &text),
        Action::WorkspaceLoaded(snapshot) => apply_workspace(state, *snapshot),
        Action::ChannelPostsLoaded {
            channel_id,
            request_id,
            posts,
            users,
            reset_scroll,
        } => {
            state.apply_post_list(LoadedPostPage {
                channel_id,
                request_id,
                posts,
                users,
                reset_scroll,
            });
            maybe_emit_read_receipt(state)
        }
        Action::PostSent(post) => {
            state.upsert_post(*post);
            maybe_emit_read_receipt(state)
        }
        Action::ChannelsRefreshed(snapshot) => apply_channels_refresh(state, *snapshot),
        Action::StatusesRefreshed(statuses) => apply_statuses_refresh(state, statuses),
        Action::MarkViewedFailed {
            channel_id,
            post_id,
        } => {
            state.rollback_read_receipt(channel_id, post_id);
            Vec::new()
        }
        Action::Realtime(event) => handle_realtime(state, event),
        Action::Tick => {
            state.prune_expired_typing();
            Vec::new()
        }
        Action::AuthFailed {
            reason,
            env_path_display,
        } => handle_auth_failed(state, reason, env_path_display),
        Action::ApiError {
            channel_id,
            request_id,
            message,
        } => handle_api_error(state, channel_id, request_id, message),
    }
}

fn apply_channels_refresh(state: &mut AppState, snapshot: ChannelsRefreshSnapshot) -> Vec<Effect> {
    state.channels = snapshot.channels;
    state.members = snapshot
        .members
        .into_iter()
        .map(|m| (m.channel_id, m))
        .collect();
    state.categories = snapshot.categories;
    for user in snapshot.users {
        state.users.insert(user.id, user);
    }
    state.statuses.extend(snapshot.statuses);
    state.rebuild_sidebar();
    Vec::new()
}

fn apply_statuses_refresh(
    state: &mut AppState,
    statuses: HashMap<Uuid, PresenceState>,
) -> Vec<Effect> {
    state.statuses.extend(statuses);
    state.rebuild_sidebar();
    Vec::new()
}

fn handle_api_error(
    state: &mut AppState,
    channel_id: Option<Uuid>,
    request_id: Option<u64>,
    message: String,
) -> Vec<Effect> {
    if let Some(target_channel) = channel_id
        && state.active_channel_id != Some(target_channel)
    {
        return Vec::new();
    }
    if let Some(req_id) = request_id
        && req_id != state.posts_request_id
    {
        return Vec::new();
    }
    state.load_status = LoadStatus::Ready;
    state.error_banner = Some(message);
    Vec::new()
}

fn handle_realtime(state: &mut AppState, event: RealtimeEvent) -> Vec<Effect> {
    match event {
        RealtimeEvent::Connection(conn) => {
            state.connection_state = conn;
            Vec::new()
        }
        RealtimeEvent::Typing {
            channel_id,
            user_id,
        } => {
            state.record_typing(channel_id, user_id);
            Vec::new()
        }
        RealtimeEvent::Domain { scope, data, .. } => {
            handle_realtime_scope(state, scope, data.as_ref())
        }
        RealtimeEvent::Subscribed { .. } | RealtimeEvent::Warning(_) => Vec::new(),
    }
}

fn handle_realtime_scope(
    state: &mut AppState,
    scope: EventScope,
    data: Option<&Value>,
) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();

    match scope {
        EventScope::Posts => {
            let mut effects = vec![Effect::RefreshChannels {
                subdomain: subdomain.clone(),
                team_id,
            }];
            let event_channel = data.and_then(extract_event_channel_id);
            if let Some(channel_id) = state.active_channel_id
                && event_channel.is_none_or(|id| id == channel_id)
            {
                let request_id = state.next_posts_request_id();
                effects.push(Effect::LoadChannelPosts {
                    subdomain,
                    channel_id,
                    request_id,
                    reset_scroll: false,
                });
            }
            effects
        }
        EventScope::Channels => vec![Effect::RefreshChannels { subdomain, team_id }],
        EventScope::Status => {
            let user_ids: Vec<Uuid> = state.statuses.keys().copied().collect();
            if user_ids.is_empty() {
                Vec::new()
            } else {
                vec![Effect::RefreshStatuses {
                    subdomain,
                    user_ids,
                }]
            }
        }
    }
}

fn extract_event_channel_id(data: &Value) -> Option<Uuid> {
    if let Some(id) = data
        .get("channel_id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
    {
        return Some(id);
    }
    let post = data.get("post")?;
    if let Some(id) = post
        .get("channel_id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
    {
        return Some(id);
    }
    post.as_str()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|val| {
            val.get("channel_id")
                .and_then(Value::as_str)
                .and_then(|s| Uuid::parse_str(s).ok())
        })
}

fn maybe_emit_read_receipt(state: &mut AppState) -> Vec<Effect> {
    let Some((channel_id, post_id)) = state.take_pending_read_receipt() else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    vec![Effect::MarkChannelViewed {
        subdomain: server.name.clone(),
        channel_id,
        post_id,
    }]
}

fn handle_auth_failed(
    state: &mut AppState,
    reason: String,
    env_path_display: String,
) -> Vec<Effect> {
    state.load_status = LoadStatus::Ready;
    match &mut state.screen {
        Screen::Onboarding(onboarding) => {
            onboarding.verifying = false;
            onboarding.error = Some(reason);
            Vec::new()
        }
        Screen::Chat => {
            state.screen = Screen::Onboarding(Box::new(OnboardingState::new(
                env_path_display,
                Some(reason),
            )));
            vec![Effect::StopRealtime]
        }
    }
}

fn handle_paste(state: &mut AppState, text: &str) -> Vec<Effect> {
    match &mut state.screen {
        Screen::Onboarding(onboarding) if !onboarding.verifying => {
            let cleaned: String = text.chars().filter(|c| !c.is_control()).collect();
            onboarding.token_input.push_str(cleaned.trim());
            onboarding.error = None;
        }
        Screen::Chat if state.focus == FocusPane::Composer => {
            state.composer.insert_str(text);
        }
        _ => {}
    }
    Vec::new()
}

fn apply_workspace(state: &mut AppState, snapshot: WorkspaceSnapshot) -> Vec<Effect> {
    let realtime_sub =
        snapshot
            .servers
            .get(snapshot.active_server_idx)
            .map(|srv| WorkspaceSubscription {
                subdomain: srv.name.clone(),
                team_id: srv.effective_team_id(),
                team_user_id: snapshot.me.id,
                ik_user_id: snapshot.me.user_id,
            });

    state.screen = Screen::Chat;
    state.focus = FocusPane::Composer;
    state.servers = snapshot.servers;
    state.active_server_idx = snapshot.active_server_idx;
    state.me = Some(snapshot.me);
    state.channels = snapshot.channels;
    state.members = snapshot
        .members
        .into_iter()
        .map(|member| (member.channel_id, member))
        .collect();
    state.categories = snapshot.categories;
    state.users = snapshot
        .users
        .into_iter()
        .map(|user| (user.id, user))
        .collect();
    state.statuses = snapshot.statuses;
    state.load_status = LoadStatus::Ready;
    state.error_banner = None;
    state.rebuild_sidebar();

    let mut effects = Vec::new();
    if let Some(sub) = realtime_sub {
        effects.push(Effect::StartRealtime(sub));
    }
    effects.extend(open_selected_channel(state));
    effects
}

fn handle_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        state.should_quit = true;
        return Vec::new();
    }

    if matches!(state.screen, Screen::Onboarding(_)) {
        return handle_onboarding_key(state, key);
    }

    if key.modifiers.contains(KeyModifiers::ALT) && matches!(key.code, KeyCode::Up | KeyCode::Down)
    {
        return handle_alt_key(state, key.code);
    }

    match key.code {
        KeyCode::Esc if state.error_banner.is_some() => {
            state.error_banner = None;
            Vec::new()
        }
        KeyCode::Esc if state.focus == FocusPane::Composer => {
            state.clear_composer();
            Vec::new()
        }
        KeyCode::Tab => {
            state.cycle_focus();
            state.sync_composer_focus();
            Vec::new()
        }
        KeyCode::BackTab => {
            state.cycle_focus_reverse();
            state.sync_composer_focus();
            Vec::new()
        }
        KeyCode::Char('q') if state.focus == FocusPane::Sidebar => {
            state.should_quit = true;
            Vec::new()
        }
        _ => match state.focus {
            FocusPane::Composer => handle_composer_key(state, key),
            FocusPane::Sidebar => handle_sidebar_key(state, key.code),
            FocusPane::Messages => handle_messages_key(state, key.code),
        },
    }
}

fn handle_composer_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Enter {
        let is_newline = key.modifiers.contains(KeyModifiers::SHIFT)
            || key.modifiers.contains(KeyModifiers::ALT);
        if is_newline {
            state.composer.insert_newline();
            return Vec::new();
        }
        return submit_composer_message(state);
    }

    state.composer.input(key);
    if matches!(key.code, KeyCode::Char(_))
        && !key.modifiers.contains(KeyModifiers::CONTROL)
        && let (Some(channel_id), Some(me)) = (state.active_channel_id, state.me.as_ref())
    {
        let user_id = me.id;
        if state.should_emit_local_typing() {
            return vec![Effect::SendTyping {
                channel_id,
                user_id,
            }];
        }
    }
    Vec::new()
}

fn submit_composer_message(state: &mut AppState) -> Vec<Effect> {
    let raw = state.composer.lines().join("\n");
    let message = raw.trim().to_owned();
    if message.is_empty() {
        return Vec::new();
    }
    let Some(channel_id) = state.active_channel_id else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();

    state.clear_composer();
    state.scroll_from_bottom = 0;

    vec![Effect::SendMessage {
        subdomain,
        channel_id,
        message,
    }]
}

fn handle_onboarding_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let Screen::Onboarding(onboarding) = &mut state.screen else {
        return Vec::new();
    };
    if onboarding.verifying {
        return Vec::new();
    }

    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('u') {
        onboarding.token_input.clear();
        onboarding.error = None;
        return Vec::new();
    }

    match key.code {
        KeyCode::Tab => {
            onboarding.save_token = !onboarding.save_token;
            Vec::new()
        }
        KeyCode::Backspace => {
            onboarding.token_input.pop();
            onboarding.error = None;
            Vec::new()
        }
        KeyCode::Enter => submit_onboarding_token(onboarding),
        KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
            onboarding.token_input.push(ch);
            onboarding.error = None;
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn submit_onboarding_token(onboarding: &mut OnboardingState) -> Vec<Effect> {
    let Ok(token) = BearerToken::parse(&onboarding.token_input) else {
        onboarding.error = Some(t!("error.invalid_token").into_owned());
        return Vec::new();
    };

    onboarding.verifying = true;
    onboarding.error = None;
    vec![Effect::ConnectWithToken {
        token,
        save_token: onboarding.save_token,
    }]
}

fn handle_alt_key(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    match code {
        KeyCode::Up => {
            state.move_sidebar(-1);
            open_selected_channel(state)
        }
        KeyCode::Down => {
            state.move_sidebar(1);
            open_selected_channel(state)
        }
        _ => Vec::new(),
    }
}

fn handle_sidebar_key(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    match code {
        KeyCode::Up | KeyCode::Char('k') => {
            state.move_sidebar(-1);
            Vec::new()
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.move_sidebar(1);
            Vec::new()
        }
        KeyCode::Enter => {
            let effects = open_selected_channel(state);
            state.focus = FocusPane::Composer;
            state.sync_composer_focus();
            effects
        }
        _ => Vec::new(),
    }
}

fn handle_messages_key(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    let max_scroll = state.last_max_scroll.get();
    match code {
        KeyCode::Up | KeyCode::Char('k') => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_add(1).min(max_scroll);
            Vec::new()
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_sub(1);
            maybe_emit_read_receipt(state)
        }
        KeyCode::PageUp => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_add(10).min(max_scroll);
            Vec::new()
        }
        KeyCode::PageDown => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_sub(10);
            maybe_emit_read_receipt(state)
        }
        KeyCode::End | KeyCode::Char('G') => {
            state.scroll_from_bottom = 0;
            maybe_emit_read_receipt(state)
        }
        _ => Vec::new(),
    }
}

fn open_selected_channel(state: &mut AppState) -> Vec<Effect> {
    let Some(channel_id) = state.selected_channel_id() else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();

    state.active_channel_id = Some(channel_id);
    state.posts.clear();
    state.posts_revision = state.posts_revision.wrapping_add(1);
    state.typing_users.clear();
    state.has_limitation = false;
    state.scroll_from_bottom = 0;
    state.last_max_scroll.set(0);
    state.load_status = LoadStatus::LoadingMessages;
    state.error_banner = None;
    state.sync_composer_placeholder();
    let request_id = state.next_posts_request_id();

    vec![
        Effect::WatchChannel {
            subdomain: subdomain.clone(),
            channel_id,
        },
        Effect::LoadChannelPosts {
            subdomain,
            channel_id,
            request_id,
            reset_scroll: true,
        },
    ]
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::{Action, Effect, reduce};
    use crate::{
        state::{AppState, FocusPane, Screen},
        theme::{Theme, ThemePreset},
    };

    #[test]
    fn ctrl_c_requests_clean_quit() {
        let mut state = AppState::new(Theme::from_preset(ThemePreset::Charm));
        let effects = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        );
        assert!(state.should_quit);
        assert_eq!(effects, []);
    }

    #[test]
    fn tab_cycles_focus_across_composer_sidebar_and_messages() {
        let mut state = AppState::new(Theme::from_preset(ThemePreset::Charm));
        assert_eq!(state.focus, FocusPane::Composer);
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
        );
        assert_eq!(state.focus, FocusPane::Sidebar);
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
        );
        assert_eq!(state.focus, FocusPane::Messages);
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
        );
        assert_eq!(state.focus, FocusPane::Composer);
    }

    #[test]
    fn onboarding_paste_and_enter_emits_connect_effect() -> Result<(), kchat_api::ApiError> {
        let mut state = AppState::onboarding(
            Theme::from_preset(ThemePreset::Charm),
            "/tmp/kirck/.env".to_owned(),
            None,
        );
        reduce(
            &mut state,
            Action::Paste("  ik_test_token_123 \n".to_owned()),
        );
        let effects = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        );
        let expected_token = kchat_api::BearerToken::parse("ik_test_token_123")?;
        assert_eq!(
            effects,
            vec![Effect::ConnectWithToken {
                token: expected_token,
                save_token: true,
            }]
        );
        assert!(matches!(state.screen, Screen::Onboarding(ref s) if s.verifying));
        Ok(())
    }

    #[test]
    fn backtab_cycles_focus_in_reverse_and_esc_clears_composer() {
        let mut state = AppState::new(Theme::from_preset(ThemePreset::Charm));
        state.composer.insert_str("draft text");
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        );
        assert_eq!(state.composer.lines(), &[""]);

        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)),
        );
        assert_eq!(state.focus, FocusPane::Messages);
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)),
        );
        assert_eq!(state.focus, FocusPane::Sidebar);
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)),
        );
        assert_eq!(state.focus, FocusPane::Composer);
    }

    #[test]
    fn onboarding_and_connect_effect_redact_debug_tokens() -> Result<(), kchat_api::ApiError> {
        let mut onboarding = crate::state::OnboardingState::new("/tmp/.env".to_owned(), None);
        onboarding.token_input = "super_secret_ik_token".to_owned();
        let onboarding_dbg = format!("{onboarding:?}");
        assert!(!onboarding_dbg.contains("super_secret_ik_token"));
        assert!(onboarding_dbg.contains("REDACTED"));

        let effect = Effect::ConnectWithToken {
            token: kchat_api::BearerToken::parse("super_secret_ik_token")?,
            save_token: true,
        };
        let effect_dbg = format!("{effect:?}");
        assert!(!effect_dbg.contains("super_secret_ik_token"));
        assert!(effect_dbg.contains("REDACTED"));
        Ok(())
    }

    #[test]
    fn stale_post_list_and_stale_channel_error_are_ignored() {
        let mut state = AppState::new(Theme::from_preset(ThemePreset::Charm));
        let ch_a = uuid::Uuid::from_u128(1);
        let ch_b = uuid::Uuid::from_u128(2);
        state.active_channel_id = Some(ch_b);
        state.load_status = crate::state::LoadStatus::LoadingMessages;
        let current_req = state.next_posts_request_id();

        reduce(
            &mut state,
            Action::ApiError {
                channel_id: Some(ch_a),
                request_id: Some(current_req),
                message: "stale error".to_owned(),
            },
        );
        assert_eq!(state.load_status, crate::state::LoadStatus::LoadingMessages);
        assert!(state.error_banner.is_none());

        let stale_list = kchat_api::models::post::PostList {
            order: vec![uuid::Uuid::from_u128(99)],
            posts: std::collections::BTreeMap::new(),
            next_post_id: None,
            prev_post_id: None,
            has_next: false,
            has_limitation: false,
        };
        reduce(
            &mut state,
            Action::ChannelPostsLoaded {
                channel_id: ch_b,
                request_id: current_req.wrapping_sub(1),
                posts: stale_list,
                users: Vec::new(),
                reset_scroll: true,
            },
        );
        assert_eq!(state.load_status, crate::state::LoadStatus::LoadingMessages);
    }

    #[test]
    fn sidebar_selection_survives_dm_reordering_on_channels_refreshed()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut state = AppState::new(Theme::from_preset(ThemePreset::Charm));
        let ch1: kchat_api::models::channel::Channel = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"D","display_name":"Alice","name":"dm1","last_post_at":100}"#,
        )?;
        let ch2: kchat_api::models::channel::Channel = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440002","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"D","display_name":"Bob","name":"dm2","last_post_at":200}"#,
        )?;
        let ch1_id = ch1.id;
        state.channels = vec![ch1.clone(), ch2.clone()];
        state.rebuild_sidebar();
        state.move_sidebar(1);
        assert_eq!(state.selected_channel_id(), Some(ch1_id));

        let mut ch1_bumped = ch1;
        ch1_bumped.last_post_at = 500;
        reduce(
            &mut state,
            Action::ChannelsRefreshed(Box::new(crate::loader::ChannelsRefreshSnapshot {
                channels: vec![ch1_bumped, ch2],
                members: Vec::new(),
                categories: Vec::new(),
                users: Vec::new(),
                statuses: std::collections::HashMap::new(),
            })),
        );
        assert_eq!(state.selected_channel_id(), Some(ch1_id));
        Ok(())
    }

    #[test]
    fn auth_failed_from_chat_emits_stop_realtime_and_rollback_clears_receipt() {
        let mut state = AppState::new(Theme::from_preset(ThemePreset::Charm));
        let ch = uuid::Uuid::from_u128(10);
        let post_id = uuid::Uuid::from_u128(20);
        state.last_viewed_post.insert(ch, post_id);

        reduce(
            &mut state,
            Action::MarkViewedFailed {
                channel_id: ch,
                post_id,
            },
        );
        assert!(!state.last_viewed_post.contains_key(&ch));

        let effects = reduce(
            &mut state,
            Action::AuthFailed {
                reason: "expired".to_owned(),
                env_path_display: "/tmp/.env".to_owned(),
            },
        );
        assert_eq!(effects, vec![Effect::StopRealtime]);
        assert!(matches!(state.screen, Screen::Onboarding(_)));
    }
}
