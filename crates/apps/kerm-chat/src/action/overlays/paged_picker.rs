//! Single-pass `[common.composer]` + `[common.nav]` + line-editing dispatch for paged filterable
//! list pickers (`BrowseChannels`, `MoveThread`) and shared selection stepping.

use kerm_tui::{
    CommonComposerAction, CommonNavAction, DispatchOutcome, LayerMatch, event::KeyEvent,
};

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
    enum PagedKey {
        Composer(CommonComposerAction),
        Nav(CommonNavAction),
    }

    if common.chord.is_pending() || !kerm_tui::is_bare_printable_char(key) {
        let allow_clear = !query.is_empty();
        match common.chord.dispatch_layers(key, |seq| {
            let composer = if allow_clear {
                common
                    .composer
                    .probe_filtered(seq, |a| matches!(a, CommonComposerAction::ClearInput))
                    .map(PagedKey::Composer)
            } else {
                LayerMatch::None
            };
            composer.or_else(|| common.nav.probe(seq).map(PagedKey::Nav))
        }) {
            DispatchOutcome::Matched(PagedKey::Composer(CommonComposerAction::ClearInput)) => {
                query.clear();
                return PagedPickerOutcome::QueryChanged;
            }
            DispatchOutcome::Matched(PagedKey::Nav(action)) => {
                if let Some(outcome) = map_paged_picker_nav(action) {
                    return outcome;
                }
            }
            DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => {
                return PagedPickerOutcome::Handled;
            }
            DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => {}
        }
    }
    let before = query.clone();
    if kerm_tui::apply_line_key(query, key) && *query != before {
        PagedPickerOutcome::QueryChanged
    } else {
        PagedPickerOutcome::Handled
    }
}

const fn map_paged_picker_nav(action: CommonNavAction) -> Option<PagedPickerOutcome> {
    match action {
        CommonNavAction::Cancel => Some(PagedPickerOutcome::Cancel),
        CommonNavAction::Confirm => Some(PagedPickerOutcome::Confirm),
        CommonNavAction::MoveUp => Some(PagedPickerOutcome::Move(-1)),
        CommonNavAction::MoveDown => Some(PagedPickerOutcome::Move(1)),
        CommonNavAction::PageUp => Some(PagedPickerOutcome::Page(-1)),
        CommonNavAction::PageDown => Some(PagedPickerOutcome::Page(1)),
        CommonNavAction::HalfPageUp => Some(PagedPickerOutcome::HalfPage(-1)),
        CommonNavAction::HalfPageDown => Some(PagedPickerOutcome::HalfPage(1)),
        CommonNavAction::JumpTop => Some(PagedPickerOutcome::JumpTop),
        CommonNavAction::JumpBottom => Some(PagedPickerOutcome::JumpBottom),
        CommonNavAction::MoveLeft | CommonNavAction::MoveRight => None,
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
