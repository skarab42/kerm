//! Single-pass `[common.composer]` + `[common.nav]` + line-editing dispatch for paged filterable
//! list pickers (`BrowseChannels`, `MoveThread`) and shared selection stepping.

use kerm_tui::{CommonComposerAction, CommonNavAction, DispatchOutcome, event::KeyEvent};

use crate::state::{AppState, Overlay};

/// Outcome of dispatching `[common.composer]` + `[common.nav]` + line editing for a filterable
/// picker that also supports non-printable paging/jump actions (`BrowseChannels`, `MoveThread`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::action) enum PagedPickerOutcome {
    Cancel,
    Confirm,
    Move(isize),
    Page(isize),
    HalfPage(isize),
    JumpTop,
    JumpBottom,
    QueryChanged,
    Handled,
}

/// Dispatches `[common.composer]`, `[common.nav]`, and single-line query editing in a single pass
/// (never double-dispatching either keymap on the same [`KeyEvent`]).
pub(in crate::action) fn dispatch_paged_filterable_picker_key(
    common: &mut kerm_tui::CommonKeymap,
    query: &mut String,
    key: KeyEvent,
) -> PagedPickerOutcome {
    let non_printable = !kerm_tui::is_bare_printable_char(key);
    if !common.nav.is_pending() && (common.composer.is_pending() || non_printable) {
        let was_pending = common.composer.is_pending();
        match common.composer.dispatch(key) {
            DispatchOutcome::Matched(CommonComposerAction::ClearInput) => {
                if !query.is_empty() {
                    query.clear();
                    return PagedPickerOutcome::QueryChanged;
                }
                if was_pending {
                    return PagedPickerOutcome::Handled;
                }
            }
            DispatchOutcome::Pending(_) => return PagedPickerOutcome::Handled,
            DispatchOutcome::Unmatched if was_pending => return PagedPickerOutcome::Handled,
            DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => {}
        }
    }
    if !common.composer.is_pending() && (common.nav.is_pending() || non_printable) {
        let was_pending = common.nav.is_pending();
        if let Some(outcome) = map_paged_picker_nav(&common.nav.dispatch(key), was_pending) {
            return outcome;
        }
    }
    let before = query.clone();
    if kerm_tui::apply_line_key(query, key) && *query != before {
        PagedPickerOutcome::QueryChanged
    } else {
        PagedPickerOutcome::Handled
    }
}

const fn map_paged_picker_nav(
    outcome: &DispatchOutcome<CommonNavAction>,
    was_pending: bool,
) -> Option<PagedPickerOutcome> {
    match outcome {
        DispatchOutcome::Matched(CommonNavAction::Cancel) => Some(PagedPickerOutcome::Cancel),
        DispatchOutcome::Matched(CommonNavAction::Confirm) => Some(PagedPickerOutcome::Confirm),
        DispatchOutcome::Matched(CommonNavAction::MoveUp) => Some(PagedPickerOutcome::Move(-1)),
        DispatchOutcome::Matched(CommonNavAction::MoveDown) => Some(PagedPickerOutcome::Move(1)),
        DispatchOutcome::Matched(CommonNavAction::PageUp) => Some(PagedPickerOutcome::Page(-1)),
        DispatchOutcome::Matched(CommonNavAction::PageDown) => Some(PagedPickerOutcome::Page(1)),
        DispatchOutcome::Matched(CommonNavAction::HalfPageUp) => {
            Some(PagedPickerOutcome::HalfPage(-1))
        }
        DispatchOutcome::Matched(CommonNavAction::HalfPageDown) => {
            Some(PagedPickerOutcome::HalfPage(1))
        }
        DispatchOutcome::Matched(CommonNavAction::JumpTop) => Some(PagedPickerOutcome::JumpTop),
        DispatchOutcome::Matched(CommonNavAction::JumpBottom) => {
            Some(PagedPickerOutcome::JumpBottom)
        }
        DispatchOutcome::Pending(_) => Some(PagedPickerOutcome::Handled),
        DispatchOutcome::Unmatched if was_pending => Some(PagedPickerOutcome::Handled),
        DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => None,
    }
}

/// Wraps the active `ForwardPost` or `MoveThread` modal's target selection by `delta` within `0..len`.
pub(in crate::action) fn step_picker_selection(state: &mut AppState, delta: isize, len: usize) {
    let (selected, error, submitting) = match &mut state.overlay {
        Overlay::ForwardPost(m) => (&mut m.selected, &mut m.error, m.submitting),
        Overlay::MoveThread(m) => (&mut m.selected, &mut m.error, m.submitting),
        _ => return,
    };
    if !submitting
        && len > 0
        && let Some(next) = kerm_tui::wrap_index(*selected, delta, len)
    {
        *selected = next;
        *error = None;
    }
}
