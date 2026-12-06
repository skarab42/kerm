//! TEA actions, declarative effects, and pure reducer.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kchat_api::{
    BearerToken, Subdomain,
    models::{
        channel::{Channel, ChannelCategory, ChannelMember},
        post::PostList,
        server::Server,
        user::{CurrentUser, PresenceState, User},
    },
};
use rust_i18n::t;
use uuid::Uuid;

use crate::state::{AppState, FocusPane, LoadStatus, OnboardingState, Screen};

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
        posts: PostList,
        users: Vec<User>,
    },
    AuthFailed {
        reason: String,
        env_path_display: String,
    },
    ApiError(String),
}

/// Side effects requested by [`reduce`] and executed by the async runtime.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    ConnectWithToken {
        raw_token: String,
        save_token: bool,
    },
    LoadChannelPosts {
        subdomain: Subdomain,
        channel_id: Uuid,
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
            posts,
            users,
        } => {
            state.apply_post_list(channel_id, &posts, users);
            Vec::new()
        }
        Action::AuthFailed {
            reason,
            env_path_display,
        } => handle_auth_failed(state, reason, env_path_display),
        Action::ApiError(message) => {
            state.load_status = LoadStatus::Ready;
            state.error_banner = Some(message);
            Vec::new()
        }
    }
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
        }
        Screen::Chat => {
            state.screen = Screen::Onboarding(Box::new(OnboardingState::new(
                env_path_display,
                Some(reason),
            )));
        }
    }
    Vec::new()
}

fn handle_paste(state: &mut AppState, text: &str) -> Vec<Effect> {
    if let Screen::Onboarding(onboarding) = &mut state.screen
        && !onboarding.verifying
    {
        let cleaned: String = text.chars().filter(|c| !c.is_control()).collect();
        onboarding.token_input.push_str(cleaned.trim());
        onboarding.error = None;
    }
    Vec::new()
}

fn apply_workspace(state: &mut AppState, snapshot: WorkspaceSnapshot) -> Vec<Effect> {
    state.screen = Screen::Chat;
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

    open_selected_channel(state)
}

fn handle_key(state: &mut AppState, key: KeyEvent) -> Vec<Effect> {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        state.should_quit = true;
        return Vec::new();
    }

    if matches!(state.screen, Screen::Onboarding(_)) {
        return handle_onboarding_key(state, key);
    }

    if key.modifiers.contains(KeyModifiers::ALT) {
        return handle_alt_key(state, key.code);
    }

    match key.code {
        KeyCode::Esc if state.error_banner.is_some() => {
            state.error_banner = None;
            Vec::new()
        }
        KeyCode::Tab | KeyCode::BackTab => {
            state.cycle_focus();
            Vec::new()
        }
        KeyCode::Char('q') if state.focus == FocusPane::Sidebar => {
            state.should_quit = true;
            Vec::new()
        }
        _ => match state.focus {
            FocusPane::Sidebar => handle_sidebar_key(state, key.code),
            FocusPane::Messages => handle_messages_key(state, key.code),
        },
    }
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
    let raw = onboarding.token_input.trim().to_owned();
    if BearerToken::parse(&raw).is_err() {
        onboarding.error = Some(t!("error.invalid_token").into_owned());
        return Vec::new();
    }

    onboarding.verifying = true;
    onboarding.error = None;
    vec![Effect::ConnectWithToken {
        raw_token: raw,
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
            state.focus = FocusPane::Messages;
            effects
        }
        _ => Vec::new(),
    }
}

const fn handle_messages_key(state: &mut AppState, code: KeyCode) -> Vec<Effect> {
    match code {
        KeyCode::Up | KeyCode::Char('k') => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_add(1);
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_sub(1);
        }
        KeyCode::PageUp => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_add(10);
        }
        KeyCode::PageDown => {
            state.scroll_from_bottom = state.scroll_from_bottom.saturating_sub(10);
        }
        KeyCode::End | KeyCode::Char('G') => {
            state.scroll_from_bottom = 0;
        }
        _ => {}
    }
    Vec::new()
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
    state.has_limitation = false;
    state.scroll_from_bottom = 0;
    state.load_status = LoadStatus::LoadingMessages;
    state.error_banner = None;

    vec![Effect::LoadChannelPosts {
        subdomain,
        channel_id,
    }]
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
    fn tab_cycles_focus_between_sidebar_and_messages() {
        let mut state = AppState::new(Theme::from_preset(ThemePreset::Charm));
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
        assert_eq!(state.focus, FocusPane::Sidebar);
    }

    #[test]
    fn onboarding_paste_and_enter_emits_connect_effect() {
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
        assert_eq!(
            effects,
            vec![Effect::ConnectWithToken {
                raw_token: "ik_test_token_123".to_owned(),
                save_token: true,
            }]
        );
        assert!(matches!(state.screen, Screen::Onboarding(ref s) if s.verifying));
    }
}
