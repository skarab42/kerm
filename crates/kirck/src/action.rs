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
use kchat_realtime::{ConnectionState, EventScope, RealtimeEvent, WorkspaceSubscription};
use rust_i18n::t;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    command::{ParsedInput, SlashCommand, next_completion, parse_input},
    loader::ChannelsRefreshSnapshot,
    state::{
        AppState, FocusPane, LoadStatus, LoadedPostPage, MAX_CHANNEL_POSTS_BUFFER, OnboardingState,
        Overlay, PaginationState, QuickSwitcherState, Screen,
    },
    theme::ThemePreset,
};

/// Distance from the top of the rendered stream (in lines) at which older posts are pre-fetched.
const PREFETCH_THRESHOLD_LINES: u16 = 15;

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
    OlderPostsLoaded {
        channel_id: Uuid,
        request_id: u64,
        posts: PostList,
        users: Vec<User>,
    },
    OlderPostsFailed {
        channel_id: Uuid,
        request_id: u64,
        message: String,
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
    LoadOlderPosts {
        subdomain: Subdomain,
        channel_id: Uuid,
        before: Uuid,
        request_id: u64,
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
    SwitchWorkspace {
        subdomain: Subdomain,
    },
    SaveTheme(ThemePreset),
}

/// Pure TEA reducer: updates [`AppState`] and returns declarative [`Effect`]s.
pub(crate) fn reduce(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::Key(key) => handle_key(state, key),
        Action::Paste(text) => handle_paste(state, &text),
        Action::WorkspaceLoaded(snapshot) => apply_workspace(state, *snapshot),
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
        other => reduce_async_result(state, other),
    }
}

fn reduce_async_result(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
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
        Action::OlderPostsLoaded {
            channel_id,
            request_id,
            posts,
            users,
        } => {
            state.prepend_older_posts(LoadedPostPage {
                channel_id,
                request_id,
                posts,
                users,
                reset_scroll: false,
            });
            Vec::new()
        }
        Action::OlderPostsFailed {
            channel_id,
            request_id,
            message,
        } => handle_older_posts_failed(state, channel_id, request_id, message),
        Action::AuthFailed {
            reason,
            env_path_display,
        } => handle_auth_failed(state, reason, env_path_display),
        Action::ApiError {
            channel_id,
            request_id,
            message,
        } => handle_api_error(state, channel_id, request_id, message),
        _ => Vec::new(),
    }
}

fn handle_older_posts_failed(
    state: &mut AppState,
    channel_id: Uuid,
    request_id: u64,
    message: String,
) -> Vec<Effect> {
    if state.active_channel_id == Some(channel_id) && state.older_posts_request_id == request_id {
        state.pagination = PaginationState::HasMore;
        state.posts_revision = state.posts_revision.wrapping_add(1);
        state.set_error(message);
    }
    Vec::new()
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
    state.set_error(message);
    Vec::new()
}

fn handle_realtime(state: &mut AppState, event: RealtimeEvent) -> Vec<Effect> {
    match event {
        RealtimeEvent::Connection(conn) => handle_connection_state(state, conn),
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

fn handle_connection_state(state: &mut AppState, conn: ConnectionState) -> Vec<Effect> {
    let effects = match &conn {
        ConnectionState::Reconnecting { .. } => {
            state.resync_on_reconnect = true;
            state.typing_users.clear();
            Vec::new()
        }
        ConnectionState::Connected if state.resync_on_reconnect => {
            state.resync_on_reconnect = false;
            build_reconnect_resync_effects(state)
        }
        ConnectionState::Connected
        | ConnectionState::Connecting
        | ConnectionState::Disconnected => Vec::new(),
    };
    state.connection_state = conn;
    effects
}

fn build_reconnect_resync_effects(state: &mut AppState) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();

    let mut effects = vec![Effect::RefreshChannels {
        subdomain: subdomain.clone(),
        team_id,
    }];
    let user_ids: Vec<Uuid> = state.statuses.keys().copied().collect();
    if !user_ids.is_empty() {
        effects.push(Effect::RefreshStatuses {
            subdomain: subdomain.clone(),
            user_ids,
        });
    }
    if let Some(channel_id) = state.active_channel_id {
        let request_id = state.next_posts_request_id();
        effects.push(Effect::WatchChannel {
            subdomain: subdomain.clone(),
            channel_id,
        });
        effects.push(Effect::LoadChannelPosts {
            subdomain,
            channel_id,
            request_id,
            reset_scroll: false,
        });
    }
    effects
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
        Screen::Chat => handle_chat_paste(state, text),
        Screen::Onboarding(_) => {}
    }
    Vec::new()
}

fn handle_chat_paste(state: &mut AppState, text: &str) {
    match &mut state.overlay {
        Overlay::QuickSwitcher(sw) => {
            let cleaned: String = text.chars().filter(|c| !c.is_control()).collect();
            sw.query.push_str(cleaned.trim());
            sw.selected = 0;
        }
        Overlay::None if state.focus == FocusPane::Composer => {
            state.input_history.reset_navigation();
            state.composer.insert_str(text);
        }
        Overlay::Help | Overlay::None => {}
    }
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
    state.resync_on_reconnect = false;
    state.clear_banner();
    state.overlay = Overlay::None;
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

    if state.overlay != Overlay::None {
        return handle_overlay_key(state, key);
    }

    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('k') {
        state.overlay = Overlay::QuickSwitcher(QuickSwitcherState::default());
        state.sync_composer_focus();
        return Vec::new();
    }

    if key.modifiers.contains(KeyModifiers::ALT) && matches!(key.code, KeyCode::Up | KeyCode::Down)
    {
        return handle_alt_key(state, key.code);
    }

    handle_chat_key(state, key)
}

fn handle_chat_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match key.code {
        KeyCode::Esc if state.banner.is_some() => {
            state.clear_banner();
            Vec::new()
        }
        KeyCode::Esc if state.focus == FocusPane::Composer => {
            state.clear_composer();
            Vec::new()
        }
        KeyCode::Tab => {
            if state.focus == FocusPane::Composer && try_autocomplete_slash(state) {
                return Vec::new();
            }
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

fn handle_overlay_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    match state.overlay {
        Overlay::Help => {
            if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
                state.overlay = Overlay::None;
                state.sync_composer_focus();
            }
            Vec::new()
        }
        Overlay::QuickSwitcher(_) => handle_switcher_key(state, key),
        Overlay::None => Vec::new(),
    }
}

fn handle_switcher_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Esc => {
            state.overlay = Overlay::None;
            state.sync_composer_focus();
            Vec::new()
        }
        KeyCode::Enter => confirm_switcher_selection(state),
        KeyCode::Up => {
            move_switcher_selection(state, -1);
            Vec::new()
        }
        KeyCode::Down => {
            move_switcher_selection(state, 1);
            Vec::new()
        }
        KeyCode::Char('p') if ctrl => {
            move_switcher_selection(state, -1);
            Vec::new()
        }
        KeyCode::Char('n') if ctrl => {
            move_switcher_selection(state, 1);
            Vec::new()
        }
        KeyCode::Char('u') if ctrl => {
            if let Overlay::QuickSwitcher(sw) = &mut state.overlay {
                sw.query.clear();
                sw.selected = 0;
            }
            Vec::new()
        }
        KeyCode::Backspace => {
            if let Overlay::QuickSwitcher(sw) = &mut state.overlay {
                sw.query.pop();
                sw.selected = 0;
            }
            Vec::new()
        }
        KeyCode::Char(ch) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
            if let Overlay::QuickSwitcher(sw) = &mut state.overlay {
                sw.query.push(ch);
                sw.selected = 0;
            }
            Vec::new()
        }
        _ => Vec::new(),
    }
}

fn move_switcher_selection(state: &mut AppState, delta: isize) {
    let Overlay::QuickSwitcher(sw) = &state.overlay else {
        return;
    };
    let count = state.filtered_switcher_entries(&sw.query).len();
    if count == 0 {
        return;
    }
    let next = (sw.selected.cast_signed() + delta).rem_euclid(count.cast_signed());
    if let (Overlay::QuickSwitcher(sw), Ok(idx)) = (&mut state.overlay, usize::try_from(next)) {
        sw.selected = idx;
    }
}

fn confirm_switcher_selection(state: &mut AppState) -> Vec<Effect> {
    let target_id = match &state.overlay {
        Overlay::QuickSwitcher(sw) => {
            let entries = state.filtered_switcher_entries(&sw.query);
            entries.get(sw.selected).map(|entry| entry.channel.id)
        }
        Overlay::Help | Overlay::None => None,
    };
    state.overlay = Overlay::None;
    let Some(channel_id) = target_id else {
        state.sync_composer_focus();
        return Vec::new();
    };
    state.select_channel_by_id(channel_id);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    open_selected_channel(state)
}

fn handle_composer_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.code == KeyCode::Enter {
        let is_newline = key.modifiers.contains(KeyModifiers::SHIFT)
            || key.modifiers.contains(KeyModifiers::ALT);
        if is_newline {
            state.input_history.reset_navigation();
            state.composer.insert_newline();
            return Vec::new();
        }
        return submit_composer_message(state);
    }

    if try_navigate_history(state, key) {
        return Vec::new();
    }

    state.input_history.reset_navigation();
    state.composer.input(key);
    maybe_emit_typing(state, key)
}

fn try_autocomplete_slash(state: &mut AppState) -> bool {
    let completions = state.slash_completions();
    let current = state.composer.lines().join("\n");
    let Some(replacement) = next_completion(&current, &completions) else {
        return false;
    };
    let owned = replacement.to_owned();
    state.input_history.reset_navigation();
    state.replace_composer_text(&owned);
    true
}

fn try_navigate_history(state: &mut AppState, key: KeyEvent) -> bool {
    if key.modifiers != KeyModifiers::NONE {
        return false;
    }
    let row = state.composer.cursor().0;
    match key.code {
        KeyCode::Up if row == 0 => {
            let current = state.composer.lines().join("\n");
            if let Some(entry) = state.input_history.older(&current) {
                state.replace_composer_text(&entry);
                return true;
            }
            false
        }
        KeyCode::Down
            if state.input_history.is_browsing()
                && row.saturating_add(1) >= state.composer.lines().len() =>
        {
            if let Some(entry) = state.input_history.newer() {
                state.replace_composer_text(&entry);
                return true;
            }
            false
        }
        _ => false,
    }
}

fn maybe_emit_typing(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    let is_command = state
        .composer
        .lines()
        .first()
        .is_some_and(|line| line.trim_start().starts_with('/'));
    if !is_command
        && matches!(key.code, KeyCode::Char(_))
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
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    state.input_history.push(trimmed.to_owned());
    state.clear_composer();
    state.clear_banner();

    match parse_input(trimmed) {
        ParsedInput::Message(message) => send_chat_message(state, message),
        ParsedInput::Command(cmd) => execute_slash_command(state, cmd),
        ParsedInput::UnknownCommand(cmd) => {
            state.set_error(t!("cmd.unknown", cmd = cmd.as_str()).into_owned());
            Vec::new()
        }
    }
}

fn send_chat_message(state: &mut AppState, message: String) -> Vec<Effect> {
    let Some(channel_id) = state.active_channel_id else {
        return Vec::new();
    };
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    state.scroll_from_bottom = 0;

    vec![Effect::SendMessage {
        subdomain,
        channel_id,
        message,
    }]
}

fn execute_slash_command(state: &mut AppState, cmd: SlashCommand) -> Vec<Effect> {
    match cmd {
        SlashCommand::Join(arg) => cmd_join(state, arg),
        SlashCommand::Msg { target, text } => cmd_msg(state, target, text),
        SlashCommand::Me(arg) => cmd_me(state, arg),
        SlashCommand::Workspace(arg) => cmd_workspace(state, arg),
        SlashCommand::Theme(arg) => cmd_theme(state, arg),
        SlashCommand::Clear => {
            state.clear_local_posts();
            state.set_info(t!("cmd.cleared").into_owned());
            Vec::new()
        }
        SlashCommand::Help => {
            state.overlay = Overlay::Help;
            state.sync_composer_focus();
            Vec::new()
        }
        SlashCommand::Quit => {
            state.should_quit = true;
            Vec::new()
        }
    }
}

fn cmd_join(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(query) = arg else {
        state.set_error(t!("cmd.join_usage").into_owned());
        return Vec::new();
    };
    let Some(channel_id) = state.find_channel_by_query(&query) else {
        state.set_error(t!("cmd.join_not_found", query = query.as_str()).into_owned());
        return Vec::new();
    };
    state.select_channel_by_id(channel_id);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    open_selected_channel(state)
}

fn cmd_msg(state: &mut AppState, target: Option<String>, text: Option<String>) -> Vec<Effect> {
    let Some(user) = target else {
        state.set_error(t!("cmd.msg_usage").into_owned());
        return Vec::new();
    };
    let Some(dm_id) = state.find_dm_by_user(&user) else {
        state.set_error(t!("cmd.msg_not_found", user = user.as_str()).into_owned());
        return Vec::new();
    };
    state.select_channel_by_id(dm_id);
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    let mut effects = open_selected_channel(state);
    if let (Some(message), Some(server)) = (text, state.active_server()) {
        effects.push(Effect::SendMessage {
            subdomain: server.name.clone(),
            channel_id: dm_id,
            message,
        });
    }
    effects
}

fn cmd_me(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(action) = arg else {
        state.set_error(t!("cmd.me_usage").into_owned());
        return Vec::new();
    };
    send_chat_message(state, format!("_{action}_"))
}

fn cmd_workspace(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(query) = arg else {
        let list = state
            .servers
            .iter()
            .enumerate()
            .map(|(idx, srv)| {
                let marker = if idx == state.active_server_idx {
                    "*"
                } else {
                    ""
                };
                format!("{marker}{} ({})", srv.name.as_str(), srv.display_name)
            })
            .collect::<Vec<_>>()
            .join(", ");
        state.set_info(t!("cmd.ws_list", list = list.as_str()).into_owned());
        return Vec::new();
    };

    let Some(target) = state.find_server_by_query(&query) else {
        state.set_error(t!("cmd.ws_not_found", query = query.as_str()).into_owned());
        return Vec::new();
    };
    let subdomain = target.name.clone();
    let display_name = target.display_name.clone();
    if state
        .active_server()
        .is_some_and(|active| active.name == subdomain)
    {
        state.set_info(t!("cmd.ws_already_active", name = display_name.as_str()).into_owned());
        return Vec::new();
    }

    state.load_status = LoadStatus::LoadingWorkspace;
    state.clear_local_posts();
    state.set_info(t!("cmd.ws_switching", name = display_name.as_str()).into_owned());
    vec![Effect::SwitchWorkspace { subdomain }]
}

fn cmd_theme(state: &mut AppState, arg: Option<String>) -> Vec<Effect> {
    let Some(name) = arg else {
        state.set_info(t!("cmd.theme_current", current = state.theme_preset.as_str()).into_owned());
        return Vec::new();
    };
    let Some(preset) = ThemePreset::parse_name(&name) else {
        state.set_error(t!("cmd.theme_unknown", theme = name.as_str()).into_owned());
        return Vec::new();
    };
    state.apply_theme(preset);
    state.set_info(t!("cmd.theme_switched", theme = preset.as_str()).into_owned());
    vec![Effect::SaveTheme(preset)]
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
            maybe_prefetch_older_posts(state)
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_sub(1);
            maybe_emit_read_receipt(state)
        }
        KeyCode::PageUp => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_add(10).min(max_scroll);
            maybe_prefetch_older_posts(state)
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

fn maybe_prefetch_older_posts(state: &mut AppState) -> Vec<Effect> {
    if state.pagination != PaginationState::HasMore || state.posts.len() >= MAX_CHANNEL_POSTS_BUFFER
    {
        return Vec::new();
    }
    let distance_from_top = state
        .last_max_scroll
        .get()
        .saturating_sub(state.scroll_from_bottom);
    if distance_from_top > PREFETCH_THRESHOLD_LINES {
        return Vec::new();
    }
    let (Some(before), Some(channel_id), Some(server)) = (
        state.oldest_post_id,
        state.active_channel_id,
        state.active_server(),
    ) else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    state.pagination = PaginationState::Loading;
    state.posts_revision = state.posts_revision.wrapping_add(1);
    let request_id = state.next_older_posts_request_id();

    vec![Effect::LoadOlderPosts {
        subdomain,
        channel_id,
        before,
        request_id,
    }]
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
    state.oldest_post_id = None;
    state.pagination = PaginationState::Exhausted;
    state.next_older_posts_request_id();
    state.typing_users.clear();
    state.has_limitation = false;
    state.scroll_from_bottom = 0;
    state.last_max_scroll.set(0);
    state.load_status = LoadStatus::LoadingMessages;
    state.clear_banner();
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
    use kchat_api::models::{channel::Channel, server::Server, user::User};
    use uuid::Uuid;

    use super::{Action, Effect, reduce};
    use crate::{
        state::{AppState, BannerKind, FocusPane, Overlay, PaginationState, Screen},
        theme::ThemePreset,
    };

    fn type_and_enter(state: &mut AppState, text: &str) -> Vec<Effect> {
        state.composer.insert_str(text);
        reduce(
            state,
            Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        )
    }

    fn seeded_chat_state() -> Result<(AppState, Uuid, Uuid, Uuid), serde_json::Error> {
        let mut state = AppState::new(ThemePreset::Charm);
        let srv_a: Server = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440000","name":"acme","display_name":"Acme Corp","team_id":"550e8400-e29b-41d4-a716-446655440000"}"#,
        )?;
        let srv_b: Server = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440099","name":"beta","display_name":"Beta Labs","team_id":"550e8400-e29b-41d4-a716-446655440099"}"#,
        )?;
        let me: kchat_api::models::user::CurrentUser = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440010","user_id":10,"username":"me"}"#,
        )?;
        let alice: User = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440020","username":"alice","nickname":"Ali"}"#,
        )?;
        let ch_gen: Channel = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"General","name":"general"}"#,
        )?;
        let ch_dev: Channel = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440002","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"O","display_name":"Dev Ops","name":"devops"}"#,
        )?;
        let ch_dm: Channel = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440003","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"D","display_name":"","name":"550e8400-e29b-41d4-a716-446655440010__550e8400-e29b-41d4-a716-446655440020"}"#,
        )?;
        let gen_id = ch_gen.id;
        let dev_id = ch_dev.id;
        let dm_id = ch_dm.id;

        state.servers = vec![srv_a, srv_b];
        state.active_server_idx = 0;
        state.me = Some(me);
        state.users.insert(alice.id, alice);
        state.channels = vec![ch_gen, ch_dev, ch_dm];
        state.active_channel_id = Some(gen_id);
        state.rebuild_sidebar();
        Ok((state, gen_id, dev_id, dm_id))
    }

    #[test]
    fn ctrl_c_requests_clean_quit() {
        let mut state = AppState::new(ThemePreset::Charm);
        let effects = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        );
        assert!(state.should_quit);
        assert_eq!(effects, []);
    }

    #[test]
    fn tab_cycles_focus_across_composer_sidebar_and_messages() {
        let mut state = AppState::new(ThemePreset::Charm);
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
        let mut state =
            AppState::onboarding(ThemePreset::Charm, "/tmp/kirck/.env".to_owned(), None);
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
        let mut state = AppState::new(ThemePreset::Charm);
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
        let mut state = AppState::new(ThemePreset::Charm);
        let ch_a = Uuid::from_u128(1);
        let ch_b = Uuid::from_u128(2);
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
        assert!(state.banner.is_none());

        let stale_list = kchat_api::models::post::PostList {
            order: vec![Uuid::from_u128(99)],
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
        let mut state = AppState::new(ThemePreset::Charm);
        let ch1: Channel = serde_json::from_str(
            r#"{"id":"550e8400-e29b-41d4-a716-446655440001","team_id":"550e8400-e29b-41d4-a716-446655440000","type":"D","display_name":"Alice","name":"dm1","last_post_at":100}"#,
        )?;
        let ch2: Channel = serde_json::from_str(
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
        let mut state = AppState::new(ThemePreset::Charm);
        let ch = Uuid::from_u128(10);
        let post_id = Uuid::from_u128(20);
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

    #[test]
    fn slash_commands_join_msg_me_theme_ws_clear_help_quit_and_escape()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut state, _gen_id, dev_id, dm_id) = seeded_chat_state()?;

        // /join matches channel by slug and opens it
        let effects = type_and_enter(&mut state, "/join #dev");
        assert_eq!(state.active_channel_id, Some(dev_id));
        assert!(effects.iter().any(
            |e| matches!(e, Effect::LoadChannelPosts { channel_id, .. } if *channel_id == dev_id)
        ));

        // /msg opens DM and sends inline text
        let effects = type_and_enter(&mut state, "/msg @alice hello there");
        assert_eq!(state.active_channel_id, Some(dm_id));
        assert!(effects.iter().any(|e| matches!(e, Effect::SendMessage { channel_id, message, .. } if *channel_id == dm_id && message == "hello there")));

        // /me formats italic action
        let effects = type_and_enter(&mut state, "/me waves");
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::SendMessage { message, .. } if message == "_waves_"))
        );

        // // escape sends literal leading slash
        let effects = type_and_enter(&mut state, "//notacommand");
        assert!(effects.iter().any(
            |e| matches!(e, Effect::SendMessage { message, .. } if message == "/notacommand")
        ));

        // unknown command does not send and sets error banner
        let effects = type_and_enter(&mut state, "/unknowncmd");
        assert_eq!(effects, []);
        assert!(matches!(
            state.banner.as_ref().map(|b| b.kind),
            Some(BannerKind::Error)
        ));

        // /theme hot-swaps and emits SaveTheme
        let prev_rev = state.posts_revision;
        let effects = type_and_enter(&mut state, "/theme tokyo");
        assert_eq!(state.theme_preset, ThemePreset::Tokyo);
        assert_ne!(state.posts_revision, prev_rev);
        assert_eq!(effects, vec![Effect::SaveTheme(ThemePreset::Tokyo)]);

        // /ws switches workspace
        let effects = type_and_enter(&mut state, "/ws beta");
        assert!(
            matches!(effects.as_slice(), [Effect::SwitchWorkspace { subdomain }] if subdomain.as_str() == "beta")
        );

        // /help opens modal and Esc closes it
        type_and_enter(&mut state, "/help");
        assert_eq!(state.overlay, Overlay::Help);
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
        );
        assert_eq!(state.overlay, Overlay::None);

        // /quit exits cleanly
        type_and_enter(&mut state, "/q");
        assert!(state.should_quit);
        Ok(())
    }

    #[test]
    fn quick_switcher_filters_and_jumps_to_channel() -> Result<(), Box<dyn std::error::Error>> {
        let (mut state, _gen_id, dev_id, _dm_id) = seeded_chat_state()?;
        state.focus = FocusPane::Messages;

        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL)),
        );
        assert!(matches!(state.overlay, Overlay::QuickSwitcher(_)));

        for ch in "dev".chars() {
            reduce(
                &mut state,
                Action::Key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE)),
            );
        }
        let effects = reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        );
        assert_eq!(state.overlay, Overlay::None);
        assert_eq!(state.focus, FocusPane::Composer);
        assert_eq!(state.active_channel_id, Some(dev_id));
        assert!(effects.iter().any(
            |e| matches!(e, Effect::LoadChannelPosts { channel_id, .. } if *channel_id == dev_id)
        ));
        Ok(())
    }

    #[test]
    fn composer_up_down_recalls_command_history_and_restores_draft()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut state, _gen_id, _dev_id, _dm_id) = seeded_chat_state()?;

        type_and_enter(&mut state, "/theme tokyo");
        type_and_enter(&mut state, "/clear");
        state.composer.insert_str("draft");

        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)),
        );
        assert_eq!(state.composer.lines(), &["/clear"]);

        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)),
        );
        assert_eq!(state.composer.lines(), &["/theme tokyo"]);

        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
        );
        assert_eq!(state.composer.lines(), &["/clear"]);

        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
        );
        assert_eq!(state.composer.lines(), &["draft"]);
        Ok(())
    }

    #[test]
    fn tab_autocompletes_slash_commands_and_cycles_arguments()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut state, _gen_id, _dev_id, _dm_id) = seeded_chat_state()?;

        state.composer.insert_str("/th");
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
        );
        assert_eq!(state.composer.lines(), &["/theme "]);
        assert_eq!(state.focus, FocusPane::Composer);

        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
        );
        assert_eq!(state.composer.lines(), &["/theme charm"]);

        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
        );
        assert_eq!(state.composer.lines(), &["/theme tokyo"]);

        state.clear_composer();
        state.composer.insert_str("/join d");
        reduce(
            &mut state,
            Action::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)),
        );
        assert_eq!(state.composer.lines(), &["/join devops"]);
        Ok(())
    }

    fn make_post_list(
        channel_id: Uuid,
        ids_and_times: &[(u128, u64)],
        prev_post_id: Option<Uuid>,
        has_limitation: bool,
    ) -> Result<kchat_api::models::post::PostList, serde_json::Error> {
        let mut order = Vec::new();
        let mut posts = std::collections::BTreeMap::new();
        for &(id_num, ts) in ids_and_times {
            let id = Uuid::from_u128(id_num);
            order.push(id);
            let post: kchat_api::models::post::Post = serde_json::from_value(serde_json::json!({
                "id": id,
                "channel_id": channel_id,
                "user_id": Uuid::from_u128(99),
                "message": format!("msg-{id_num}"),
                "create_at": ts,
            }))?;
            posts.insert(id, post);
        }
        Ok(kchat_api::models::post::PostList {
            order,
            posts,
            next_post_id: None,
            prev_post_id,
            has_next: false,
            has_limitation,
        })
    }

    #[test]
    fn upward_scroll_prefetches_older_posts_preserves_scroll_and_handles_end()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut state, gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
        let req_id = state.next_posts_request_id();
        let initial = make_post_list(
            gen_id,
            &[(200, 2000), (199, 1900)],
            Some(Uuid::from_u128(198)),
            false,
        )?;
        reduce(
            &mut state,
            Action::ChannelPostsLoaded {
                channel_id: gen_id,
                request_id: req_id,
                posts: initial,
                users: Vec::new(),
                reset_scroll: true,
            },
        );
        assert_eq!(state.pagination, PaginationState::HasMore);

        state.focus = FocusPane::Messages;
        state.last_max_scroll.set(20);
        state.scroll_from_bottom = 10;

        let page_up = KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE);
        let effects = reduce(&mut state, Action::Key(page_up));
        let older_req = state.older_posts_request_id;
        assert_eq!(state.pagination, PaginationState::Loading);
        assert!(matches!(
            effects.as_slice(),
            [Effect::LoadOlderPosts { channel_id, before, request_id, .. }]
                if *channel_id == gen_id && *before == Uuid::from_u128(199) && *request_id == older_req
        ));
        assert_eq!(reduce(&mut state, Action::Key(page_up)), []);

        let older_page = make_post_list(gen_id, &[(198, 1800), (197, 1700)], None, true)?;
        reduce(
            &mut state,
            Action::OlderPostsLoaded {
                channel_id: gen_id,
                request_id: older_req,
                posts: older_page,
                users: Vec::new(),
            },
        );
        assert_eq!(state.pagination, PaginationState::Exhausted);
        assert!(state.has_limitation);
        assert_eq!(state.scroll_from_bottom, 20);
        assert_eq!(state.posts.len(), 4);
        assert_eq!(state.posts[0].id, Uuid::from_u128(197));
        Ok(())
    }

    #[test]
    fn reconnect_to_connected_triggers_resync_without_initial_connect_churn()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut state, gen_id, _dev_id, _dm_id) = seeded_chat_state()?;
        let peer_id = Uuid::from_u128(20);
        state
            .statuses
            .insert(peer_id, kchat_api::models::user::PresenceState::Online);

        // Initial connect does not emit redundant resync effects
        assert_eq!(
            reduce(
                &mut state,
                Action::Realtime(kchat_realtime::RealtimeEvent::Connection(
                    kchat_realtime::ConnectionState::Connected,
                )),
            ),
            []
        );

        // Disconnect / Reconnecting marks resync pending and clears stale typing
        state.record_typing(gen_id, peer_id);
        reduce(
            &mut state,
            Action::Realtime(kchat_realtime::RealtimeEvent::Connection(
                kchat_realtime::ConnectionState::Reconnecting {
                    attempt: 1,
                    delay_secs: 2,
                },
            )),
        );
        assert!(state.resync_on_reconnect);
        assert!(state.typing_users.is_empty());

        // Returning to Connected resyncs channels, statuses, watch, and active posts
        let effects = reduce(
            &mut state,
            Action::Realtime(kchat_realtime::RealtimeEvent::Connection(
                kchat_realtime::ConnectionState::Connected,
            )),
        );
        assert!(!state.resync_on_reconnect);
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::RefreshChannels { .. }))
        );
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, Effect::RefreshStatuses { .. }))
        );
        assert!(effects.iter().any(
            |e| matches!(e, Effect::WatchChannel { channel_id, .. } if *channel_id == gen_id)
        ));
        assert!(effects.iter().any(|e| matches!(e, Effect::LoadChannelPosts { channel_id, reset_scroll: false, .. } if *channel_id == gen_id)));
        Ok(())
    }
}
