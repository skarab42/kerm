//! `/update` command, interactive update modal, and post-update "What's new" reducer handlers.

use crossterm::event::KeyEvent;
use kerm_core::UpdateCheckFrequency;
use kerm_tui::{
    CommonGlobalAction, DispatchOutcome, UpdateModalOutcome, UpdateModalState,
    WhatsNewModalOutcome, WhatsNewModalState, begin_update_modal_install,
};
use rust_i18n::t;

use super::Effect;
use crate::state::{AppState, Overlay};

pub(super) fn cmd_update(state: &mut AppState, raw_arg: &str) -> Vec<Effect> {
    let trimmed = raw_arg.trim();
    if trimmed.is_empty() {
        state.keymap.reset_pending();
        state.overlay = Overlay::Update(UpdateModalState::checking());
        state.sync_composer_focus();
        return vec![Effect::CheckForUpdate];
    }
    let Some(freq) = UpdateCheckFrequency::parse_name(trimmed) else {
        state.set_error_banner(t!("update.freq_invalid", value = trimmed).into_owned());
        return Vec::new();
    };
    state.update_check = freq;
    if freq == UpdateCheckFrequency::Off {
        state.available_update_version = None;
    }
    state.set_info_banner(t!("update.freq_updated", freq = freq.as_str()).into_owned());
    vec![Effect::SaveUpdateCheck(freq)]
}

pub(super) fn handle_update_key(
    state: &mut AppState,
    mut modal: UpdateModalState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    let max_scroll = state.layout.get().overlay_max_scroll;
    match kerm_tui::handle_update_modal_key(
        &mut modal,
        max_scroll,
        &mut state.keymap.common,
        common_outcome,
        key,
    ) {
        UpdateModalOutcome::Close => Vec::new(),
        UpdateModalOutcome::Install => {
            let effects = begin_update_modal_install(&mut modal)
                .map_or_else(Vec::new, |rel| vec![Effect::InstallUpdate(rel)]);
            state.overlay = Overlay::Update(modal);
            effects
        }
        UpdateModalOutcome::Scroll(_) | UpdateModalOutcome::Unhandled => {
            state.overlay = Overlay::Update(modal);
            Vec::new()
        }
    }
}

pub(super) fn handle_whats_new_key(
    state: &mut AppState,
    mut modal: WhatsNewModalState,
    key: KeyEvent,
    common_outcome: &DispatchOutcome<CommonGlobalAction>,
) -> Vec<Effect> {
    let max_scroll = state.layout.get().overlay_max_scroll;
    if !matches!(
        kerm_tui::handle_whats_new_modal_key(
            &mut modal,
            max_scroll,
            &mut state.keymap.common,
            common_outcome,
            key,
        ),
        WhatsNewModalOutcome::Close
    ) {
        state.overlay = Overlay::WhatsNew(modal);
    }
    Vec::new()
}

pub(super) fn apply_event(state: &mut AppState, event: kerm_core::UpdateEvent) -> Vec<Effect> {
    let modal = match &mut state.overlay {
        Overlay::Update(m) => Some(m),
        _ => None,
    };
    kerm_tui::apply_update_event(
        state.update_check,
        &mut state.available_update_version,
        modal,
        event,
    );
    Vec::new()
}
