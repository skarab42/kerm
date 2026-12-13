//! Shared list navigation, scroll-window calculation, and picker key dispatch primitives.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Position, Rect};

use crate::{
    apply_line_key,
    keymap::{CommonNavAction, DispatchOutcome, Keymap},
};

/// Normalized keyboard intent for modal list pickers (filterable and non-filterable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListPickerAction {
    /// Cancel / dismiss the picker (`Esc`, or `q` in non-filterable pickers).
    Cancel,
    /// Confirm the highlighted item (`Enter`).
    Confirm,
    /// Move selection by `delta` (`+1` down / next, `-1` up / previous).
    Move(isize),
    /// Filter query text was edited (filterable pickers only).
    QueryChanged,
    /// Key was not handled by the picker.
    Unhandled,
}

/// Wraps `current + delta` modulo `len` using Euclidean remainder, returning `None` if `len == 0`.
#[must_use]
pub fn wrap_index(current: usize, delta: isize, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let next = (current.cast_signed() + delta).rem_euclid(len.cast_signed());
    usize::try_from(next).ok()
}

/// Trait implemented by finite preset enums used with [`PresetPickerState`].
pub trait PickerPreset: Copy + PartialEq + Sized + 'static {
    /// Complete ordered list of selectable presets.
    const ALL: &'static [Self];
    /// Domain-specific outcome returned by [`PresetPickerState::handle_key`].
    type Outcome;

    /// Outcome when the highlight moves to `item`.
    fn outcome_moved(item: Self) -> Self::Outcome;
    /// Outcome when the user confirms `item`.
    fn outcome_apply(item: Self) -> Self::Outcome;
    /// Outcome when the user cancels and restores `original`.
    fn outcome_cancel(original: Self) -> Self::Outcome;
    /// Outcome when a key event is not handled by the picker.
    fn outcome_unhandled() -> Self::Outcome;
}

/// Shared modal picker state for any finite [`PickerPreset`] enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresetPickerState<T> {
    /// Preset active before opening the picker (restored on cancel).
    pub original: T,
    /// Highlighted row index into `T::ALL`.
    pub selected: usize,
}

impl<T: PickerPreset> PresetPickerState<T> {
    /// Creates a picker initialized at `current`.
    #[must_use]
    pub fn open(current: T) -> Self {
        Self {
            original: current,
            selected: T::ALL.iter().position(|item| item == &current).unwrap_or(0),
        }
    }

    /// Moves selection by `delta` (wrapping around) and returns the newly highlighted preset.
    pub fn move_by(&mut self, delta: isize) -> Option<T> {
        let idx = wrap_index(self.selected, delta, T::ALL.len())?;
        let &item = T::ALL.get(idx)?;
        self.selected = idx;
        Some(item)
    }

    /// Returns the currently highlighted preset (falling back to `original`).
    #[must_use]
    pub fn current_selection(&self) -> T {
        T::ALL.get(self.selected).copied().unwrap_or(self.original)
    }

    /// Processes a keyboard event using the active [`CommonNavAction`] keymap.
    pub fn handle_key(&mut self, nav: &mut Keymap<CommonNavAction>, key: KeyEvent) -> T::Outcome {
        match handle_list_picker_key(nav, key) {
            ListPickerAction::Cancel => T::outcome_cancel(self.original),
            ListPickerAction::Confirm => T::outcome_apply(self.current_selection()),
            ListPickerAction::Move(delta) => self
                .move_by(delta)
                .map_or_else(T::outcome_unhandled, T::outcome_moved),
            ListPickerAction::QueryChanged | ListPickerAction::Unhandled => T::outcome_unhandled(),
        }
    }
}

/// Computes the `(start, end)` slice window for a scrollable list keeping `selected` visible.
#[must_use]
pub fn list_window(selected: usize, total: usize, visible: usize) -> (usize, usize) {
    if total == 0 {
        return (0, 0);
    }
    let visible = visible.max(1);
    let clamped = selected.min(total.saturating_sub(1));
    let start = clamped.saturating_add(1).saturating_sub(visible);
    let end = start.saturating_add(visible).min(total);
    (start, end)
}

/// Maps a screen `pos` inside a rendered list `rect` (scrolled by `offset`) to a bounded item index.
///
/// Returns `Some(idx)` iff `rect.contains(pos)` and `offset + (pos.y - rect.y) < len`.
#[must_use]
pub fn hit_list_row(rect: Rect, offset: usize, len: usize, pos: Position) -> Option<usize> {
    if !rect.contains(pos) {
        return None;
    }
    let idx = offset.checked_add(usize::from(pos.y.saturating_sub(rect.y)))?;
    (idx < len).then_some(idx)
}

/// Maps a key event for a non-filterable list picker using the active [`CommonNavAction`] keymap.
///
/// In addition to the configured navigation bindings (`Cancel`, `Confirm`, `MoveUp`, `MoveDown`),
/// `Tab`/`BackTab` and `Ctrl+N`/`Ctrl+P` remain available for ergonomic picker cycling.
pub fn handle_list_picker_key(
    nav: &mut Keymap<CommonNavAction>,
    key: KeyEvent,
) -> ListPickerAction {
    match nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Cancel) => ListPickerAction::Cancel,
        DispatchOutcome::Matched(CommonNavAction::Confirm) => ListPickerAction::Confirm,
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => ListPickerAction::Move(1),
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => ListPickerAction::Move(-1),
        DispatchOutcome::Matched(_) | DispatchOutcome::Pending(_) => ListPickerAction::Unhandled,
        DispatchOutcome::Unmatched => {
            let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
            match key.code {
                KeyCode::Tab => ListPickerAction::Move(1),
                KeyCode::BackTab => ListPickerAction::Move(-1),
                KeyCode::Char('n') if ctrl => ListPickerAction::Move(1),
                KeyCode::Char('p') if ctrl => ListPickerAction::Move(-1),
                _ => ListPickerAction::Unhandled,
            }
        }
    }
}

/// Maps a key event for a filterable list picker
/// (`Esc`, `Enter`, `Up`/`Ctrl+P`, `Down`/`Ctrl+N`, or single-line text editing via
/// [`apply_line_key`]).
pub fn handle_filterable_picker_key(query: &mut String, key: KeyEvent) -> ListPickerAction {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Esc => ListPickerAction::Cancel,
        KeyCode::Enter => ListPickerAction::Confirm,
        KeyCode::Up => ListPickerAction::Move(-1),
        KeyCode::Down => ListPickerAction::Move(1),
        KeyCode::Char('p') if ctrl => ListPickerAction::Move(-1),
        KeyCode::Char('n') if ctrl => ListPickerAction::Move(1),
        _ if apply_line_key(query, key) => ListPickerAction::QueryChanged,
        _ => ListPickerAction::Unhandled,
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::layout::{Position, Rect};

    use super::{
        ListPickerAction, handle_filterable_picker_key, handle_list_picker_key, hit_list_row,
        list_window, wrap_index,
    };
    use crate::keymap::{CommonKeymap, KeymapPreset};

    #[test]
    fn wrap_index_handles_empty_forward_and_backward_wrapping() {
        assert_eq!(wrap_index(0, 1, 0), None);
        assert_eq!(wrap_index(0, -1, 0), None);
        assert_eq!(wrap_index(0, 1, 1), Some(0));
        assert_eq!(wrap_index(0, -1, 1), Some(0));
        assert_eq!(wrap_index(0, 1, 4), Some(1));
        assert_eq!(wrap_index(3, 1, 4), Some(0));
        assert_eq!(wrap_index(0, -1, 4), Some(3));
        assert_eq!(wrap_index(1, -3, 4), Some(2));
    }

    #[test]
    fn list_window_keeps_selection_visible_and_clamps_bounds() {
        assert_eq!(list_window(0, 0, 5), (0, 0));
        assert_eq!(list_window(0, 10, 4), (0, 4));
        assert_eq!(list_window(3, 10, 4), (0, 4));
        assert_eq!(list_window(4, 10, 4), (1, 5));
        assert_eq!(list_window(9, 10, 4), (6, 10));
        assert_eq!(list_window(99, 10, 4), (6, 10));
        assert_eq!(list_window(1, 2, 5), (0, 2));
        assert_eq!(list_window(2, 5, 0), (2, 3));
    }

    #[test]
    fn hit_list_row_checks_bounds_offset_and_rect_containment() {
        let rect = Rect::new(4, 10, 20, 5);

        // Inside rect, zero offset.
        assert_eq!(hit_list_row(rect, 0, 10, Position::new(4, 10)), Some(0));
        assert_eq!(hit_list_row(rect, 0, 10, Position::new(23, 14)), Some(4));

        // Inside rect, scrolled offset.
        assert_eq!(hit_list_row(rect, 3, 10, Position::new(10, 10)), Some(3));
        assert_eq!(hit_list_row(rect, 3, 10, Position::new(10, 14)), Some(7));

        // Inside rect, past item count.
        assert_eq!(hit_list_row(rect, 0, 3, Position::new(5, 13)), None);
        assert_eq!(hit_list_row(rect, 8, 10, Position::new(5, 12)), None);
        assert_eq!(hit_list_row(rect, 0, 0, Position::new(5, 10)), None);

        // Outside rect edges.
        assert_eq!(hit_list_row(rect, 0, 10, Position::new(3, 10)), None);
        assert_eq!(hit_list_row(rect, 0, 10, Position::new(24, 10)), None);
        assert_eq!(hit_list_row(rect, 0, 10, Position::new(4, 9)), None);
        assert_eq!(hit_list_row(rect, 0, 10, Position::new(4, 15)), None);

        // Empty rect and offset overflow.
        assert_eq!(
            hit_list_row(Rect::new(4, 10, 0, 5), 0, 10, Position::new(4, 10)),
            None
        );
        assert_eq!(
            hit_list_row(rect, usize::MAX, usize::MAX, Position::new(4, 11)),
            None
        );
    }

    #[test]
    fn handle_list_picker_key_maps_navigation_confirm_and_cancel() {
        let none = KeyModifiers::NONE;
        let ctrl = KeyModifiers::CONTROL;
        let mut nav = CommonKeymap::from_preset(KeymapPreset::Default).nav;

        assert_eq!(
            handle_list_picker_key(&mut nav, KeyEvent::new(KeyCode::Esc, none)),
            ListPickerAction::Cancel
        );
        assert_eq!(
            handle_list_picker_key(&mut nav, KeyEvent::new(KeyCode::Char('q'), none)),
            ListPickerAction::Cancel
        );
        assert_eq!(
            handle_list_picker_key(&mut nav, KeyEvent::new(KeyCode::Enter, none)),
            ListPickerAction::Confirm
        );
        for key in [
            KeyEvent::new(KeyCode::Tab, none),
            KeyEvent::new(KeyCode::Down, none),
            KeyEvent::new(KeyCode::Char('j'), none),
            KeyEvent::new(KeyCode::Char('n'), ctrl),
        ] {
            assert_eq!(
                handle_list_picker_key(&mut nav, key),
                ListPickerAction::Move(1)
            );
        }
        for key in [
            KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
            KeyEvent::new(KeyCode::Up, none),
            KeyEvent::new(KeyCode::Char('k'), none),
            KeyEvent::new(KeyCode::Char('p'), ctrl),
        ] {
            assert_eq!(
                handle_list_picker_key(&mut nav, key),
                ListPickerAction::Move(-1)
            );
        }
        assert_eq!(
            handle_list_picker_key(&mut nav, KeyEvent::new(KeyCode::Char('x'), none)),
            ListPickerAction::Unhandled
        );
    }

    #[test]
    fn handle_filterable_picker_key_edits_query_and_handles_navigation() {
        let none = KeyModifiers::NONE;
        let ctrl = KeyModifiers::CONTROL;
        let mut query = String::new();

        assert_eq!(
            handle_filterable_picker_key(&mut query, KeyEvent::new(KeyCode::Char('q'), none)),
            ListPickerAction::QueryChanged
        );
        assert_eq!(query, "q");

        assert_eq!(
            handle_filterable_picker_key(&mut query, KeyEvent::new(KeyCode::Char('k'), none)),
            ListPickerAction::QueryChanged
        );
        assert_eq!(query, "qk");

        assert_eq!(
            handle_filterable_picker_key(&mut query, KeyEvent::new(KeyCode::Backspace, none)),
            ListPickerAction::QueryChanged
        );
        assert_eq!(query, "q");

        assert_eq!(
            handle_filterable_picker_key(&mut query, KeyEvent::new(KeyCode::Down, none)),
            ListPickerAction::Move(1)
        );
        assert_eq!(
            handle_filterable_picker_key(&mut query, KeyEvent::new(KeyCode::Char('n'), ctrl)),
            ListPickerAction::Move(1)
        );
        assert_eq!(
            handle_filterable_picker_key(&mut query, KeyEvent::new(KeyCode::Up, none)),
            ListPickerAction::Move(-1)
        );
        assert_eq!(
            handle_filterable_picker_key(&mut query, KeyEvent::new(KeyCode::Char('p'), ctrl)),
            ListPickerAction::Move(-1)
        );
        assert_eq!(
            handle_filterable_picker_key(&mut query, KeyEvent::new(KeyCode::Enter, none)),
            ListPickerAction::Confirm
        );
        assert_eq!(
            handle_filterable_picker_key(&mut query, KeyEvent::new(KeyCode::Esc, none)),
            ListPickerAction::Cancel
        );
        assert_eq!(
            handle_filterable_picker_key(&mut query, KeyEvent::new(KeyCode::F(1), none)),
            ListPickerAction::Unhandled
        );
    }

    #[test]
    fn handle_list_picker_key_respects_preset_nav_keymap() {
        let none = KeyModifiers::NONE;
        let mut vscode = CommonKeymap::from_preset(KeymapPreset::Vscode);
        assert_eq!(
            handle_list_picker_key(&mut vscode.nav, KeyEvent::new(KeyCode::Char('j'), none)),
            ListPickerAction::Unhandled
        );
        assert_eq!(
            handle_list_picker_key(&mut vscode.nav, KeyEvent::new(KeyCode::Char('q'), none)),
            ListPickerAction::Unhandled
        );
        assert_eq!(
            handle_list_picker_key(&mut vscode.nav, KeyEvent::new(KeyCode::Down, none)),
            ListPickerAction::Move(1)
        );
        assert_eq!(
            handle_list_picker_key(&mut vscode.nav, KeyEvent::new(KeyCode::Esc, none)),
            ListPickerAction::Cancel
        );
        assert_eq!(
            handle_list_picker_key(&mut vscode.nav, KeyEvent::new(KeyCode::Tab, none)),
            ListPickerAction::Move(1)
        );
    }
}
