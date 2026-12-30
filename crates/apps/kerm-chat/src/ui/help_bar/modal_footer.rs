//! Dynamic keymap-driven modal footer builders shared across `kerm-chat` overlays.

use kerm_tui::{
    CommonModalAction, modal_cancel_key, modal_confirm_key, modal_filter_lr_key,
    modal_filterable_cancel_key, modal_filterable_confirm_key, modal_filterable_nav_ud_key,
    modal_focus_next_key, modal_nav_lr_key, modal_nav_ud_key, modal_picker_nav_key, pair_key,
};
use ratatui::{Frame, layout::Rect};
use rust_i18n::t;

use super::render_modal_footer;
use crate::{
    keymap::{ChatChannelInfoAction, ChatModalAction, ChatPinnedAction, ChatRemindersAction},
    state::AppState,
};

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
    /// Vertical navigation pair (`MoveUp`/`MoveDown`).
    NavUd,
    /// Non-printable vertical navigation pair for filterable text-input modals.
    FilterableNavUd,
    /// Horizontal navigation pair (`MoveLeft`/`MoveRight`).
    NavLr,
    /// Primary focus-cycle key (`[common.global] focus_next`).
    FocusNext,
    /// Primary filter-cycle pair (`[common.modal] filter_prev`/`filter_next`).
    FilterLr,
    /// Primary modal toggle key (`[common.modal] toggle`).
    Toggle,
    /// Primary confirm key (`Confirm`).
    Confirm,
    /// Non-printable confirm key (`Confirm`) for filterable text-input modals.
    FilterableConfirm,
    /// Primary yes/confirm pair (`[common.modal] confirm_yes` paired with `Confirm`).
    ConfirmYesOrConfirm,
    /// Primary no/cancel pair (`[common.modal] confirm_no` paired with `Dismiss`/`Cancel`).
    ConfirmNoOrCancel,
    /// Primary cancel/dismiss key (`Dismiss`, falling back to `Cancel`).
    Cancel,
    /// Primary cancel/dismiss key for filterable text-input modals.
    FilterableCancel,
    /// Modal action from `[chat.modals]`.
    Modal(ChatModalAction),
    /// Channel Info modal action from `[chat.channel_info]`.
    ChannelInfo(ChatChannelInfoAction),
    /// Pinned Posts jump key (`Confirm` paired with `[chat.pinned] jump`).
    PinnedJump,
    /// Pinned Posts unpin key (`[chat.pinned] unpin`).
    PinnedUnpin,
    /// Reminders open key (`Confirm` paired with `[chat.reminders] open`).
    RemindersOpen,
    /// Reminders cancel/delete key (`[chat.reminders] delete`).
    RemindersDelete,
}

fn resolve_footer_spec(entries: &[(FooterKey, &str)], state: &AppState) -> Vec<(String, String)> {
    let km = &state.keymap;
    let common = &km.common;
    let mut items = Vec::with_capacity(entries.len());
    for &(kind, i18n) in entries {
        let key = match kind {
            FooterKey::NavUd => modal_nav_ud_key(common),
            FooterKey::FilterableNavUd => modal_filterable_nav_ud_key(common),
            FooterKey::NavLr => modal_nav_lr_key(common),
            FooterKey::FocusNext => modal_focus_next_key(common),
            FooterKey::FilterLr => modal_filter_lr_key(common),
            FooterKey::Toggle => common.modal.primary_key(CommonModalAction::Toggle),
            FooterKey::Confirm => modal_confirm_key(common),
            FooterKey::FilterableConfirm => modal_filterable_confirm_key(common),
            FooterKey::ConfirmYesOrConfirm => pair_key(
                common.modal.primary_key(CommonModalAction::ConfirmYes),
                modal_confirm_key(common),
            ),
            FooterKey::ConfirmNoOrCancel => pair_key(
                common.modal.primary_key(CommonModalAction::ConfirmNo),
                modal_cancel_key(common),
            ),
            FooterKey::Cancel => modal_cancel_key(common),
            FooterKey::FilterableCancel => modal_filterable_cancel_key(common),
            FooterKey::Modal(action) => km.modals.primary_key(action),
            FooterKey::ChannelInfo(action) => km.channel_info.primary_key(action),
            FooterKey::PinnedJump => pair_key(
                modal_confirm_key(common),
                km.pinned.primary_key(ChatPinnedAction::Jump),
            ),
            FooterKey::PinnedUnpin => km.pinned.primary_key(ChatPinnedAction::Unpin),
            FooterKey::RemindersOpen => pair_key(
                modal_confirm_key(common),
                km.reminders.primary_key(ChatRemindersAction::Open),
            ),
            FooterKey::RemindersDelete => km.reminders.primary_key(ChatRemindersAction::Delete),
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

/// Renders a `nav · focus_next · confirm · cancel` modal footer from `state.keymap.common`.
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
    push_footer_key(
        &mut items,
        modal_focus_next_key(&state.keymap.common),
        tab_label,
    );
    push_footer_key(&mut items, confirm_key, confirm_label);
    push_footer_key(&mut items, cancel_key, cancel_label);
    render_owned_modal_footer(frame, area, &items, state);
}
