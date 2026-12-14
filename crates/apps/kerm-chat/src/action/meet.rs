//! `/meet` slash-command parsing, TEA state transitions, and post-call refresh effects.

use kerm_chat_api::{BearerToken, PostPageCursor, Subdomain};
use rust_i18n::t;
use uuid::Uuid;

use super::{Effect, PostLoadParams, QueryEffect};
use crate::state::{AppState, ChannelEntry};

/// Launch parameters for spawning `kerm-meet` (or falling back to the system browser).
///
/// `jwt` is stored as a [`BearerToken`] so [`std::fmt::Debug`] never leaks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MeetLaunchRequest {
    /// Target room URL or 10-digit meeting code passed to `kerm-meet`.
    pub(crate) target: String,
    /// Ephemeral kMeet JWT passed strictly via `KERM_MEET_JWT` env var (never in CLI args or URL).
    pub(crate) jwt: Option<BearerToken>,
    /// Human-readable room/channel title passed via `--subject`.
    pub(crate) subject: Option<String>,
    /// Current user display name passed via `--nick`.
    pub(crate) nick: Option<String>,
    /// When `true` (`/meet web`), open the clean `https://` URL directly in the system browser.
    pub(crate) web_only: bool,
}

/// Asynchronous conference API and child-process launch effects for `/meet`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum MeetEffect {
    /// List active conferences and answer an existing call or start a new one on `channel_id`.
    StartOrJoin {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
        subject: Option<String>,
        nick: Option<String>,
        web_only: bool,
    },
    /// Resolve `@username`, open/create the DM channel, then start or answer a conference on it.
    StartOrJoinDm {
        generation: u64,
        subdomain: Subdomain,
        team_id: Uuid,
        my_user_id: Uuid,
        username: String,
        nick: Option<String>,
    },
    /// Cancel the active conference in `channel_id`.
    Cancel {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
    },
    /// Decline the incoming conference in `channel_id`.
    Decline {
        generation: u64,
        subdomain: Subdomain,
        channel_id: Uuid,
    },
    /// Suspend TUI and spawn `kerm-meet` (or open clean browser URL on fallback / `web_only`).
    Launch(MeetLaunchRequest),
}

/// Inbound TEA actions produced by async `/meet` API and child-process tasks.
#[derive(Debug)]
pub(crate) enum MeetAction {
    /// Conference credentials or direct launch parameters are ready to execute.
    Ready {
        generation: u64,
        request: MeetLaunchRequest,
    },
    /// Informational or error status notice from `/meet` (decline, cancel, fallback, API error).
    Notice {
        generation: u64,
        is_error: bool,
        message: String,
    },
    /// `kerm-meet` child process exited and the `kerm-chat` TUI has resumed.
    Exited { error: Option<String> },
}

/// Executes `/meet [target|web|decline|cancel]`.
pub(super) fn cmd_meet(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    let nick = state.me.as_ref().map(|m| m.display_label().to_owned());
    let Some(raw) = arg.map(str::trim).filter(|s| !s.is_empty()) else {
        return start_or_join_active_channel(state, nick, false);
    };

    if raw.eq_ignore_ascii_case("web") {
        return start_or_join_active_channel(state, nick, true);
    }
    if raw.eq_ignore_ascii_case("decline") {
        return cancel_or_decline_active_channel(state, false);
    }
    if raw.eq_ignore_ascii_case("cancel") {
        return cancel_or_decline_active_channel(state, true);
    }
    if let Some(user_raw) = raw.strip_prefix('@') {
        return start_or_join_dm_user(state, user_raw, nick);
    }
    if is_ten_digit_code(raw) || is_https_url(raw) {
        return vec![Effect::Meet(MeetEffect::Launch(MeetLaunchRequest {
            target: raw.to_owned(),
            jwt: None,
            subject: None,
            nick,
            web_only: false,
        }))];
    }

    state.set_error(t!("meet.usage").into_owned());
    Vec::new()
}

fn start_or_join_active_channel(
    state: &mut AppState,
    nick: Option<String>,
    web_only: bool,
) -> Vec<Effect> {
    let (Some(channel_id), Some(server)) = (state.active_channel_id, state.active_server()) else {
        state.set_error(t!("meet.no_active_channel").into_owned());
        return Vec::new();
    };
    let subject = state.active_channel().map(ChannelEntry::display_target);
    let subdomain = server.name.clone();
    state.set_info(t!("meet.starting").into_owned());
    vec![Effect::Meet(MeetEffect::StartOrJoin {
        generation: state.workspace_generation,
        subdomain,
        channel_id,
        subject,
        nick,
        web_only,
    })]
}

fn cancel_or_decline_active_channel(state: &mut AppState, cancel: bool) -> Vec<Effect> {
    let (Some(channel_id), Some(server)) = (state.active_channel_id, state.active_server()) else {
        state.set_error(t!("meet.no_active_channel").into_owned());
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let generation = state.workspace_generation;
    let effect = if cancel {
        MeetEffect::Cancel {
            generation,
            subdomain,
            channel_id,
        }
    } else {
        MeetEffect::Decline {
            generation,
            subdomain,
            channel_id,
        }
    };
    vec![Effect::Meet(effect)]
}

fn start_or_join_dm_user(
    state: &mut AppState,
    raw_username: &str,
    nick: Option<String>,
) -> Vec<Effect> {
    let username = raw_username.trim();
    if username.is_empty() || username.contains(char::is_whitespace) {
        state.set_error(t!("meet.usage").into_owned());
        return Vec::new();
    }
    let Some(server) = state.active_server() else {
        state.set_error(t!("meet.no_active_channel").into_owned());
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let generation = state.workspace_generation;

    if let Some(user_id) = state.find_exact_cached_user(username)
        && let Some(dm_id) = state.existing_dm_for_user(user_id)
    {
        let subject = state
            .channel_entries
            .iter()
            .find(|e| e.channel.id == dm_id)
            .map(ChannelEntry::display_target)
            .or_else(|| Some(format!("@{username}")));
        state.set_info(t!("meet.starting").into_owned());
        return vec![Effect::Meet(MeetEffect::StartOrJoin {
            generation,
            subdomain,
            channel_id: dm_id,
            subject,
            nick,
            web_only: false,
        })];
    }
    let Some(my_user_id) = state.me.as_ref().map(|m| m.id) else {
        state.set_error(t!("meet.no_active_channel").into_owned());
        return Vec::new();
    };
    state.set_info(t!("meet.starting").into_owned());
    vec![Effect::Meet(MeetEffect::StartOrJoinDm {
        generation,
        subdomain,
        team_id,
        my_user_id,
        username: username.to_owned(),
        nick,
    })]
}

/// Applies an inbound [`MeetAction`] to [`AppState`] and emits follow-up effects.
pub(super) fn reduce_meet(state: &mut AppState, action: MeetAction) -> Vec<Effect> {
    match action {
        MeetAction::Ready {
            generation,
            request,
        } => {
            if generation != state.workspace_generation {
                return Vec::new();
            }
            state.clear_banner();
            vec![Effect::Meet(MeetEffect::Launch(request))]
        }
        MeetAction::Notice {
            generation,
            is_error,
            message,
        } => {
            if generation != state.workspace_generation {
                return Vec::new();
            }
            if is_error {
                state.set_error(message);
            } else {
                state.set_info(message);
            }
            Vec::new()
        }
        MeetAction::Exited { error } => handle_meet_exited(state, error),
    }
}

fn handle_meet_exited(state: &mut AppState, error: Option<String>) -> Vec<Effect> {
    if let Some(msg) = error {
        state.set_error(msg);
    } else {
        state.clear_banner();
    }
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let generation = state.workspace_generation;
    let mut effects = vec![Effect::Query(QueryEffect::RefreshChannels {
        generation,
        subdomain: subdomain.clone(),
        team_id,
    })];
    if let Some(channel_id) = state.active_channel_id {
        let request_id = state.next_posts_request_id();
        effects.push(Effect::Query(QueryEffect::LoadChannelPosts(
            PostLoadParams {
                generation,
                subdomain,
                channel_id,
                cursor: PostPageCursor::Latest,
                request_id,
                reset_scroll: false,
            },
        )));
    }
    effects
}

/// Returns `true` if `raw` is a 10-digit kMeet conference code (with optional spaces/hyphens).
pub(crate) fn is_ten_digit_code(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty()
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'-' || b == b' ')
        && trimmed.bytes().filter(u8::is_ascii_digit).count() == 10
}

/// Returns `true` if `raw` parses as an `https://` URL with a host.
pub(crate) fn is_https_url(raw: &str) -> bool {
    kerm_chat_api::Url::parse(raw.trim())
        .is_ok_and(|url| url.scheme() == "https" && url.host_str().is_some())
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::Subdomain;
    use kerm_tui::ThemeRegistry;
    use uuid::Uuid;

    use super::{MeetAction, MeetEffect, MeetLaunchRequest, is_https_url, is_ten_digit_code};
    use crate::{
        action::{Action, Effect, QueryEffect, reduce},
        command::{CompletionContext, ParsedInput, SlashCommand, complete_slash, parse_input},
        state::AppState,
    };

    #[test]
    fn recognizes_ten_digit_codes_and_https_urls() {
        assert!(is_ten_digit_code("123-4567-890"));
        assert!(is_ten_digit_code("1234567890"));
        assert!(!is_ten_digit_code("123456789"));
        assert!(!is_ten_digit_code("room-1234567890"));

        assert!(is_https_url("https://kmeet.infomaniak.com/standup"));
        assert!(!is_https_url("http://kmeet.infomaniak.com/standup"));
        assert!(!is_https_url("javascript:alert(1)"));
    }

    #[test]
    fn parses_and_autocompletes_meet_subcommands_and_users() {
        assert_eq!(
            parse_input("/meet"),
            ParsedInput::Command(SlashCommand::Meet(None))
        );
        assert_eq!(
            parse_input("/meet web"),
            ParsedInput::Command(SlashCommand::Meet(Some("web".to_owned())))
        );
        assert_eq!(
            parse_input("/meet @alice"),
            ParsedInput::Command(SlashCommand::Meet(Some("@alice".to_owned())))
        );

        let dm_users = vec!["alice".to_owned(), "bob".to_owned()];
        let themes = ThemeRegistry::builtin();
        let ctx = CompletionContext {
            channels: &[],
            dm_users: &dm_users,
            categories: &[],
            workspaces: &[],
            themes: &themes,
        };
        let sub = complete_slash("/meet w", &ctx);
        assert!(sub.iter().any(|c| c.insert == "/meet web"));
        let at = complete_slash("/meet @al", &ctx);
        assert!(at.iter().any(|c| c.insert == "/meet @alice"));
    }

    #[test]
    fn meet_direct_code_and_ready_fencing_emit_launch() {
        let mut state = AppState::new(kerm_tui::ThemePreset::default());
        let fx = super::cmd_meet(&mut state, Some("123-4567-890"));
        assert_eq!(
            fx,
            vec![Effect::Meet(MeetEffect::Launch(MeetLaunchRequest {
                target: "123-4567-890".to_owned(),
                jwt: None,
                subject: None,
                nick: None,
                web_only: false,
            }))]
        );

        let req = MeetLaunchRequest {
            target: "https://kmeet.infomaniak.com/room-1".to_owned(),
            jwt: None,
            subject: Some("#general".to_owned()),
            nick: Some("alice".to_owned()),
            web_only: false,
        };
        let generation = state.workspace_generation;
        let ignored = reduce(
            &mut state,
            Action::Meet(MeetAction::Ready {
                generation: generation + 1,
                request: req.clone(),
            }),
        );
        assert_eq!(ignored, Vec::new());
        assert_eq!(
            reduce(
                &mut state,
                Action::Meet(MeetAction::Ready {
                    generation,
                    request: req.clone(),
                }),
            ),
            vec![Effect::Meet(MeetEffect::Launch(req))]
        );
    }

    #[test]
    fn meet_exited_refreshes_channels_and_active_channel_posts()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut state = AppState::new(kerm_tui::ThemePreset::default());
        let chan_id = Uuid::from_u128(42);
        let team_id = Uuid::from_u128(7);
        state.servers = vec![serde_json::from_value(serde_json::json!({
            "id": team_id,
            "name": "acme",
            "display_name": "Acme",
            "user_id": 1,
            "role": "member"
        }))?];
        state.active_server_idx = 0;
        state.active_channel_id = Some(chan_id);
        let exit_fx = reduce(&mut state, Action::Meet(MeetAction::Exited { error: None }));
        let expected_sub = Subdomain::parse("acme")?;
        assert!(exit_fx.iter().any(|e| matches!(
            e,
            Effect::Query(QueryEffect::RefreshChannels { subdomain, .. }) if *subdomain == expected_sub
        )));
        assert!(exit_fx.iter().any(|e| matches!(
            e,
            Effect::Query(QueryEffect::LoadChannelPosts(p)) if p.channel_id == chan_id
        )));
        Ok(())
    }

    #[test]
    fn meet_dm_requires_exact_username_match_and_does_not_ring_fuzzy_colleague()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut state = AppState::new(kerm_tui::ThemePreset::default());
        let team_id = Uuid::from_u128(7);
        let me_id = Uuid::from_u128(100);
        let colleague_id = Uuid::from_u128(200);
        let colleague_dm_id = Uuid::from_u128(300);

        state.servers = vec![serde_json::from_value(serde_json::json!({
            "id": team_id, "name": "acme", "display_name": "Acme", "user_id": 1, "role": "member"
        }))?];
        state.active_server_idx = 0;
        state.me = Some(serde_json::from_value(serde_json::json!({
            "id": me_id, "user_id": 1, "username": "me"
        }))?);
        let colleague: kerm_chat_api::models::user::User = serde_json::from_value(
            serde_json::json!({ "id": colleague_id, "username": "alice-martin", "delete_at": 0 }),
        )?;
        state.users.insert(colleague_id, colleague);
        state.channels = vec![serde_json::from_value(serde_json::json!({
            "id": colleague_dm_id,
            "type": "D",
            "display_name": "",
            "name": format!("{me_id}__{colleague_id}")
        }))?];
        state.rebuild_sidebar();

        // Fuzzy DM exists for `alice-martin`, but `/meet @alice` must NOT ring `alice-martin`.
        let fx = super::cmd_meet(&mut state, Some("@alice"));
        assert!(matches!(
            fx.as_slice(),
            [Effect::Meet(MeetEffect::StartOrJoinDm { username, .. })] if username == "alice"
        ));

        // Exact username match (`@alice-martin`) uses the existing DM directly.
        let exact_fx = super::cmd_meet(&mut state, Some("@alice-martin"));
        assert!(matches!(
            exact_fx.as_slice(),
            [Effect::Meet(MeetEffect::StartOrJoin { channel_id, .. })] if *channel_id == colleague_dm_id
        ));
        Ok(())
    }
}
