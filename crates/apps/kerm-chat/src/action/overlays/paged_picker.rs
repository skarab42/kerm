//! Single-pass `[common.composer]` + `[common.nav]` + line-editing dispatch for paged filterable
//! list pickers (`BrowseChannels`, `MoveThread`) and shared selection stepping.

use kerm_tui::{
    ChordEventExt, CommonComposerAction, CommonModalAction, CommonNavAction, DispatchOutcome,
    KeyInput, Keymap, LayerMatch, event::KeyEvent,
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

/// Outcome of dispatching an extra modal layer alongside a paged filterable picker in one pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::action) enum PagedPickerOr<E> {
    Extra(E),
    Picker(PagedPickerOutcome),
}

/// Dispatches `[common.composer]`, `[common.nav]`, and single-line query editing in a single pass
/// (never double-dispatching either keymap on the same [`KeyEvent`]).
pub(in crate::action) fn dispatch_paged_filterable_picker_key(
    common: &mut kerm_tui::CommonKeymap,
    query: &mut String,
    key: KeyEvent,
) -> PagedPickerOutcome {
    match dispatch_paged_filterable_picker_key_with(common, query, key, |_, _| {
        LayerMatch::<()>::None
    }) {
        PagedPickerOr::Picker(outcome) => outcome,
        PagedPickerOr::Extra(()) => PagedPickerOutcome::Handled,
    }
}

enum PagedKey<E> {
    Extra(E),
    Composer(CommonComposerAction),
    Nav(CommonNavAction),
}

/// Dispatches a higher-priority modal layer (`probe_extra`) together with `[common.composer]`,
/// `[common.nav]`, and single-line query editing in a single atomic [`kerm_tui::ChordState`] pass.
pub(in crate::action) fn dispatch_paged_filterable_picker_key_with<E: Copy>(
    common: &mut kerm_tui::CommonKeymap,
    query: &mut String,
    key: KeyEvent,
    mut probe_extra: impl FnMut(&Keymap<CommonModalAction>, &[KeyInput]) -> LayerMatch<E>,
) -> PagedPickerOr<E> {
    if common.chord.is_pending() || !kerm_tui::is_bare_printable_char(key) {
        let allow_clear = !query.is_empty();
        let modal = &common.modal;
        let composer = &common.composer;
        let nav = &common.nav;
        match common.chord.dispatch_key_layers(key, |seq| {
            probe_extra(modal, seq)
                .map(PagedKey::Extra)
                .or_else(|| {
                    if allow_clear {
                        composer
                            .probe_filtered(seq, |a| matches!(a, CommonComposerAction::ClearInput))
                            .map(PagedKey::Composer)
                    } else {
                        LayerMatch::None
                    }
                })
                .or_else(|| {
                    nav.probe_filtered(seq, |a| map_paged_picker_nav(*a).is_some())
                        .map(PagedKey::Nav)
                })
        }) {
            DispatchOutcome::Matched(PagedKey::Extra(action)) => {
                return PagedPickerOr::Extra(action);
            }
            DispatchOutcome::Matched(PagedKey::Composer(CommonComposerAction::ClearInput)) => {
                query.clear();
                return PagedPickerOr::Picker(PagedPickerOutcome::QueryChanged);
            }
            DispatchOutcome::Matched(PagedKey::Nav(action)) => {
                if let Some(outcome) = map_paged_picker_nav(action) {
                    return PagedPickerOr::Picker(outcome);
                }
            }
            DispatchOutcome::Pending(_) | DispatchOutcome::Aborted => {
                return PagedPickerOr::Picker(PagedPickerOutcome::Handled);
            }
            DispatchOutcome::Matched(_) | DispatchOutcome::Unmatched => {}
        }
    }
    let before = query.clone();
    let outcome = if kerm_tui::apply_line_key(query, key) && *query != before {
        PagedPickerOutcome::QueryChanged
    } else {
        PagedPickerOutcome::Handled
    };
    PagedPickerOr::Picker(outcome)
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
