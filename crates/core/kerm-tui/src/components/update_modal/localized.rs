//! Localized convenience wrappers for `/update` and "What's new" modals across `kerm` TUI apps.

use kerm_core::{ReleaseInfo, UpdateCheckFrequency, UpdateCheckOutcome, UpdateEvent};
use ratatui::{Frame, layout::Rect};

use super::{
    UpdateModalLayout, UpdateModalPhase, UpdateModalState, WhatsNewModalState, render_update_modal,
    render_whats_new_modal,
};
use crate::{CommonKeymap, Theme};

/// Localized copy passed into [`render_update_modal`] (keeps `kerm-tui` locale-agnostic).
#[derive(Debug, Clone, Copy)]
pub struct UpdateModalLabels<'a> {
    /// Modal window title (e.g. `"Update"`).
    pub title: &'a str,
    /// Status text while checking for updates (e.g. `"Checking for updates..."`).
    pub checking: &'a str,
    /// Status text when already up to date (e.g. `"Already up to date"`).
    pub up_to_date: &'a str,
    /// Header label when an update is available (e.g. `"Update available"`).
    pub available_header: &'a str,
    /// Status text while installing an update (e.g. `"Installing update..."`).
    pub installing: &'a str,
    /// Completion notice shown after install (e.g. `"Updated to v0.1.5 — restart kerm-chat to apply"`).
    pub installed_notice: &'a str,
    /// Upgrade guidance shown when installation is managed by a package manager or dev build.
    pub managed_hint: &'a str,
    /// Footer keycap label for vertical scrolling.
    pub scroll: &'a str,
    /// Footer keycap label for starting in-place installation.
    pub install: &'a str,
    /// Footer keycap label for closing the modal.
    pub close: &'a str,
}

/// Localized labels passed into [`render_whats_new_modal`] (keeps `kerm-tui` locale-agnostic).
#[derive(Debug, Clone, Copy)]
pub struct WhatsNewModalLabels<'a> {
    /// Modal window title (e.g. `"What's new in v0.1.5"`).
    pub title: &'a str,
    /// Footer keycap label for vertical scrolling.
    pub scroll: &'a str,
    /// Footer keycap label for closing the modal.
    pub close: &'a str,
}

/// Borrowed reference to either an [`UpdateModalState`] or [`WhatsNewModalState`] for shared rendering.
#[derive(Debug, Clone, Copy)]
pub enum UpdateOverlayRef<'a> {
    /// Interactive `/update` modal paired with the current spinner frame counter.
    Update(&'a UpdateModalState, usize),
    /// Post-update one-time "What's new" changelog modal.
    WhatsNew(&'a WhatsNewModalState),
}

/// Renders either an [`UpdateModalState`] or [`WhatsNewModalState`] using standard `update.*`
/// translation keys plus `(app_name, scroll_key, close_key)` resolved via `tr`.
pub fn render_update_overlay_with(
    frame: &mut Frame<'_>,
    area: Rect,
    overlay: UpdateOverlayRef<'_>,
    l10n: (&str, &str, &str, impl Fn(&str) -> String),
    ctx: (&Theme, &CommonKeymap),
) -> UpdateModalLayout {
    let (app_name, scroll_key, close_key, tr) = l10n;
    match overlay {
        UpdateOverlayRef::Update(modal, spinner) => render_update_modal_with(
            frame,
            area,
            (modal, spinner, app_name),
            (scroll_key, close_key, tr),
            ctx,
        ),
        UpdateOverlayRef::WhatsNew(modal) => {
            render_whats_new_modal_with(frame, area, modal, (scroll_key, close_key, tr), ctx)
        }
    }
}

/// Renders [`UpdateModalState`] using standard `update.*` translation keys plus app-specific
/// `(scroll_key, close_key)` resolved via `tr`.
pub fn render_update_modal_with(
    frame: &mut Frame<'_>,
    area: Rect,
    content: (&UpdateModalState, usize, &str),
    l10n: (&str, &str, impl Fn(&str) -> String),
    ctx: (&Theme, &CommonKeymap),
) -> UpdateModalLayout {
    let (modal, spinner_frame, app_name) = content;
    let (scroll_key, close_key, tr) = l10n;

    let title = tr("update.title");
    let checking = tr("update.checking");
    let up_to_date = tr("update.up_to_date");
    let available_header = tr("update.available_header");
    let installing = tr("update.installing");
    let installed_notice = match &modal.phase {
        UpdateModalPhase::Installed { version } => {
            subst(&tr("update.installed_notice"), "version", version)
        }
        _ => String::new(),
    };
    let managed_hint = match &modal.phase {
        UpdateModalPhase::Available { origin, .. } if !origin.can_self_update() => {
            origin.upgrade_command(app_name).map_or_else(
                || tr("update.managed_dev"),
                |cmd| subst(&tr("update.managed_cmd"), "cmd", &cmd),
            )
        }
        _ => String::new(),
    };
    let scroll = tr(scroll_key);
    let install = tr("update.install_btn");
    let close = tr(close_key);
    let labels = UpdateModalLabels {
        title: &title,
        checking: &checking,
        up_to_date: &up_to_date,
        available_header: &available_header,
        installing: &installing,
        installed_notice: &installed_notice,
        managed_hint: &managed_hint,
        scroll: &scroll,
        install: &install,
        close: &close,
    };
    let spinner = u8::try_from(spinner_frame % usize::from(u8::MAX)).unwrap_or(0);
    render_update_modal(frame, area, (modal, spinner), &labels, ctx)
}

/// Renders [`WhatsNewModalState`] using `update.whats_new_title` plus `(scroll_key, close_key)`
/// resolved via `tr`.
pub fn render_whats_new_modal_with(
    frame: &mut Frame<'_>,
    area: Rect,
    modal: &WhatsNewModalState,
    l10n: (&str, &str, impl Fn(&str) -> String),
    ctx: (&Theme, &CommonKeymap),
) -> UpdateModalLayout {
    let (scroll_key, close_key, tr) = l10n;
    let title = subst(&tr("update.whats_new_title"), "version", &modal.version);
    let scroll = tr(scroll_key);
    let close = tr(close_key);
    let labels = WhatsNewModalLabels {
        title: &title,
        scroll: &scroll,
        close: &close,
    };
    render_whats_new_modal(frame, area, modal, &labels, ctx)
}

/// Transitions an [`UpdateModalState`] from [`UpdateModalPhase::Available`] into
/// [`UpdateModalPhase::Installing`] and returns the cloned [`ReleaseInfo`] to install.
pub fn begin_update_modal_install(modal: &mut UpdateModalState) -> Option<Box<ReleaseInfo>> {
    let UpdateModalPhase::Available { release, .. } = &modal.phase else {
        return None;
    };
    let cloned = release.clone();
    modal.set_phase(UpdateModalPhase::Installing {
        target_version: cloned.version.clone(),
    });
    Some(cloned)
}

/// Applies an async [`UpdateEvent`] to `available_version` and an open [`UpdateModalState`].
pub fn apply_update_event(
    freq: UpdateCheckFrequency,
    available_version: &mut Option<String>,
    modal: Option<&mut UpdateModalState>,
    event: UpdateEvent,
) {
    match event {
        UpdateEvent::PassiveAvailable(version) => {
            if freq != UpdateCheckFrequency::Off {
                *available_version = Some(version);
            }
        }
        UpdateEvent::CheckCompleted(result) => {
            apply_update_check_outcome(available_version, modal, result);
        }
        UpdateEvent::InstallCompleted(result) => {
            apply_update_install_outcome(available_version, modal, result);
        }
    }
}

/// Applies a completed manual update check outcome to `available_version` and an open
/// [`UpdateModalState`].
pub fn apply_update_check_outcome(
    available_version: &mut Option<String>,
    modal: Option<&mut UpdateModalState>,
    result: Result<UpdateCheckOutcome, String>,
) {
    let phase = match result {
        Ok(UpdateCheckOutcome::UpToDate { current }) => {
            *available_version = None;
            UpdateModalPhase::UpToDate { current }
        }
        Ok(UpdateCheckOutcome::Available {
            current,
            release,
            origin,
        }) => {
            *available_version = Some(release.version.clone());
            UpdateModalPhase::Available {
                current,
                release,
                origin,
            }
        }
        Err(message) => UpdateModalPhase::Error { message },
    };
    if let Some(modal) = modal {
        modal.set_phase(phase);
    }
}

/// Applies a completed in-place update installation outcome to `available_version` and an open
/// [`UpdateModalState`].
pub fn apply_update_install_outcome(
    available_version: &mut Option<String>,
    modal: Option<&mut UpdateModalState>,
    result: Result<String, String>,
) {
    let phase = match result {
        Ok(version) => {
            *available_version = None;
            UpdateModalPhase::Installed { version }
        }
        Err(message) => UpdateModalPhase::Error { message },
    };
    if let Some(modal) = modal {
        modal.set_phase(phase);
    }
}

fn subst(template: &str, key: &str, value: &str) -> String {
    template.replace(&format!("%{{{key}}}"), value)
}
