//! Shared list navigation, scroll-window calculation, and picker key dispatch primitives.

use ratatui::layout::{Position, Rect};
use termina::event::{KeyCode, KeyEvent, Modifiers};

use crate::{
    apply_line_key,
    keymap::{
        CommonComposerAction, CommonGlobalAction, CommonKeymap, CommonModalAction, CommonNavAction,
        DispatchOutcome, Keymap,
    },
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

pub use kerm_app::presets::{clamp_index, wrap_index};

/// Computes the `(start, end, modal_height)` window for a scrollable picker modal with `total` entries.
#[must_use]
pub(crate) fn scrollable_picker_window(
    selected: usize,
    total: usize,
    area_height: u16,
    chrome_rows: usize,
) -> (usize, usize, u16) {
    let max_visible = usize::from(area_height.saturating_sub(10).clamp(4, 12));
    let visible = total.min(max_visible).max(1);
    let (start, end) = list_window(selected, total, visible);
    let modal_height = u16::try_from(visible.saturating_add(chrome_rows)).unwrap_or(9);
    (start, end, modal_height)
}

/// Trait implemented by named registries (`ThemeRegistry`, `KeymapRegistry`) used with
/// [`NamedPickerState`].
pub trait NamedPickerRegistry {
    /// Domain-specific outcome returned by [`NamedPickerState::handle_key`].
    type Outcome;

    /// Returns the number of selectable entries in the registry.
    fn entry_count(&self) -> usize;

    /// Returns the canonical entry name at `idx`, if in bounds.
    fn entry_name_at(&self, idx: usize) -> Option<&str>;

    /// Builds the move/preview outcome for `name`.
    fn outcome_moved(name: String) -> Self::Outcome;

    /// Builds the confirm/apply outcome for `name`.
    fn outcome_apply(name: String) -> Self::Outcome;

    /// Builds the cancel outcome restoring `original`.
    fn outcome_cancel(original: String) -> Self::Outcome;

    /// Builds the unhandled-key outcome.
    fn outcome_unhandled() -> Self::Outcome;

    /// Optional domain-specific modal key hook invoked when neither `[common.global]` nor
    /// `[common.nav]` matched `key` (or when `[common.modal]` has a pending chord).
    #[must_use]
    fn outcome_modal_key(_modal: &mut Keymap<CommonModalAction>, _key: KeyEvent) -> Self::Outcome {
        Self::outcome_unhandled()
    }
}

/// Shared scrollable modal picker state for any named registry (`ThemeRegistry`, `KeymapRegistry`).
#[derive(Debug)]
pub struct NamedPickerState<R> {
    /// Active item name before opening the picker (restored on cancel).
    pub original: String,
    /// Highlighted row index into the registry's entry list.
    pub selected: usize,
    _marker: std::marker::PhantomData<fn() -> R>,
}

impl<R> Clone for NamedPickerState<R> {
    fn clone(&self) -> Self {
        Self {
            original: self.original.clone(),
            selected: self.selected,
            _marker: std::marker::PhantomData,
        }
    }
}

impl<R> PartialEq for NamedPickerState<R> {
    fn eq(&self, other: &Self) -> bool {
        self.original == other.original && self.selected == other.selected
    }
}

impl<R> Eq for NamedPickerState<R> {}

impl<R: NamedPickerRegistry> NamedPickerState<R> {
    /// Creates a picker initialized at `current` inside `registry`.
    #[must_use]
    pub fn open(current: &str, registry: &R) -> Self {
        let needle = current.trim();
        let selected = (0..registry.entry_count())
            .find(|&idx| {
                registry
                    .entry_name_at(idx)
                    .is_some_and(|name| name.eq_ignore_ascii_case(needle))
            })
            .unwrap_or(0);
        Self {
            original: current.to_owned(),
            selected,
            _marker: std::marker::PhantomData,
        }
    }

    /// Moves selection by `delta` (wrapping around) and returns the newly highlighted name.
    pub fn move_by(&mut self, delta: isize, registry: &R) -> Option<String> {
        let idx = wrap_index(self.selected, delta, registry.entry_count())?;
        let name = registry.entry_name_at(idx)?.to_owned();
        self.selected = idx;
        Some(name)
    }

    /// Returns the currently highlighted item name (falling back to `original`).
    #[must_use]
    pub fn current_selection(&self, registry: &R) -> String {
        registry
            .entry_name_at(self.selected)
            .map_or_else(|| self.original.clone(), str::to_owned)
    }

    /// Processes a keyboard event using `[common.nav]`, `[common.modal]`, and a pre-dispatched
    /// `[common.global]` outcome.
    pub fn handle_key(
        &mut self,
        common: &mut CommonKeymap,
        global: &DispatchOutcome<CommonGlobalAction>,
        key: KeyEvent,
        registry: &R,
    ) -> R::Outcome {
        if matches!(global, DispatchOutcome::Pending(_)) {
            return R::outcome_unhandled();
        }
        if matches!(
            global,
            DispatchOutcome::Matched(CommonGlobalAction::Dismiss)
        ) {
            return R::outcome_cancel(self.original.clone());
        }
        if common.modal.is_pending() {
            return R::outcome_modal_key(&mut common.modal, key);
        }
        match handle_list_picker_key(&mut common.nav, global, key) {
            ListPickerAction::Cancel => R::outcome_cancel(self.original.clone()),
            ListPickerAction::Confirm => R::outcome_apply(self.current_selection(registry)),
            ListPickerAction::Move(delta) => self
                .move_by(delta, registry)
                .map_or_else(R::outcome_unhandled, R::outcome_moved),
            ListPickerAction::QueryChanged => R::outcome_unhandled(),
            ListPickerAction::Unhandled => {
                if common.nav.is_pending() {
                    R::outcome_unhandled()
                } else {
                    R::outcome_modal_key(&mut common.modal, key)
                }
            }
        }
    }
}

pub(crate) fn map_visible_named_rows<E: crate::custom_file::NamedEntry, R>(
    entries: &[E],
    (start, end): (usize, usize),
    (selected, original): (usize, &str),
    render_row: impl Fn(&E, bool, bool) -> R,
) -> Vec<R> {
    entries[start..end]
        .iter()
        .enumerate()
        .map(|(rel_idx, entry)| {
            render_row(
                entry,
                start + rel_idx == selected,
                entry.entry_name().eq_ignore_ascii_case(original),
            )
        })
        .collect()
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

/// Returns `true` when `key` is a bare printable character (no `Ctrl` or `Alt` modifiers and
/// not a control character), intended for direct text entry in filterable inputs.
#[must_use]
pub const fn is_bare_printable_char(key: KeyEvent) -> bool {
    matches!(key.code, KeyCode::Char(ch) if !ch.is_control())
        && !key.modifiers.contains(Modifiers::CONTROL)
        && !key.modifiers.contains(Modifiers::ALT)
}

/// Maps a key event for a non-filterable list picker using `[common.nav]` and a pre-dispatched
/// `[common.global]` outcome.
///
/// Honors `[common.global]` (`Pending` short-circuits, `FocusNext`/`FocusPrev` cycle, `Dismiss`
/// cancels) without re-dispatching `common.global`, then falls back to `[common.nav]` (`Cancel`,
/// `Confirm`, `MoveUp`, `MoveDown`).
pub fn handle_list_picker_key(
    nav: &mut Keymap<CommonNavAction>,
    global: &DispatchOutcome<CommonGlobalAction>,
    key: KeyEvent,
) -> ListPickerAction {
    match global {
        DispatchOutcome::Pending(_) => return ListPickerAction::Unhandled,
        DispatchOutcome::Matched(CommonGlobalAction::FocusNext) => {
            return ListPickerAction::Move(1);
        }
        DispatchOutcome::Matched(CommonGlobalAction::FocusPrev) => {
            return ListPickerAction::Move(-1);
        }
        DispatchOutcome::Matched(CommonGlobalAction::Dismiss) => return ListPickerAction::Cancel,
        DispatchOutcome::Unmatched
        | DispatchOutcome::Matched(CommonGlobalAction::Quit | CommonGlobalAction::Redraw) => {}
    }
    match nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Cancel) => ListPickerAction::Cancel,
        DispatchOutcome::Matched(CommonNavAction::Confirm) => ListPickerAction::Confirm,
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => ListPickerAction::Move(1),
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => ListPickerAction::Move(-1),
        DispatchOutcome::Matched(_) | DispatchOutcome::Pending(_) | DispatchOutcome::Unmatched => {
            ListPickerAction::Unhandled
        }
    }
}

/// Maps a key event for a filterable list picker using [`CommonKeymap`] and [`apply_line_key`].
///
/// Bare printable characters route directly to `query` editing so letters like `j`/`k`/`q` filter
/// the list rather than triggering navigation or cancel bindings.
pub fn handle_filterable_picker_key(
    common: &mut CommonKeymap,
    query: &mut String,
    key: KeyEvent,
) -> ListPickerAction {
    if !common.nav.is_pending() && !common.composer.is_pending() && is_bare_printable_char(key) {
        return apply_filter_line_key(query, key);
    }
    if common.composer.is_pending() {
        if let Some(action) = dispatch_filterable_composer(&mut common.composer, query, key) {
            return action;
        }
        if let Some(action) = dispatch_filterable_nav(&mut common.nav, key) {
            return action;
        }
        return apply_filter_line_key(query, key);
    }
    if let Some(action) = dispatch_filterable_nav(&mut common.nav, key) {
        return action;
    }
    if let Some(action) = dispatch_filterable_composer(&mut common.composer, query, key) {
        return action;
    }
    apply_filter_line_key(query, key)
}

fn dispatch_filterable_nav(
    nav: &mut Keymap<CommonNavAction>,
    key: KeyEvent,
) -> Option<ListPickerAction> {
    match nav.dispatch(key) {
        DispatchOutcome::Matched(CommonNavAction::Cancel) => Some(ListPickerAction::Cancel),
        DispatchOutcome::Matched(CommonNavAction::Confirm) => Some(ListPickerAction::Confirm),
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => Some(ListPickerAction::Move(-1)),
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => Some(ListPickerAction::Move(1)),
        DispatchOutcome::Pending(_) => Some(ListPickerAction::Unhandled),
        DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => None,
    }
}

fn dispatch_filterable_composer(
    composer: &mut Keymap<CommonComposerAction>,
    query: &mut String,
    key: KeyEvent,
) -> Option<ListPickerAction> {
    match composer.dispatch(key) {
        DispatchOutcome::Matched(CommonComposerAction::ClearInput) => {
            if query.is_empty() {
                Some(ListPickerAction::Unhandled)
            } else {
                query.clear();
                Some(ListPickerAction::QueryChanged)
            }
        }
        DispatchOutcome::Pending(_) => Some(ListPickerAction::Unhandled),
        DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => None,
    }
}

fn apply_filter_line_key(query: &mut String, key: KeyEvent) -> ListPickerAction {
    if apply_line_key(query, key) {
        ListPickerAction::QueryChanged
    } else {
        ListPickerAction::Unhandled
    }
}

#[cfg(test)]
mod tests {
    use ratatui::layout::{Position, Rect};
    use termina::event::{KeyCode, KeyEvent, Modifiers};

    use super::{
        ListPickerAction, clamp_index, handle_filterable_picker_key, handle_list_picker_key,
        hit_list_row, list_window, wrap_index,
    };
    use crate::keymap::{CommonKeymap, KeymapFile, KeymapPreset};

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
    fn clamp_index_reexport_clamps_at_boundaries() {
        assert_eq!(clamp_index(0, 1, 0), None);
        assert_eq!(clamp_index(0, -1, 4), Some(0));
        assert_eq!(clamp_index(3, 1, 4), Some(3));
        assert_eq!(clamp_index(1, 1, 4), Some(2));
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

    fn dispatch_list_picker(common: &mut CommonKeymap, key: KeyEvent) -> ListPickerAction {
        let global = common.global.dispatch(key);
        handle_list_picker_key(&mut common.nav, &global, key)
    }

    #[test]
    fn handle_list_picker_key_maps_navigation_confirm_and_cancel() {
        let none = Modifiers::NONE;
        let ctrl = Modifiers::CONTROL;
        let mut common = CommonKeymap::from_preset(KeymapPreset::Vim);

        assert_eq!(
            dispatch_list_picker(&mut common, KeyEvent::new(KeyCode::Escape, none)),
            ListPickerAction::Cancel
        );
        assert_eq!(
            dispatch_list_picker(&mut common, KeyEvent::new(KeyCode::Char('q'), none)),
            ListPickerAction::Cancel
        );
        assert_eq!(
            dispatch_list_picker(&mut common, KeyEvent::new(KeyCode::Enter, none)),
            ListPickerAction::Confirm
        );
        for key in [
            KeyEvent::new(KeyCode::Tab, none),
            KeyEvent::new(KeyCode::Down, none),
            KeyEvent::new(KeyCode::Char('j'), none),
            KeyEvent::new(KeyCode::Char('n'), ctrl),
        ] {
            assert_eq!(
                dispatch_list_picker(&mut common, key),
                ListPickerAction::Move(1)
            );
        }
        for key in [
            KeyEvent::new(KeyCode::BackTab, Modifiers::SHIFT),
            KeyEvent::new(KeyCode::Up, none),
            KeyEvent::new(KeyCode::Char('k'), none),
            KeyEvent::new(KeyCode::Char('p'), ctrl),
        ] {
            assert_eq!(
                dispatch_list_picker(&mut common, key),
                ListPickerAction::Move(-1)
            );
        }
        assert_eq!(
            dispatch_list_picker(&mut common, KeyEvent::new(KeyCode::Char('x'), none)),
            ListPickerAction::Unhandled
        );
    }

    #[test]
    fn handle_filterable_picker_key_edits_query_and_handles_navigation() {
        let none = Modifiers::NONE;
        let ctrl = Modifiers::CONTROL;
        let mut common = CommonKeymap::from_preset(KeymapPreset::Vim);
        let mut query = String::new();
        let cases = [
            (KeyCode::Char('q'), none, ListPickerAction::QueryChanged),
            (KeyCode::Char('k'), none, ListPickerAction::QueryChanged),
            (KeyCode::Backspace, none, ListPickerAction::QueryChanged),
            (KeyCode::Down, none, ListPickerAction::Move(1)),
            (KeyCode::Char('n'), ctrl, ListPickerAction::Move(1)),
            (KeyCode::Up, none, ListPickerAction::Move(-1)),
            (KeyCode::Char('p'), ctrl, ListPickerAction::Move(-1)),
            (KeyCode::Enter, none, ListPickerAction::Confirm),
            (KeyCode::Escape, none, ListPickerAction::Cancel),
            (KeyCode::Function(1), none, ListPickerAction::Unhandled),
        ];
        for (code, mods, expected) in cases {
            assert_eq!(
                handle_filterable_picker_key(&mut common, &mut query, KeyEvent::new(code, mods)),
                expected
            );
        }
        assert_eq!(query, "q");
        assert_eq!(
            handle_filterable_picker_key(
                &mut common,
                &mut query,
                KeyEvent::new(KeyCode::Char('u'), ctrl),
            ),
            ListPickerAction::QueryChanged
        );
        assert_eq!(query, "");
    }

    #[test]
    fn handle_list_picker_key_respects_preset_nav_keymap() {
        let none = Modifiers::NONE;
        let mut default = CommonKeymap::from_preset(KeymapPreset::Default);
        assert_eq!(
            dispatch_list_picker(&mut default, KeyEvent::new(KeyCode::Char('j'), none)),
            ListPickerAction::Unhandled
        );
        assert_eq!(
            dispatch_list_picker(&mut default, KeyEvent::new(KeyCode::Char('q'), none)),
            ListPickerAction::Unhandled
        );
        assert_eq!(
            dispatch_list_picker(&mut default, KeyEvent::new(KeyCode::Down, none)),
            ListPickerAction::Move(1)
        );
        assert_eq!(
            dispatch_list_picker(&mut default, KeyEvent::new(KeyCode::Escape, none)),
            ListPickerAction::Cancel
        );
        assert_eq!(
            dispatch_list_picker(&mut default, KeyEvent::new(KeyCode::Tab, none)),
            ListPickerAction::Move(1)
        );

        let mut vim = CommonKeymap::from_preset(KeymapPreset::Vim);
        assert_eq!(
            dispatch_list_picker(&mut vim, KeyEvent::new(KeyCode::Char('j'), none)),
            ListPickerAction::Move(1)
        );
        assert_eq!(
            dispatch_list_picker(&mut vim, KeyEvent::new(KeyCode::Char('q'), none)),
            ListPickerAction::Cancel
        );
    }

    #[test]
    fn handle_filterable_picker_key_completes_nav_and_composer_chords_without_typing() {
        let none = Modifiers::NONE;
        let ctrl = Modifiers::CONTROL;
        let file = KeymapFile::parse_toml(
            "[common.nav]\nmove_down = \"Ctrl+X n\"\n\
             [common.composer]\nclear_input = \"Ctrl+U c\"\n",
        );
        let mut common = CommonKeymap::load(KeymapPreset::Default, &file);
        let mut query = "abc".to_owned();

        // Nav chord: Ctrl+X holds pending without mutating query; `n` completes Move(1).
        assert_eq!(
            handle_filterable_picker_key(
                &mut common,
                &mut query,
                KeyEvent::new(KeyCode::Char('x'), ctrl),
            ),
            ListPickerAction::Unhandled
        );
        assert_eq!(query, "abc");
        assert!(common.nav.is_pending());
        assert_eq!(
            handle_filterable_picker_key(
                &mut common,
                &mut query,
                KeyEvent::new(KeyCode::Char('n'), none),
            ),
            ListPickerAction::Move(1)
        );
        assert_eq!(query, "abc");
        assert!(!common.nav.is_pending());

        // Composer chord: Ctrl+U holds pending without mutating query; `c` clears query.
        assert_eq!(
            handle_filterable_picker_key(
                &mut common,
                &mut query,
                KeyEvent::new(KeyCode::Char('u'), ctrl),
            ),
            ListPickerAction::Unhandled
        );
        assert_eq!(query, "abc");
        assert!(common.composer.is_pending());
        assert_eq!(
            handle_filterable_picker_key(
                &mut common,
                &mut query,
                KeyEvent::new(KeyCode::Char('c'), none),
            ),
            ListPickerAction::QueryChanged
        );
        assert_eq!(query, "");
        assert!(!common.composer.is_pending());
    }
}
