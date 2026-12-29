//! Dynamic keymap-driven modal footer builders shared across `kerm-chat` overlays.

use kerm_tui::{
    CommonModalAction, modal_cancel_key, modal_confirm_key, modal_filterable_cancel_key,
    modal_filterable_confirm_key, modal_filterable_nav_ud_key, modal_nav_lr_key, modal_nav_ud_key,
    modal_picker_nav_key, pair_key,
};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use super::render_modal_footer;
use crate::state::AppState;

/// Appends `(key, label)` when `key` is bound, omitting unbound actions cleanly.
pub(crate) fn push_footer_key(
    items: &mut Vec<(String, String)>,
    key: Option<String>,
    label: impl Into<String>,
) {
    if let Some(key) = key {
        items.push((key, label.into()));
    }
}

/// Appends a modal-local literal shortcut `(key, label)` that is not backed by `Keymap`.
pub(crate) fn push_footer_literal(
    items: &mut Vec<(String, String)>,
    key: &str,
    label: impl Into<String>,
) {
    items.push((key.to_owned(), label.into()));
}

/// Renders owned `(key, label)` pairs via [`render_modal_footer`].
pub(crate) fn render_owned_modal_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    items: &[(String, String)],
    state: &AppState,
) {
    let refs: Vec<(&str, &str)> = items
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    render_modal_footer(frame, area, &refs, state);
}

/// Declarative keycap source for [`render_footer_spec`].
#[derive(Clone, Copy)]
pub(crate) enum FooterKey {
    /// Modal-local literal shortcut not backed by `Keymap`.
    Lit(&'static str),
    /// Vertical navigation pair (`MoveUp`/`MoveDown`).
    NavUd,
    /// Non-printable vertical navigation pair for filterable text-input modals.
    FilterableNavUd,
    /// Horizontal navigation pair (`MoveLeft`/`MoveRight`).
    NavLr,
    /// Primary modal toggle key (`[common.modal] toggle`).
    Toggle,
    /// Primary confirm key (`Confirm`).
    Confirm,
    /// Primary confirm key paired with a modal-local literal alias (e.g. `↵/g`, `↵/o`).
    ConfirmOr(&'static str),
    /// Primary cancel/dismiss key (`Dismiss`, falling back to `Cancel`).
    Cancel,
    /// Primary cancel/dismiss key for filterable text-input modals.
    FilterableCancel,
    /// Modal-local literal cancel alias paired with the active cancel/dismiss key (e.g. `n/Esc`).
    CancelOr(&'static str),
}

fn resolve_footer_spec(entries: &[(FooterKey, &str)], state: &AppState) -> Vec<(String, String)> {
    let common = &state.keymap.common;
    let mut items = Vec::with_capacity(entries.len());
    for &(kind, i18n) in entries {
        let key = match kind {
            FooterKey::Lit(lit) => Some(lit.to_owned()),
            FooterKey::NavUd => modal_nav_ud_key(common),
            FooterKey::FilterableNavUd => modal_filterable_nav_ud_key(common),
            FooterKey::NavLr => modal_nav_lr_key(common),
            FooterKey::Toggle => common.modal.primary_key(CommonModalAction::Toggle),
            FooterKey::Confirm => modal_confirm_key(common),
            FooterKey::ConfirmOr(alias) => {
                pair_key(modal_confirm_key(common), Some(alias.to_owned()))
            }
            FooterKey::Cancel => modal_cancel_key(common),
            FooterKey::FilterableCancel => modal_filterable_cancel_key(common),
            FooterKey::CancelOr(alias) => {
                pair_key(Some(alias.to_owned()), modal_cancel_key(common))
            }
        };
        push_footer_key(&mut items, key, t!(i18n));
    }
    items
}

/// Resolves and renders a declarative slice of `(FooterKey, i18n_key)` entries.
pub(crate) fn render_footer_spec(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    entries: &[(FooterKey, &str)],
) {
    let items = resolve_footer_spec(entries, state);
    render_owned_modal_footer(frame, area, &items, state);
}

/// Navigation/input mode for [`render_nav_confirm_cancel_footer`] and
/// [`render_nav_tab_confirm_cancel_footer`].
#[derive(Clone, Copy)]
pub(crate) enum ModalNavMode {
    /// Non-filterable vertical list navigation (`↑/↓`, `k/j`).
    Vertical,
    /// Filterable text-input picker where bare printable chars type into the query box.
    Filterable,
    /// Simple picker navigation (`Tab/↑↓`, `Tab/k/j`) driven by `dispatch_simple_list_picker`.
    Picker,
}

fn resolve_standard_keys(
    state: &AppState,
    nav_mode: ModalNavMode,
) -> (Option<String>, Option<String>, Option<String>) {
    let common = &state.keymap.common;
    match nav_mode {
        ModalNavMode::Vertical => (
            modal_nav_ud_key(common),
            modal_confirm_key(common),
            modal_cancel_key(common),
        ),
        ModalNavMode::Filterable => (
            modal_filterable_nav_ud_key(common),
            modal_filterable_confirm_key(common),
            modal_filterable_cancel_key(common),
        ),
        ModalNavMode::Picker => (
            modal_picker_nav_key(common),
            modal_confirm_key(common),
            modal_cancel_key(common),
        ),
    }
}

/// Renders a standard `nav · confirm · cancel` modal footer from `state.keymap.common`.
pub(crate) fn render_nav_confirm_cancel_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    nav_mode: ModalNavMode,
    (nav_label, confirm_label, cancel_label): (&str, &str, &str),
) {
    let (nav_key, confirm_key, cancel_key) = resolve_standard_keys(state, nav_mode);
    let mut items = Vec::with_capacity(3);
    push_footer_key(&mut items, nav_key, nav_label);
    push_footer_key(&mut items, confirm_key, confirm_label);
    push_footer_key(&mut items, cancel_key, cancel_label);
    render_owned_modal_footer(frame, area, &items, state);
}

/// Renders a `nav · Tab · confirm · cancel` modal footer where `Tab` is a modal-local literal
/// shortcut (e.g. toggling filters, GM peers, or custom input focus).
pub(crate) fn render_nav_tab_confirm_cancel_footer(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &AppState,
    nav_mode: ModalNavMode,
    (nav_label, tab_label, confirm_label, cancel_label): (&str, &str, &str, &str),
) {
    let (nav_key, confirm_key, cancel_key) = resolve_standard_keys(state, nav_mode);
    let mut items = Vec::with_capacity(4);
    push_footer_key(&mut items, nav_key, nav_label);
    push_footer_literal(&mut items, "Tab", tab_label);
    push_footer_key(&mut items, confirm_key, confirm_label);
    push_footer_key(&mut items, cancel_key, cancel_label);
    render_owned_modal_footer(frame, area, &items, state);
}
