//! Shared `/update` and post-update "What's new" scrollable Markdown modals.
//!
//! Strictly locale-agnostic: each binary crate supplies localized [`UpdateModalLabels`]
//! or [`WhatsNewModalLabels`].

mod localized;
mod render;
#[cfg(test)]
mod tests;

pub use kerm_app::update::UpdatePhase as UpdateModalPhase;
use ratatui::{layout::Rect, text::Text};
use termina::event::KeyEvent;

pub use self::{
    localized::{
        UpdateModalLabels, UpdateOverlayRef, WhatsNewModalLabels, apply_update_event,
        begin_update_modal_install, render_update_modal_with, render_update_overlay_with,
        render_whats_new_modal_with,
    },
    render::{render_update_modal, render_whats_new_modal},
};
use crate::{
    ChordEventExt, CommonGlobalAction, CommonKeymap, CommonNavAction, DispatchOutcome, Theme,
    sanitize_multiline_text, sanitize_terminal_text,
};

/// Interactive state for the `/update` modal (wraps [`kerm_app::update::UpdatePhase`] with TUI scroll).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateModalState {
    /// Current phase of the update check/install workflow.
    pub phase: UpdateModalPhase,
    /// Vertical scroll offset for the modal body.
    pub scroll: u16,
}

impl UpdateModalState {
    /// Creates a new update modal initialized in [`UpdateModalPhase::Checking`].
    #[must_use]
    pub const fn checking() -> Self {
        Self {
            phase: UpdateModalPhase::Checking,
            scroll: 0,
        }
    }

    /// Adjusts the vertical scroll offset by `delta`, clamped to `0..=max_scroll`.
    pub fn scroll_by(&mut self, delta: i32, max_scroll: u16) {
        self.scroll = apply_scroll_delta(self.scroll, delta, max_scroll);
    }

    /// Returns `true` while an animated spinner phase (`Checking` or `Installing`) is active.
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        self.phase.is_busy()
    }

    /// Transitions to a new phase and resets vertical scroll to the top.
    pub fn set_phase(&mut self, phase: UpdateModalPhase) {
        self.phase = phase;
        self.scroll = 0;
    }

    /// Returns `true` when an available release can be installed in place.
    #[must_use]
    pub const fn can_install(&self) -> bool {
        self.phase.can_install()
    }
}

/// Action outcome produced by [`handle_update_modal_key`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateModalOutcome {
    /// User dismissed the modal.
    Close,
    /// User confirmed installing the available self-updatable release.
    Install,
    /// Updated vertical scroll offset (clamped to `max_scroll`).
    Scroll(u16),
    /// Key was not handled by the modal.
    Unhandled,
}

/// Interactive state for the post-update "What's new" changelog modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhatsNewModalState {
    /// Newly installed release version (without leading `v`).
    pub version: String,
    /// Raw Markdown changelog body.
    pub body: String,
    /// Vertical scroll offset for the changelog body.
    pub scroll: u16,
}

impl WhatsNewModalState {
    /// Creates a new "What's new" modal scrolled to the top.
    #[must_use]
    pub fn new(version: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            version: version.into(),
            body: body.into(),
            scroll: 0,
        }
    }

    /// Adjusts the vertical scroll offset by `delta`, clamped to `0..=max_scroll`.
    pub fn scroll_by(&mut self, delta: i32, max_scroll: u16) {
        self.scroll = apply_scroll_delta(self.scroll, delta, max_scroll);
    }
}

/// Action outcome produced by [`handle_whats_new_modal_key`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhatsNewModalOutcome {
    /// User dismissed the modal.
    Close,
    /// Updated vertical scroll offset (clamped to `max_scroll`).
    Scroll(u16),
    /// Key was not handled by the modal.
    Unhandled,
}

/// Recorded layout geometry returned by [`render_update_modal`] and [`render_whats_new_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateModalLayout {
    /// Outer modal bounds (for outside-click dismissal hit-testing).
    pub modal: Rect,
    /// Maximum vertical scroll offset for clamping scroll actions.
    pub max_scroll: u16,
    /// Hit-rect of the close/cancel keycap in the footer.
    pub cancel_btn: Option<Rect>,
}

/// Formats a compact status-strip update badge (`↑ vX.Y.Z`) with terminal sanitization.
#[must_use]
pub fn format_update_badge(version: &str) -> String {
    format!("↑ v{}", sanitize_terminal_text(version))
}

/// Sanitizes and renders Markdown text via [`crate::render_markdown_with_options`], using
/// [`Theme`] semantic tokens, optional `table_width`, and monochrome modifiers when `NO_COLOR`
/// is active.
#[must_use]
pub fn render_markdown_body(raw: &str, theme: &Theme, table_width: Option<u16>) -> Text<'static> {
    crate::render_markdown_with_options(
        &sanitize_multiline_text(raw),
        theme,
        crate::MarkdownOptions {
            compact_links: false,
            table_width,
            highlight_chat_tokens: false,
            code_line_numbers: false,
        },
    )
}

/// Processes a keyboard event for [`UpdateModalState`] using `[common.nav]` and a pre-dispatched
/// `[common.global]` outcome.
pub fn handle_update_modal_key(
    state: &mut UpdateModalState,
    max_scroll: u16,
    common: &mut CommonKeymap,
    global: &DispatchOutcome<CommonGlobalAction>,
    key: KeyEvent,
) -> UpdateModalOutcome {
    if matches!(
        global,
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted
    ) {
        return UpdateModalOutcome::Unhandled;
    }
    if matches!(
        global,
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss)
    ) {
        return UpdateModalOutcome::Close;
    }
    let DispatchOutcome::Matched(action) = common.chord.dispatch_key(&common.nav, key) else {
        return UpdateModalOutcome::Unhandled;
    };
    match action {
        CommonNavAction::Cancel => UpdateModalOutcome::Close,
        CommonNavAction::Confirm => confirm_update_phase(&state.phase),
        other => apply_scroll_nav_action(&mut state.scroll, max_scroll, other)
            .map_or(UpdateModalOutcome::Unhandled, UpdateModalOutcome::Scroll),
    }
}

/// Processes a keyboard event for [`WhatsNewModalState`] using `[common.nav]` and a pre-dispatched
/// `[common.global]` outcome.
pub fn handle_whats_new_modal_key(
    state: &mut WhatsNewModalState,
    max_scroll: u16,
    common: &mut CommonKeymap,
    global: &DispatchOutcome<CommonGlobalAction>,
    key: KeyEvent,
) -> WhatsNewModalOutcome {
    if matches!(
        global,
        DispatchOutcome::Pending(_) | DispatchOutcome::Aborted
    ) {
        return WhatsNewModalOutcome::Unhandled;
    }
    if matches!(
        global,
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss)
    ) {
        return WhatsNewModalOutcome::Close;
    }
    let DispatchOutcome::Matched(action) = common.chord.dispatch_key(&common.nav, key) else {
        return WhatsNewModalOutcome::Unhandled;
    };
    match action {
        CommonNavAction::Cancel | CommonNavAction::Confirm => WhatsNewModalOutcome::Close,
        other => apply_scroll_nav_action(&mut state.scroll, max_scroll, other).map_or(
            WhatsNewModalOutcome::Unhandled,
            WhatsNewModalOutcome::Scroll,
        ),
    }
}

const fn confirm_update_phase(phase: &UpdateModalPhase) -> UpdateModalOutcome {
    match phase {
        UpdateModalPhase::Available { origin, .. } if origin.can_self_update() => {
            UpdateModalOutcome::Install
        }
        UpdateModalPhase::UpToDate { .. }
        | UpdateModalPhase::Installed { .. }
        | UpdateModalPhase::Error { .. } => UpdateModalOutcome::Close,
        UpdateModalPhase::Available { .. }
        | UpdateModalPhase::Checking
        | UpdateModalPhase::Installing { .. } => UpdateModalOutcome::Unhandled,
    }
}

fn apply_scroll_delta(scroll: u16, delta: i32, max_scroll: u16) -> u16 {
    if delta < 0 {
        let step = u16::try_from(delta.unsigned_abs()).unwrap_or(u16::MAX);
        scroll.saturating_sub(step)
    } else {
        let step = u16::try_from(delta).unwrap_or(u16::MAX);
        scroll.saturating_add(step).min(max_scroll)
    }
}

fn apply_scroll_nav_action(
    scroll: &mut u16,
    max_scroll: u16,
    action: CommonNavAction,
) -> Option<u16> {
    let next = match action {
        CommonNavAction::MoveUp => apply_scroll_delta(*scroll, -1, max_scroll),
        CommonNavAction::MoveDown => apply_scroll_delta(*scroll, 1, max_scroll),
        CommonNavAction::PageUp => apply_scroll_delta(*scroll, -6, max_scroll),
        CommonNavAction::PageDown => apply_scroll_delta(*scroll, 6, max_scroll),
        CommonNavAction::HalfPageUp => apply_scroll_delta(*scroll, -3, max_scroll),
        CommonNavAction::HalfPageDown => apply_scroll_delta(*scroll, 3, max_scroll),
        CommonNavAction::JumpTop => 0,
        CommonNavAction::JumpBottom => max_scroll,
        _ => return None,
    };
    *scroll = next;
    Some(next)
}
