//! Shared list navigation, scroll-window calculation, and picker key dispatch primitives.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Position, Rect};

use crate::apply_line_key;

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

/// Maps a key event for a non-filterable list picker
/// (`Esc`/`q`, `Enter`, `Tab`/`Down`/`j`/`Ctrl+N`, `BackTab`/`Up`/`k`/`Ctrl+P`).
#[must_use]
pub const fn handle_list_picker_key(key: KeyEvent) -> ListPickerAction {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => ListPickerAction::Cancel,
        KeyCode::Enter => ListPickerAction::Confirm,
        KeyCode::Tab | KeyCode::Down | KeyCode::Char('j') => ListPickerAction::Move(1),
        KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') => ListPickerAction::Move(-1),
        KeyCode::Char('n') if ctrl => ListPickerAction::Move(1),
        KeyCode::Char('p') if ctrl => ListPickerAction::Move(-1),
        _ => ListPickerAction::Unhandled,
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

        assert_eq!(
            handle_list_picker_key(KeyEvent::new(KeyCode::Esc, none)),
            ListPickerAction::Cancel
        );
        assert_eq!(
            handle_list_picker_key(KeyEvent::new(KeyCode::Char('q'), none)),
            ListPickerAction::Cancel
        );
        assert_eq!(
            handle_list_picker_key(KeyEvent::new(KeyCode::Enter, none)),
            ListPickerAction::Confirm
        );
        for key in [
            KeyEvent::new(KeyCode::Tab, none),
            KeyEvent::new(KeyCode::Down, none),
            KeyEvent::new(KeyCode::Char('j'), none),
            KeyEvent::new(KeyCode::Char('n'), ctrl),
        ] {
            assert_eq!(handle_list_picker_key(key), ListPickerAction::Move(1));
        }
        for key in [
            KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
            KeyEvent::new(KeyCode::Up, none),
            KeyEvent::new(KeyCode::Char('k'), none),
            KeyEvent::new(KeyCode::Char('p'), ctrl),
        ] {
            assert_eq!(handle_list_picker_key(key), ListPickerAction::Move(-1));
        }
        assert_eq!(
            handle_list_picker_key(KeyEvent::new(KeyCode::Char('x'), none)),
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
}
