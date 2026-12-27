//! Provisional workspace selection and activation after a successful load.

use kerm_chat_api::Subdomain;
use rust_i18n::t;

use super::{apply_workspace, handle_auth_failed};
use crate::{
    action::{Effect, SessionEffect, WorkspaceSwitchOutcome, flush_active_drafts},
    state::AppState,
};

pub(in crate::action) fn switch_to_workspace(
    state: &mut AppState,
    subdomain: Subdomain,
    display_name: &str,
) -> Vec<Effect> {
    if let Some(session) = state.sidebar_move.take() {
        session.cancel(&mut state.categories, &mut state.category_order);
        state.deferred_channels_refresh = false;
        state.rebuild_sidebar();
    }
    let request_id = state.workspace_switch_request_id.wrapping_add(1);
    state.workspace_switch_request_id = request_id;
    if state
        .active_server()
        .is_some_and(|active| active.name == subdomain)
    {
        state.set_info(t!("cmd.ws_already_active", name = display_name).into_owned());
        return Vec::new();
    }

    state.set_info(t!("cmd.ws_switching", name = display_name).into_owned());
    vec![Effect::Session(SessionEffect::SwitchWorkspace {
        subdomain,
        request_id,
    })]
}

pub(in crate::action) fn handle_workspace_switch(
    state: &mut AppState,
    outcome: WorkspaceSwitchOutcome,
) -> Vec<Effect> {
    let WorkspaceSwitchOutcome {
        request_id,
        result,
        env_path_display,
    } = outcome;
    if request_id != state.workspace_switch_request_id {
        return Vec::new();
    }
    match result {
        Ok(snapshot) => {
            let mut effects = flush_active_drafts(state);
            state.clear_composer();
            let generation = state.next_workspace_generation();
            effects.extend(apply_workspace(state, generation, *snapshot));
            if let Some(server) = state.active_server() {
                effects.push(Effect::Session(SessionEffect::SaveWorkspacePreference(
                    server.name.clone(),
                )));
            }
            effects
        }
        Err(err) if err.is_auth_or_scope_failure() => handle_auth_failed(
            state,
            state.workspace_generation,
            crate::i18n::format_load_error(&err),
            env_path_display,
        ),
        Err(err) => {
            state.workspace_switch_request_id = request_id.wrapping_add(1);
            state.set_error(crate::i18n::format_load_error(&err));
            Vec::new()
        }
    }
}
