//! Effect dispatch and Meet/WebRTC session lifecycle helpers for `kerm-meet`.

use kerm_meet_rt::{DisplayName, MeetCommand, MeetEvent, RoomName};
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
        ConfigTaskKind, DeviceEnumKind, persist_meet_config, save_recent_room, spawn_config_task,
        spawn_device_load,
    },
    handles::{disconnect_gracefully, spawn_session_handle},
    media::{send_voice_cmd, start_voice_session, stop_active_voice},
    mock_media::MockMediaHandle,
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
    stop_active_voice(ctx).await;
    if let Some(handle) = ctx.active_session.take() {
        disconnect_gracefully(handle).await;
    }
}

fn spawn_code_resolution(generation: u64, digits: String, tx: mpsc::Sender<Action>) {
    tokio::spawn(async move {
        let result = match kerm_meet_rt::resolve_meeting_code(&digits).await {
            Ok(room) => Ok(room),
            Err(kerm_meet_rt::CodeResolveError::NotFound) => {
                Err(t!("error.code_not_found").into_owned())
            }
            Err(kerm_meet_rt::CodeResolveError::Transport(detail)) => {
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
            dispatch_code_resolution(ctx, generation, digits);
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
            dispatch_device_load(ctx, DeviceEnumKind::Audio, generation);
        }
        Effect::LoadCameraDevices { generation } => {
            dispatch_device_load(ctx, DeviceEnumKind::Camera, generation);
        }
        Effect::Notify { .. } | Effect::SetWindowTitle(_) => {
            dispatch_notify_or_title_effect(ctx, effect);
        }
        Effect::Redraw => {}
        other => dispatch_config_effect(ctx, other),
    }
}

fn dispatch_device_load(ctx: &RuntimeContext, kind: DeviceEnumKind, generation: u64) {
    #[cfg(test)]
    if ctx.fake_io {
        return;
    }
    spawn_device_load(
        kind,
        generation,
        ctx.tx.clone(),
        ctx.endpoints.is_overridden(),
    );
}

fn dispatch_code_resolution(ctx: &RuntimeContext, generation: u64, digits: String) {
    #[cfg(test)]
    if ctx.fake_io {
        return;
    }
    if ctx.endpoints.is_overridden() {
        tracing::info!(
            generation,
            "remote meeting code resolution disabled in loopback mode"
        );
        let action = Action::MeetingCodeResolved {
            generation,
            result: Err(t!("error.code_not_found").into_owned()),
        };
        if let Err(err) = ctx.tx.try_send(action) {
            tracing::debug!(error = %err, "failed to deliver loopback code resolution error to UI");
        }
        return;
    }
    spawn_code_resolution(generation, digits, ctx.tx.clone());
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
        Effect::SaveTheme { name, auto } => {
            persist_ui_pref(ctx, "theme", |ui| {
                ui.theme.clone_from(&name);
                ui.theme_auto = auto;
            });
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
        Effect::SaveThemeAuto(auto) => {
            persist_ui_pref(ctx, "theme_auto", |ui| ui.theme_auto = auto);
        }
        Effect::SaveUpdateCheck(freq) => {
            persist_ui_pref(ctx, "update_check", |ui| ui.update_check = freq);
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
            let progress = ctx.progress.begin_indeterminate();
            let path = UiConfigStore::kerm_paths(&ctx.store).update_state_path();
            kerm_core::update::spawn_install_update(
                ("kerm-meet", env!("CARGO_PKG_VERSION")),
                path,
                release,
                ctx.tx.clone(),
                move |ev| {
                    drop(progress);
                    Action::Update(ev)
                },
            );
        }
        _ => {}
    }
}

fn persist_ui_pref(
    ctx: &mut RuntimeContext,
    label: &'static str,
    mutate: impl Fn(&mut kerm_tui::UiPreferences),
) {
    mutate(&mut ctx.config.ui);
    let res = ctx.store.update_ui_preferences(mutate);
    apply_persisted_preference(&mut ctx.config.ui, label, res);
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
    let mut session_cfg = ctx.endpoints.build_session_config(room, nick);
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
    if ctx.endpoints.is_overridden() {
        ctx.mock_media = Some(MockMediaHandle::spawn(
            ctx.voice_generation,
            ctx.mock_video_dir.clone(),
            ctx.tx.clone(),
        ));
    }
}
