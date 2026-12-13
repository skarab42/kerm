//! Tokio-backed background and CLI update task runners shared by `kerm` TUI binaries.

use std::path::{Path, PathBuf};

use tokio::sync::mpsc;
use tracing::warn;

use super::{
    CliUpdateResult, ReleaseInfo, ReleasePayload, UpdateCheckOutcome, UpdateError,
    check_passive_update_from_env, check_update_from_env, install_release_payload,
    install_staged_release_outcome, run_cli_update_with, should_run_passive_check,
};
use crate::UpdateCheckFrequency;

/// Async update lifecycle event delivered from background tasks to a TUI TEA reducer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateEvent {
    /// Passive startup check discovered a newer published version.
    PassiveAvailable(String),
    /// Explicit `/update` check completed.
    CheckCompleted(Result<UpdateCheckOutcome, String>),
    /// Explicit `/update` in-place binary replacement completed.
    InstallCompleted(Result<String, String>),
}

/// Runs the non-interactive `--update` CLI workflow using `tokio::task::spawn_blocking` for
/// archive verification, extraction, and atomic binary replacement.
///
/// # Errors
///
/// Returns [`UpdateError`] if the update check, download, verification, or replacement fails.
pub async fn run_cli_update_flow(
    app: (&'static str, &'static str),
    state_path: &Path,
    on_downloading: impl FnOnce(&ReleaseInfo),
) -> Result<CliUpdateResult, UpdateError> {
    let (app_name, current_version) = app;
    crate::ensure_rustls_provider();
    run_cli_update_with(
        app_name,
        current_version,
        state_path,
        on_downloading,
        move |payload| install_payload_blocking(payload, app_name),
    )
    .await
}

/// Runs the non-interactive `--update` CLI workflow and prints localized status lines using `tr`
/// to resolve `update.cli_*` template strings (`%{version}`, `%{current}`, `%{latest}`, `%{cmd}`).
///
/// # Errors
///
/// Returns [`UpdateError`] if the update check, download, verification, or replacement fails.
pub async fn run_cli_update_printed(
    app: (&'static str, &'static str),
    state_path: &Path,
    tr: impl Fn(&str) -> String,
) -> Result<(), UpdateError> {
    let result = run_cli_update_flow(app, state_path, |rel| {
        let msg = subst(&tr("update.cli_downloading"), "version", &rel.version);
        println!("{msg}");
    })
    .await?;
    let line = format_cli_update_line(&result, app.0, tr);
    println!("{line}");
    Ok(())
}

/// Formats a [`CliUpdateResult`] using localized template strings (`version`, `current`,
/// `latest`, `cmd`) looked up via `tr`.
#[must_use]
pub fn format_cli_update_line(
    result: &CliUpdateResult,
    app_name: &str,
    tr: impl Fn(&str) -> String,
) -> String {
    match result {
        CliUpdateResult::UpToDate { current } => {
            subst(&tr("update.cli_up_to_date"), "version", current)
        }
        CliUpdateResult::Managed {
            current,
            latest,
            origin,
        } => {
            let tpl = origin.upgrade_command(app_name).map_or_else(
                || tr("update.cli_managed_dev"),
                |cmd| subst(&tr("update.cli_managed_cmd"), "cmd", &cmd),
            );
            subst(&subst(&tpl, "current", current), "latest", latest)
        }
        CliUpdateResult::Installed { version } => {
            subst(&tr("update.cli_installed"), "version", version)
        }
    }
}

fn subst(template: &str, key: &str, value: &str) -> String {
    template.replace(&format!("%{{{key}}}"), value)
}

/// Spawns a silent non-blocking background update check when enabled and due, delivering the
/// mapped [`UpdateEvent::PassiveAvailable`] action to `tx` if a newer version is available.
pub fn spawn_passive_update_check<A: Send + 'static>(
    app: (&'static str, &'static str),
    state_path: PathBuf,
    freq: UpdateCheckFrequency,
    tx: mpsc::Sender<A>,
    map: impl FnOnce(UpdateEvent) -> A + Send + 'static,
) {
    if !should_run_passive_check(&state_path, freq) {
        return;
    }
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let (app_name, current_version) = app;
    handle.spawn(async move {
        if let Some(version) =
            check_passive_update_from_env(app_name, current_version, &state_path).await
            && let Err(err) = tx.send(map(UpdateEvent::PassiveAvailable(version))).await
        {
            warn!(app = app_name, error = %err, "failed to deliver passive update action");
        }
    });
}

/// Spawns an explicit `/update` check task and delivers [`UpdateEvent::CheckCompleted`] to `tx`.
pub fn spawn_manual_update_check<A: Send + 'static>(
    app: (&'static str, &'static str),
    state_path: PathBuf,
    tx: mpsc::Sender<A>,
    map: impl FnOnce(UpdateEvent) -> A + Send + 'static,
) {
    let (app_name, current_version) = app;
    tokio::spawn(async move {
        let outcome = check_update_from_env(app_name, current_version, &state_path)
            .await
            .map_err(|err| err.to_string());
        if let Err(err) = tx.send(map(UpdateEvent::CheckCompleted(outcome))).await {
            warn!(app = app_name, error = %err, "failed to deliver manual update check action");
        }
    });
}

/// Spawns download, changelog staging, and blocking binary replacement for `/update`, delivering
/// [`UpdateEvent::InstallCompleted`] to `tx`.
pub fn spawn_install_update<A: Send + 'static>(
    app: (&'static str, &'static str),
    state_path: PathBuf,
    release: Box<ReleaseInfo>,
    tx: mpsc::Sender<A>,
    map: impl FnOnce(UpdateEvent) -> A + Send + 'static,
) {
    let (app_name, current_version) = app;
    tokio::spawn(async move {
        let outcome = install_staged_release_outcome(
            app_name,
            current_version,
            &release,
            &state_path,
            move |payload| install_payload_blocking(payload, app_name),
        )
        .await;
        if let Err(err) = tx.send(map(UpdateEvent::InstallCompleted(outcome))).await {
            warn!(app = app_name, error = %err, "failed to deliver update install action");
        }
    });
}

async fn install_payload_blocking(
    payload: ReleasePayload,
    app_name: &'static str,
) -> Result<(), UpdateError> {
    tokio::task::spawn_blocking(move || install_release_payload(&payload, app_name))
        .await
        .map_err(|err| UpdateError::Archive(format!("update install task panicked: {err}")))?
}
