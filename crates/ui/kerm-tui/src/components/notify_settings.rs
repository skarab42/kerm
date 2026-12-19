//! Shared `/notify` interactive notification settings modal state, key reducer, and renderer.
//!
//! Strictly locale-agnostic: each binary crate supplies localized [`NotifySettingsLabels`].

mod render;
#[cfg(test)]
mod tests;

use crossterm::event::KeyEvent;
use ratatui::layout::Rect;

pub use self::render::{render_notify_settings_modal, render_notify_settings_modal_with};
use crate::{
    CommonKeymap, CommonModalAction, CommonNavAction, DispatchOutcome, NotifyCapabilities,
    NotifyTerminalHint, NotifyTransport, wrap_index,
};

/// Interactive selection state for the shared `/notify` settings modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NotifySettingsState {
    /// Highlighted interactive row index (`0..7`: 3 mode radios + 4 option checkboxes).
    pub selected: usize,
}

impl NotifySettingsState {
    /// Total number of selectable rows (3 mode radios + 4 option checkboxes).
    pub const ITEM_COUNT: usize = 7;

    /// Opens the modal highlighting `selected` (clamped to `0` if out of range).
    #[must_use]
    pub const fn open(selected: usize) -> Self {
        Self {
            selected: if selected < Self::ITEM_COUNT {
                selected
            } else {
                0
            },
        }
    }

    /// Moves selection upward by one row, wrapping around.
    pub fn move_up(&mut self) {
        self.move_by(-1);
    }

    /// Moves selection downward by one row, wrapping around.
    pub fn move_down(&mut self) {
        self.move_by(1);
    }

    /// Moves selection by `delta` rows, wrapping around [`Self::ITEM_COUNT`].
    pub fn move_by(&mut self, delta: isize) {
        if let Some(next) = wrap_index(self.selected, delta, Self::ITEM_COUNT) {
            self.selected = next;
        }
    }

    /// Directly selects item `idx` when in bounds (`0..7`).
    pub const fn select(&mut self, idx: usize) {
        if idx < Self::ITEM_COUNT {
            self.selected = idx;
        }
    }
}

/// Localized labels passed into [`render_notify_settings_modal`] (keeps `kerm-tui` locale-agnostic).
#[derive(Debug, Clone, Copy)]
pub struct NotifySettingsLabels<'a> {
    /// Modal window title (e.g. `"Notifications"`).
    pub title: &'a str,
    /// Uppercase heading for the 3-radio mode section (e.g. `"MODE"`).
    pub section_mode: &'a str,
    /// Labels for the 3 mutually exclusive mode radio items (`0..=2`).
    pub modes: [&'a str; 3],
    /// Uppercase heading for the 4-checkbox options section (e.g. `"OPTIONS"`).
    pub section_options: &'a str,
    /// Labels for the 4 option checkboxes (`[desktop, bell, title_badge, preview]`).
    pub options: [&'a str; 4],
    /// Pre-formatted diagnostic line describing the active notification backend.
    pub backend_line: &'a str,
    /// Footer keycap label for `Space` toggle/select.
    pub hint_toggle: &'a str,
    /// Footer keycap label for `t` test notification.
    pub hint_test: &'a str,
    /// Footer keycap label for `Esc` close.
    pub hint_close: &'a str,
}

/// Current radio and checkbox values rendered inside [`render_notify_settings_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotifySettingsValues {
    /// Active radio index in `0..=2`.
    pub selected_mode: usize,
    /// Checkbox states for `[desktop, bell, title_badge, preview]`.
    pub options: [bool; 4],
}

/// Recorded hit-test rectangles returned by [`render_notify_settings_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotifySettingsLayout {
    /// Outer modal bounds.
    pub modal: Rect,
    /// Interactive body bounds (mode radios + divider + option checkboxes).
    pub list: Rect,
    /// Footer help-bar bounds.
    pub footer: Rect,
    /// Hit-rect of the `[Esc]` close cue in the footer.
    pub cancel_btn: Option<Rect>,
}

/// Action outcome produced by [`handle_notify_settings_key`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifySettingsOutcome {
    /// Highlight moved to another row.
    Move,
    /// User activated the highlighted radio or checkbox at index `0..7`.
    Activate(usize),
    /// User pressed `t`/`T` to send a test notification.
    Test,
    /// User pressed `Esc` or `q` to dismiss the modal.
    Close,
    /// Key was not handled by the modal.
    Ignored,
}

/// Processes a keyboard event while the `/notify` settings modal is open.
pub fn handle_notify_settings_key(
    common: &mut CommonKeymap,
    state: &mut NotifySettingsState,
    key: KeyEvent,
) -> NotifySettingsOutcome {
    match common.nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Cancel) => return NotifySettingsOutcome::Close,
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => {
            state.move_up();
            return NotifySettingsOutcome::Move;
        }
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => {
            state.move_down();
            return NotifySettingsOutcome::Move;
        }
        DispatchOutcome::Matched(CommonNavAction::Confirm) => {
            return NotifySettingsOutcome::Activate(state.selected);
        }
        DispatchOutcome::Pending(_) => return NotifySettingsOutcome::Ignored,
        DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => {}
    }
    match common.modal.dispatch(key) {
        DispatchOutcome::Matched(CommonModalAction::Toggle) => {
            NotifySettingsOutcome::Activate(state.selected)
        }
        DispatchOutcome::Matched(CommonModalAction::TestNotification) => {
            NotifySettingsOutcome::Test
        }
        _ => NotifySettingsOutcome::Ignored,
    }
}

/// Applies a radio mode selection (`0..=2`) or option checkbox toggle (`3..=6`) in place.
///
/// Returns `true` when `idx` was a valid item index (`0..7`).
pub fn apply_notify_settings_item<M: Copy>(
    idx: usize,
    modes: [M; 3],
    mode: &mut M,
    options: [&mut bool; 4],
) -> bool {
    if let Some(&chosen) = modes.get(idx) {
        *mode = chosen;
        return true;
    }
    if let Some(flag) = idx.checked_sub(3).and_then(|i| options.into_iter().nth(i)) {
        *flag = !*flag;
        return true;
    }
    false
}

/// Maps a 0-based vertical row offset inside [`NotifySettingsLayout::list`] to an item index (`0..7`).
#[must_use]
pub const fn notify_item_at_row(rel_row: u16) -> Option<usize> {
    match rel_row {
        1 => Some(0),
        2 => Some(1),
        3 => Some(2),
        6 => Some(3),
        7 => Some(4),
        8 => Some(5),
        9 => Some(6),
        _ => None,
    }
}

/// Formats a human-readable diagnostic backend label for [`NotifyCapabilities`].
///
/// Callers supply localized `native_label` (e.g. `"Native OS"`) and `ssh_label` (e.g. `"SSH"`).
#[must_use]
pub fn format_notify_backend(
    caps: NotifyCapabilities,
    native_label: &str,
    ssh_label: &str,
) -> String {
    let hint = match caps.hint {
        NotifyTerminalHint::Kitty => "Kitty",
        NotifyTerminalHint::Ghostty => "Ghostty",
        NotifyTerminalHint::WezTerm => "WezTerm",
        NotifyTerminalHint::Vte => "VTE",
        NotifyTerminalHint::Foot => "foot",
        NotifyTerminalHint::ITerm2 => "iTerm2",
        NotifyTerminalHint::Warp => "Warp",
        NotifyTerminalHint::Ssh => ssh_label,
        NotifyTerminalHint::NativeOs => native_label,
    };
    let base = match caps.transport {
        NotifyTransport::NativeOs => native_label.to_owned(),
        NotifyTransport::Osc99 => format!("OSC 99 ({hint})"),
        NotifyTransport::Osc777 => format!("OSC 777 ({hint})"),
        NotifyTransport::Osc9 => format!("OSC 9 ({hint})"),
    };
    if caps.in_tmux {
        format!("{base} (tmux)")
    } else {
        base
    }
}
