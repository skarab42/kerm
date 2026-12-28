//! Config persistence, UI preference updates, and blocking theme/keymap file tasks.

use kerm_chat_api::Subdomain;
use kerm_chat_core::config::NotificationConfig;
use kerm_tui::{
    KeymapFile, KeymapFileOutcome, KeymapPreset, KeymapRegistry, TerminalSession, ThemeFileOutcome,
    ThemePalette, ThemeRegistry, TuiConfigStore, UiConfigStore, apply_persisted_preference,
    create_and_open_keymap_file, create_and_open_theme_file, open_existing_keymap_file,
    open_existing_theme_file, update_keymap_file,
};
use tracing::warn;

use super::{RuntimeContext, send_action};
use crate::action::{Action, SessionEffect, WorkspaceAction};

pub(super) fn dispatch_preference_or_notify_effect(
    session: Option<&mut TerminalSession>,
    ctx: &mut RuntimeContext,
    effect: SessionEffect,
) {
    match effect {
        SessionEffect::SaveWorkspacePreference(subdomain) => {
            save_workspace_preference(ctx, &subdomain);
        }
        SessionEffect::SaveTheme { name, auto } => handle_save_theme(ctx, name, auto),
        SessionEffect::SaveThemeAuto(auto) => handle_save_theme_auto(ctx, auto),
        SessionEffect::CreateTheme { name, source } => handle_theme_file(ctx, name, Some(source)),
        SessionEffect::EditTheme { name } => handle_theme_file(ctx, name, None),
        SessionEffect::ReloadThemes => handle_reload_config(ctx, true),
        SessionEffect::SaveKeymap(name) => handle_save_keymap(ctx, name),
        SessionEffect::CreateKeymap {
            name,
            base,
            source_overrides,
        } => handle_create_keymap(ctx, name, base, source_overrides),
        SessionEffect::EditKeymap { name } => handle_edit_keymap(ctx, name),
        SessionEffect::UpdateKeymap { name } => handle_update_keymap(ctx, name),
        SessionEffect::ReloadKeymaps => handle_reload_config(ctx, false),
        SessionEffect::SetMouseCapture(enabled) => {
            handle_set_mouse_capture(session, ctx, enabled);
        }
        SessionEffect::SaveCommandHistory(commands) => handle_save_command_history(ctx, &commands),
        SessionEffect::SaveNotifications(notifications) => {
            handle_save_notifications(ctx, notifications);
        }
        SessionEffect::SaveUpdateCheck(_)
        | SessionEffect::CheckForUpdate
        | SessionEffect::InstallUpdate(_)
        | SessionEffect::Notify { .. }
        | SessionEffect::SetWindowTitle(_) => dispatch_update_or_notify_effect(ctx, effect),
        SessionEffect::Redraw
        | SessionEffect::ConnectWithToken { .. }
        | SessionEffect::StartRealtime { .. }
        | SessionEffect::StopRealtime
        | SessionEffect::WakeRealtime
        | SessionEffect::Logout { .. }
        | SessionEffect::WatchChannel { .. }
        | SessionEffect::SendTyping { .. }
        | SessionEffect::SwitchWorkspace { .. }
        | SessionEffect::JoinChannel { .. }
        | SessionEffect::CreateChannel { .. }
        | SessionEffect::PatchChannel { .. }
        | SessionEffect::ArchiveChannel { .. }
        | SessionEffect::RestoreChannel { .. }
        | SessionEffect::UpdateChannelPrivacy { .. } => {}
    }
}

pub(super) fn handle_save_command_history(ctx: &RuntimeContext, commands: &[String]) {
    if let Err(err) = ctx
        .store
        .save_command_history(commands, crate::command::is_persistable_command)
    {
        warn!("failed to persist command history: {err}");
    }
}

pub(super) fn handle_save_notifications(
    ctx: &mut RuntimeContext,
    notifications: NotificationConfig,
) {
    ctx.user_config.notifications = notifications;
    persist_service_preferences(ctx, "notifications");
}

pub(super) fn handle_save_update_check(
    ctx: &mut RuntimeContext,
    freq: kerm_core::UpdateCheckFrequency,
) {
    ctx.user_config.ui.update_check = freq;
    let res = ctx.store.update_ui_preferences(|ui| ui.update_check = freq);
    apply_persisted_preference(&mut ctx.user_config.ui, "update_check", res);
}

pub(super) fn save_workspace_preference(ctx: &mut RuntimeContext, subdomain: &Subdomain) {
    ctx.user_config.workspace = Some(subdomain.as_str().to_owned());
    persist_service_preferences(ctx, "workspace");
}

pub(super) fn handle_save_theme(ctx: &mut RuntimeContext, name: String, auto: bool) {
    ctx.user_config.ui.theme.clone_from(&name);
    ctx.user_config.ui.theme_auto = auto;
    let res = ctx.store.update_ui_preferences(|ui| {
        ui.theme = name;
        ui.theme_auto = auto;
    });
    apply_persisted_preference(&mut ctx.user_config.ui, "theme", res);
}

pub(super) fn handle_save_theme_auto(ctx: &mut RuntimeContext, auto: bool) {
    ctx.user_config.ui.theme_auto = auto;
    let res = ctx.store.update_ui_preferences(|ui| ui.theme_auto = auto);
    apply_persisted_preference(&mut ctx.user_config.ui, "theme_auto", res);
}

pub(super) fn handle_theme_file(ctx: &RuntimeContext, name: String, source: Option<ThemePalette>) {
    let label = source.map_or("theme edit", |_| "theme new");
    spawn_config_task(
        ctx,
        ctx.store.themes_dir(),
        label,
        move |dir| {
            let outcome = source.map_or_else(
                || open_existing_theme_file(&dir, &name),
                |theme| create_and_open_theme_file(&dir, &name, theme),
            );
            WorkspaceAction::ThemeFileResult(outcome)
        },
        |err| {
            Some(WorkspaceAction::ThemeFileResult(ThemeFileOutcome::Failed(
                err,
            )))
        },
    );
}

pub(super) fn handle_reload_config(ctx: &RuntimeContext, reload_themes: bool) {
    let (path, label) = if reload_themes {
        (ctx.store.themes_dir(), "theme reload")
    } else {
        (ctx.store.keymaps_dir(), "keymap reload")
    };
    spawn_config_task(
        ctx,
        path,
        label,
        move |path| {
            if reload_themes {
                WorkspaceAction::ThemesReloaded(ThemeRegistry::load_from_dir(&path))
            } else {
                WorkspaceAction::KeymapsReloaded(KeymapRegistry::load_from_dir(&path))
            }
        },
        |_| None,
    );
}

pub(super) fn handle_save_keymap(ctx: &mut RuntimeContext, name: String) {
    ctx.tui_prefs.keymap.clone_from(&name);
    let res = ctx.store.update_tui_preferences(|tui| tui.keymap = name);
    apply_persisted_preference(&mut ctx.tui_prefs, "keymap", res);
}

pub(super) fn handle_create_keymap(
    ctx: &RuntimeContext,
    name: String,
    base: KeymapPreset,
    source_overrides: Option<KeymapFile>,
) {
    spawn_keymap_file_task(ctx, "keymap new", move |dir| {
        let sections = crate::keymap::ChatKeymap::scaffold_sections(base);
        create_and_open_keymap_file(&dir, &name, base, source_overrides.as_ref(), &sections)
    });
}

pub(super) fn handle_edit_keymap(ctx: &RuntimeContext, name: String) {
    spawn_keymap_file_task(ctx, "keymap edit", move |dir| {
        open_existing_keymap_file(&dir, &name)
    });
}

pub(super) fn handle_update_keymap(ctx: &RuntimeContext, name: String) {
    spawn_keymap_file_task(ctx, "keymap update", move |dir| {
        update_keymap_file(&dir, &name, crate::keymap::ChatKeymap::scaffold_sections)
    });
}

fn spawn_keymap_file_task(
    ctx: &RuntimeContext,
    label: &'static str,
    task: impl FnOnce(std::path::PathBuf) -> KeymapFileOutcome + Send + 'static,
) {
    spawn_config_task(
        ctx,
        ctx.store.keymaps_dir(),
        label,
        move |dir| WorkspaceAction::KeymapFileResult(task(dir)),
        |err| {
            Some(WorkspaceAction::KeymapFileResult(
                KeymapFileOutcome::Failed(err),
            ))
        },
    );
}

pub(super) fn handle_set_mouse_capture(
    session: Option<&mut TerminalSession>,
    ctx: &mut RuntimeContext,
    enabled: bool,
) {
    if let Some(session) = session
        && let Err(err) = session.set_mouse_capture(enabled)
    {
        warn!(enabled, error = %err, "failed to toggle terminal mouse capture");
    }
    ctx.tui_prefs.mouse_capture = enabled;
    let res = ctx
        .store
        .update_tui_preferences(|tui| tui.mouse_capture = enabled);
    apply_persisted_preference(&mut ctx.tui_prefs, "mouse capture", res);
}

fn spawn_config_task(
    ctx: &RuntimeContext,
    path: std::path::PathBuf,
    label: &'static str,
    task: impl FnOnce(std::path::PathBuf) -> WorkspaceAction + Send + 'static,
    on_join_error: impl FnOnce(String) -> Option<WorkspaceAction> + Send + 'static,
) {
    let tx = ctx.tx.clone();
    tokio::spawn(async move {
        let action = match tokio::task::spawn_blocking(move || task(path)).await {
            Ok(action) => Some(action),
            Err(err) => {
                warn!(kind = label, error = %err, "blocking config task failed");
                on_join_error(err.to_string())
            }
        };
        if let Some(action) = action {
            send_action(&tx, Action::Workspace(action)).await;
        }
    });
}

fn persist_service_preferences(ctx: &RuntimeContext, preference: &'static str) {
    if let Err(err) = ctx.store.save_service_config(&ctx.user_config) {
        warn!(preference, error = %err, "failed to persist chat preferences");
    }
}

pub(super) fn dispatch_update_or_notify_effect(ctx: &mut RuntimeContext, effect: SessionEffect) {
    use crate::action::SessionEffect;
    let path = UiConfigStore::kerm_paths(&ctx.store).update_state_path();
    let app = ("kerm-chat", env!("CARGO_PKG_VERSION"));
    let wrap = |ev| Action::Workspace(WorkspaceAction::Update(ev));
    match effect {
        SessionEffect::SaveUpdateCheck(freq) => handle_save_update_check(ctx, freq),
        SessionEffect::CheckForUpdate => {
            kerm_core::update::spawn_manual_update_check(app, path, ctx.tx.clone(), wrap);
        }
        SessionEffect::InstallUpdate(release) => {
            let progress = ctx.begin_progress();
            kerm_core::update::spawn_install_update(
                app,
                path,
                release,
                ctx.tx.clone(),
                move |ev| {
                    drop(progress);
                    wrap(ev)
                },
            );
        }
        SessionEffect::Notify {
            title,
            body,
            desktop,
            bell,
        } => emit_notification(ctx, &title, &body, desktop, bell),
        SessionEffect::SetWindowTitle(title) => {
            #[cfg(test)]
            if ctx.fake_io {
                return;
            }
            kerm_tui::apply_window_title(&title);
        }
        _ => {}
    }
}

fn emit_notification(ctx: &RuntimeContext, title: &str, body: &str, desktop: bool, bell: bool) {
    #[cfg(test)]
    if ctx.fake_io {
        return;
    }
    kerm_tui::dispatch_notification(ctx.notify_caps, title, body, desktop, bell);
}
