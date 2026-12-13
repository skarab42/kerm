//! `/update` command, interactive update modal, and post-update "What's new" reducer handlers.

use crossterm::event::KeyEvent;
use kerm_core::UpdateCheckFrequency;
use kerm_tui::{
    CommonGlobalAction, DispatchOutcome, UpdateModalOutcome, UpdateModalState,
    WhatsNewModalOutcome, begin_update_modal_install,
};
use rust_i18n::t;

use super::{Effect, SessionEffect};
use crate::state::{AppState, Overlay};

pub(super) fn cmd_update(state: &mut AppState, arg: Option<&str>) -> Vec<Effect> {
    let Some(raw) = arg.map(str::trim).filter(|s| !s.is_empty()) else {
        state.open_overlay(Overlay::Update(UpdateModalState::checking()));
        return vec![Effect::Session(SessionEffect::CheckForUpdate)];
    };
    let Some(freq) = UpdateCheckFrequency::parse_name(raw) else {
        state.set_error(t!("update.freq_invalid", value = raw).into_owned());
        return Vec::new();
    };
    state.update_check = freq;
    if freq == UpdateCheckFrequency::Off {
        state.available_update_version = None;
    }
    state.set_info(t!("update.freq_updated", freq = freq.as_str()).into_owned());
    vec![Effect::Session(SessionEffect::SaveUpdateCheck(freq))]
}

pub(super) fn handle_update_modal_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    let max_scroll = state.layout.get().overlay_max_scroll;
    let Overlay::Update(modal) = &mut state.overlay else {
        return Vec::new();
    };
    match kerm_tui::handle_update_modal_key(
        modal,
        max_scroll,
        &mut state.keymap.common,
        common_outcome,
        key,
    ) {
        UpdateModalOutcome::Close => {
            state.dismiss_overlay();
            Vec::new()
        }
        UpdateModalOutcome::Install => begin_update_modal_install(modal)
            .map_or_else(Vec::new, |rel| {
                vec![Effect::Session(SessionEffect::InstallUpdate(rel))]
            }),
        UpdateModalOutcome::Scroll(_) | UpdateModalOutcome::Unhandled => Vec::new(),
    }
}

pub(super) fn handle_whats_new_modal_key(
    state: &mut AppState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    let max_scroll = state.layout.get().overlay_max_scroll;
    let Overlay::WhatsNew(modal) = &mut state.overlay else {
        return Vec::new();
    };
    if matches!(
        kerm_tui::handle_whats_new_modal_key(
            modal,
            max_scroll,
            &mut state.keymap.common,
            common_outcome,
            key,
        ),
        WhatsNewModalOutcome::Close
    ) {
        state.dismiss_overlay();
    }
    Vec::new()
}
