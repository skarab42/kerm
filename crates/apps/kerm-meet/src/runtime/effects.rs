//! Effect dispatch and Meet/WebRTC session lifecycle helpers for `kerm-meet`.

use kerm_meet_rt::{DisplayName, MeetCommand, MeetEvent, MeetSessionConfig, RoomName};
use kerm_tui::{
    TuiConfigStore, UiConfigStore, apply_persisted_preference, apply_window_title,
    dispatch_notification,
};
use rust_i18n::t;
use tokio::sync::mpsc::{self, error::TrySendError};
use tracing::warn;

use super::{
    RuntimeContext,
    devices::{
        ConfigTaskKind, persist_meet_config, save_recent_room, spawn_camera_enumeration,
        spawn_config_task, spawn_device_enumeration,
    },
    handles::{disconnect_gracefully, spawn_session_handle, stop_voice_gracefully},
    media::{send_voice_cmd, start_voice_session, stop_active_voice, stop_local_preview},
};
use crate::{
    action::{Action, Effect},
    config::ConfigStore,
    state::{AppState, Overlay},
};

pub(super) fn init_meet_updates(
    state: &mut AppState,
    store: &ConfigStore,
    freq: kerm_core::UpdateCheckFrequency,
    tx: &mpsc::Sender<Action>,
) {
    state.update_check = freq;
    let path = UiConfigStore::kerm_paths(store).update_state_path();
    if let Some(changelog) =
        kerm_core::update::take_startup_changelog(&path, env!("CARGO_PKG_VERSION"))
    {
        state.overlay = Overlay::WhatsNew(kerm_tui::WhatsNewModalState::new(
            changelog.version,
            changelog.body,
        ));
    }
    kerm_core::update::spawn_passive_update_check(
        ("kerm-meet", env!("CARGO_PKG_VERSION")),
        path,
        freq,
        tx.clone(),
        Action::Update,
    );
}

pub(super) async fn shutdown_sessions(ctx: &mut RuntimeContext) {
    ctx.pending_initial_jwt = None;
    stop_local_preview(ctx).await;
    if let Some(voice) = ctx.active_voice.take() {
        stop_voice_gracefully(voice).await;
    }
    if let Some(handle) = ctx.active_session.take() {
        disconnect_gracefully(handle).await;
    }
}

pub(super) fn spawn_profile_nick_lookup(store: ConfigStore, tx: mpsc::Sender<Action>) {
    tokio::spawn(async move {
        let token =
            tokio::task::spawn_blocking(move || crate::meet_api::load_profile_token(&store))
                .await
                .inspect_err(|err| {
                    tracing::debug!(error = %err, "profile token lookup task failed");
                })
                .ok()
                .flatten();
        let Some(token) = token else {
            return;
        };
        if let Some(nick) = crate::meet_api::fetch_profile_display_name(&token).await
            && let Err(err) = tx.send(Action::ProfileNickLoaded(nick)).await
        {
            tracing::debug!(error = %err, "failed to deliver profile auto-nick to UI");
        }
    });
}

fn spawn_code_resolution(generation: u64, digits: String, tx: mpsc::Sender<Action>) {
    tokio::spawn(async move {
        let result = match crate::meet_api::resolve_meeting_code(&digits).await {
            Ok(room) => Ok(room),
            Err(crate::meet_api::CodeResolveError::NotFound) => {
                Err(t!("error.code_not_found").into_owned())
            }
            Err(crate::meet_api::CodeResolveError::Transport(detail)) => {
                Err(t!("error.code_resolve_failed", detail = detail).into_owned())
            }
        };
        if let Err(err) = tx
            .send(Action::MeetingCodeResolved { generation, result })
            .await
        {
            tracing::debug!(error = %err, "failed to deliver meeting code resolution to UI");
        }
    });
}

pub(super) async fn dispatch_effects(ctx: &mut RuntimeContext, effects: Vec<Effect>) {
    for effect in effects {
        dispatch_one_effect(ctx, effect).await;
    }
}

async fn dispatch_one_effect(ctx: &mut RuntimeContext, effect: Effect) {
    match effect {
        Effect::Connect {
            generation,
            room,
            nick,
        } => start_meet_session(ctx, generation, room, nick).await,
        Effect::ResolveMeetingCode { generation, digits } => {
            #[cfg(test)]
            if ctx.fake_io {
                return;
            }
            spawn_code_resolution(generation, digits, ctx.tx.clone());
        }
        Effect::ClearPendingJwt => ctx.pending_initial_jwt = None,
        Effect::SendMeetCommand(cmd) => send_meet_cmd(ctx, cmd),
        Effect::DisconnectSession => shutdown_sessions(ctx).await,
        Effect::StartVoice { generation, config } => {
            start_voice_session(ctx, generation, *config).await;
        }
        Effect::SendVoiceCommand(cmd) => send_voice_cmd(ctx, cmd).await,
        Effect::StopVoice => stop_active_voice(ctx).await,
        Effect::LoadAudioDevices { generation } => {
            #[cfg(test)]
            if ctx.fake_io {
                return;
            }
            spawn_device_enumeration(generation, ctx.tx.clone());
        }
        Effect::LoadCameraDevices { generation } => {
            #[cfg(test)]
            if ctx.fake_io {
                return;
            }
            spawn_camera_enumeration(generation, ctx.tx.clone());
        }
        Effect::Notify { .. } | Effect::SetWindowTitle(_) => {
            dispatch_notify_or_title_effect(ctx, effect);
        }
        Effect::Redraw => {}
        other => dispatch_config_effect(ctx, other),
    }
}

fn dispatch_notify_or_title_effect(ctx: &RuntimeContext, effect: Effect) {
    #[cfg(test)]
    if ctx.fake_io {
        return;
    }
    match effect {
        Effect::Notify {
            title,
            body,
            desktop,
            bell,
        } => dispatch_notification(ctx.notify_caps, &title, &body, desktop, bell),
        Effect::SetWindowTitle(title) => apply_window_title(&title),
        _ => {}
    }
}

fn dispatch_config_effect(ctx: &mut RuntimeContext, effect: Effect) {
    match effect {
        Effect::RecordRecentRoom { room, nick } => {
            save_recent_room(&ctx.store, &mut ctx.config, &room, nick);
        }
        Effect::SaveAudioDevices { input, output } => {
            persist_meet_config(&ctx.store, &mut ctx.config, "audio devices", |cfg| {
                cfg.audio_input = input;
                cfg.audio_output = output;
            });
        }
        Effect::SaveCameraDevice(camera) => {
            persist_meet_config(&ctx.store, &mut ctx.config, "camera device", |cfg| {
                cfg.camera_device = camera;
            });
        }
        Effect::SaveTheme(name) => {
            ctx.config.ui.theme.clone_from(&name);
            let res = ctx.store.update_ui_preferences(|ui| ui.theme = name);
            apply_persisted_preference(&mut ctx.config.ui, "theme", res);
        }
        Effect::CreateTheme { name, source } => {
            spawn_config(ctx, ConfigTaskKind::CreateTheme { name, source });
        }
        Effect::EditTheme { name } => spawn_config(ctx, ConfigTaskKind::EditTheme { name }),
        Effect::ReloadThemes => spawn_config(ctx, ConfigTaskKind::ReloadThemes),
        Effect::SaveKeymap(name) => {
            ctx.config.tui.keymap.clone_from(&name);
            let res = ctx.store.update_tui_preferences(|tui| tui.keymap = name);
            apply_persisted_preference(&mut ctx.config.tui, "keymap", res);
        }
        Effect::CreateKeymap {
            name,
            base,
            source_overrides,
        } => spawn_config(
            ctx,
            ConfigTaskKind::CreateKeymap {
                name,
                base,
                source_overrides,
            },
        ),
        Effect::EditKeymap { name } => spawn_config(ctx, ConfigTaskKind::EditKeymap { name }),
        Effect::UpdateKeymap { name } => spawn_config(ctx, ConfigTaskKind::UpdateKeymap { name }),
        Effect::ReloadKeymaps => spawn_config(ctx, ConfigTaskKind::ReloadKeymaps),
        other => dispatch_update_effect(ctx, other),
    }
}

fn dispatch_update_effect(ctx: &mut RuntimeContext, effect: Effect) {
    match effect {
        Effect::SaveNotifications(notifications) => {
            persist_meet_config(&ctx.store, &mut ctx.config, "notifications", |cfg| {
                cfg.notifications = notifications;
            });
        }
        Effect::SaveUpdateCheck(freq) => {
            ctx.config.ui.update_check = freq;
            let res = ctx.store.update_ui_preferences(|ui| ui.update_check = freq);
            apply_persisted_preference(&mut ctx.config.ui, "update_check", res);
        }
        Effect::CheckForUpdate => {
            #[cfg(test)]
            if ctx.fake_io {
                return;
            }
            let path = UiConfigStore::kerm_paths(&ctx.store).update_state_path();
            kerm_core::update::spawn_manual_update_check(
                ("kerm-meet", env!("CARGO_PKG_VERSION")),
                path,
                ctx.tx.clone(),
                Action::Update,
            );
        }
        Effect::InstallUpdate(release) => {
            #[cfg(test)]
            if ctx.fake_io {
                return;
            }
            let path = UiConfigStore::kerm_paths(&ctx.store).update_state_path();
            kerm_core::update::spawn_install_update(
                ("kerm-meet", env!("CARGO_PKG_VERSION")),
                path,
                release,
                ctx.tx.clone(),
                Action::Update,
            );
        }
        _ => {}
    }
}

fn spawn_config(ctx: &RuntimeContext, kind: ConfigTaskKind) {
    spawn_config_task(&ctx.store, ctx.tx.clone(), kind);
}

fn send_meet_cmd(ctx: &RuntimeContext, cmd: MeetCommand) {
    let Some(handle) = &ctx.active_session else {
        if let MeetCommand::SendChat(body) = cmd {
            warn!("cannot send Meet chat message without an active session");
            report_chat_send_failure(
                ctx,
                body,
                t!("error.message_send_disconnected").into_owned(),
            );
        }
        return;
    };
    if let Err(err) = handle.cmd_tx.try_send(cmd) {
        warn!(error = %err, "failed to enqueue Meet signaling command");
        let (body, reason) = match err {
            TrySendError::Full(MeetCommand::SendChat(body)) => {
                (body, t!("error.message_send_queue_full").into_owned())
            }
            TrySendError::Closed(MeetCommand::SendChat(body)) => {
                (body, t!("error.message_send_disconnected").into_owned())
            }
            TrySendError::Full(_) | TrySendError::Closed(_) => return,
        };
        report_chat_send_failure(ctx, body, reason);
    }
}

fn report_chat_send_failure(ctx: &RuntimeContext, body: String, reason: String) {
    let action = Action::Meet {
        generation: ctx.session_generation,
        event: MeetEvent::MessageSendFailed {
            body: Some(body),
            reason,
        },
    };
    if let Err(err) = ctx.tx.try_send(action) {
        warn!(error = %err, "failed to forward Meet chat send failure to UI");
    }
}

async fn start_meet_session(
    ctx: &mut RuntimeContext,
    generation: u64,
    room: RoomName,
    nick: DisplayName,
) {
    let jwt = ctx.pending_initial_jwt.take();
    shutdown_sessions(ctx).await;

    ctx.session_generation = generation;
    let mut session_cfg = MeetSessionConfig::production(room, nick);
    session_cfg.jwt = jwt.map(|t| t.expose_secret().to_owned());
    #[cfg(test)]
    if ctx.fake_io {
        ctx.last_connect_jwt.clone_from(&session_cfg.jwt);
        ctx.active_session = Some(super::handles::spawn_fake_session_handle(
            generation,
            ctx.tx.clone(),
        ));
        return;
    }
    ctx.active_session = Some(spawn_session_handle(
        session_cfg,
        generation,
        ctx.tx.clone(),
    ));
}
