//! Runtime session bootstrap: initial config hydration, auto-nick lookup, and initial room join.

use kerm_core::BearerToken;
#[cfg(not(test))]
use kerm_tui::NotifyCapabilities;
use tokio::sync::mpsc;

use super::{
    ACTION_CHANNEL_CAPACITY, RuntimeContext,
    effects::{dispatch_effects, init_meet_updates, spawn_profile_nick_lookup},
};
use crate::{
    action::{Action, Effect, reduce},
    config::{ConfigStore, MeetConfig},
    state::AppState,
};

/// Startup options passed from CLI bootstrap into [`super::run`].
#[derive(Debug, Default)]
pub(crate) struct LaunchOptions {
    pub(crate) initial_room: Option<String>,
    pub(crate) subject: Option<String>,
    pub(crate) from_chat: bool,
    pub(crate) initial_jwt: Option<BearerToken>,
    pub(crate) auto_nick_eligible: bool,
}

pub(super) async fn init_runtime_session(
    store: ConfigStore,
    config: MeetConfig,
    (theme_registry, keymap_registry): (kerm_tui::ThemeRegistry, kerm_tui::KeymapRegistry),
    launch: LaunchOptions,
) -> (AppState, RuntimeContext, mpsc::Receiver<Action>) {
    let (tx, rx) = mpsc::channel::<Action>(ACTION_CHANNEL_CAPACITY);
    let mut state = AppState::new(
        kerm_tui::ThemePreset::default(),
        config.nick.clone(),
        config.recent_rooms.clone(),
    );
    state.theme_registry = theme_registry;
    hydrate_terminal_capabilities(&mut state);
    state.apply_theme_name(&config.ui.theme);
    state.keymap_registry = keymap_registry;
    state.apply_keymap_name(&config.tui.keymap);
    let notify_caps = state.notify_caps;
    state.notifications = config.notifications;
    state.preferred_input.clone_from(&config.audio_input);
    state.preferred_output.clone_from(&config.audio_output);
    state.preferred_camera.clone_from(&config.camera_device);
    state.launch.initial_subject = launch.subject;
    state.launch.from_chat = launch.from_chat;
    init_meet_updates(&mut state, &store, config.ui.update_check, &tx);
    let pending_initial_jwt = launch.initial_room.as_ref().and(launch.initial_jwt);
    let mut ctx = RuntimeContext {
        store,
        config,
        notify_caps,
        tx,
        session_generation: state.session_generation,
        voice_generation: state.voice_generation,
        video_muted: state.local_media.video_muted,
        active_session: None,
        active_voice: None,
        local_preview: None,
        pending_initial_jwt,
        #[cfg(test)]
        fake_io: true,
        #[cfg(test)]
        last_connect_jwt: None,
    };
    maybe_spawn_profile_nick_lookup(&ctx, launch.auto_nick_eligible);
    if let Some(room) = launch.initial_room {
        dispatch_initial_room(&mut state, &mut ctx, room).await;
    }
    if let Some(title_effect) = crate::action::sync_window_title(&mut state) {
        dispatch_effects(&mut ctx, vec![title_effect]).await;
    }
    (state, ctx, rx)
}

#[cfg(not(test))]
fn hydrate_terminal_capabilities(state: &mut AppState) {
    state.theme.monochrome = kerm_tui::Theme::env_no_color();
    state.graphics_protocol = kerm_tui::GraphicsProtocol::detect(state.theme.monochrome);
    state.notify_caps = NotifyCapabilities::from_env();
}

#[cfg(test)]
const fn hydrate_terminal_capabilities(_state: &mut AppState) {}

fn maybe_spawn_profile_nick_lookup(ctx: &RuntimeContext, auto_nick_eligible: bool) {
    if !auto_nick_eligible {
        return;
    }
    #[cfg(test)]
    if ctx.fake_io {
        return;
    }
    spawn_profile_nick_lookup(ctx.store.clone(), ctx.tx.clone());
}

async fn dispatch_initial_room(state: &mut AppState, ctx: &mut RuntimeContext, room: String) {
    let effects = reduce(state, Action::JoinRequested(room));
    let initiated = effects.iter().any(|e| {
        matches!(
            e,
            Effect::Connect { .. } | Effect::ResolveMeetingCode { .. }
        )
    });
    if !initiated {
        ctx.pending_initial_jwt = None;
        state.launch.initial_subject = None;
    }
    ctx.voice_generation = state.voice_generation;
    ctx.video_muted = state.local_media.video_muted;
    dispatch_effects(ctx, effects).await;
}
