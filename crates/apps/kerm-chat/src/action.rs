//! TEA actions, declarative effects, and top-level reducer dispatch.

mod ack;
#[cfg(test)]
mod ack_tests;
mod attach;
mod broadcast_confirm;
#[cfg(test)]
mod broadcast_confirm_tests;
mod browse_channels;
#[cfg(test)]
pub(crate) mod browse_channels_tests;
pub(crate) mod category_crud;
#[cfg(test)]
mod category_crud_tests;
pub(crate) mod category_manage;
#[cfg(test)]
mod category_manage_tests;
pub(crate) mod category_ops;
#[cfg(test)]
mod category_ops_tests;
#[cfg(test)]
mod channel_archive_privacy_tests;
mod channel_info;
#[cfg(test)]
pub(crate) mod channel_info_tests;
mod channel_manage;
#[cfg(test)]
mod channel_manage_tests;
mod channel_notify;
#[cfg(test)]
mod channel_notify_tests;
mod channel_preview;
mod commands;
mod composer_format;
#[cfg(test)]
mod composer_format_tests;
mod composer_input;
mod composer_submit;
mod dm;
#[cfg(test)]
mod dm_tests;
mod dm_visibility;
#[cfg(test)]
mod dm_visibility_tests;
mod drafts;
mod drafts_view;
#[cfg(test)]
mod drafts_view_tests;
mod edit_history;
#[cfg(test)]
mod edit_history_tests;
mod effects;
#[cfg(test)]
mod ephemeral_tests;
mod focus;
#[cfg(test)]
mod focus_tests;
mod forward_modal;
#[cfg(test)]
mod forward_modal_tests;
#[cfg(test)]
mod gm_picker_tests;
mod info_card;
#[cfg(test)]
mod inline_complete_tests;
#[cfg(test)]
mod inline_image_tests;
mod input;
mod jump;
mod keymap_cmd;
mod mark_all_read;
#[cfg(test)]
mod mark_all_read_tests;
mod media;
#[cfg(test)]
mod media_collapse_tests;
mod meet;
mod mention_search;
#[cfg(test)]
mod mention_search_tests;
mod messages_input;
mod mouse;
mod move_thread_modal;
#[cfg(test)]
mod move_thread_modal_tests;
mod mute;
mod notify;
#[cfg(test)]
mod notify_tests;
mod onboarding;
mod overlays;
pub(crate) mod params;
#[cfg(test)]
mod pin_tests;
mod pinned_modal;
#[cfg(test)]
mod pinned_modal_tests;
mod post_actions;
#[cfg(test)]
mod post_actions_tests;
mod post_items_picker;
#[cfg(test)]
mod post_items_picker_tests;
#[cfg(test)]
mod post_length_tests;
mod posts;
mod preset_pickers;
mod priority;
#[cfg(test)]
mod priority_tests;
mod reactions;
mod realtime;
#[cfg(test)]
mod realtime_tests;
mod remind_picker;
#[cfg(test)]
mod remind_picker_tests;
mod reminders_modal;
#[cfg(test)]
mod reminders_modal_tests;
mod schedule_modal;
mod scheduled;
mod search;
#[cfg(test)]
mod search_completion_tests;
#[cfg(test)]
mod search_files_tests;
#[cfg(test)]
mod search_mentions_tests;
#[cfg(test)]
mod search_tests;
mod server_cmd;
#[cfg(test)]
mod server_cmd_tests;
mod sidebar_actions;
#[cfg(test)]
mod sidebar_actions_tests;
mod sidebar_input;
mod sidebar_move;
#[cfg(test)]
mod sidebar_move_tests;
mod status_cmd;
mod switcher;
#[cfg(test)]
mod tests;
mod thread;
mod thread_composer;
#[cfg(test)]
mod thread_slash_tests;
mod threads_view;
#[cfg(test)]
mod threads_view_tests;
mod types;
mod update;
#[cfg(test)]
mod update_tests;
#[cfg(test)]
mod voice_tests;
mod workspace;
mod workspace_dispatch;

pub(crate) use self::{
    broadcast_confirm::format_broadcast_mentions,
    channel_info::{
        ChannelFilesLoadParams, ChannelInfoAction, ChannelInfoEffect, ChannelInfoFailureKind,
        ChannelInfoOrigin, ChannelInfoTarget,
    },
    channel_manage::ChannelLifecycleAction,
    drafts::{DraftClearPolicy, DraftDeleteFailure, flush_active_drafts},
    edit_history::can_restore_selected_revision,
    effects::{Effect, MediaEffect, PostEffect, QueryEffect, SessionEffect, StatusEffect},
    meet::{MeetAction, MeetEffect, MeetLaunchRequest},
    mention_search::MentionSearchAction,
    params::SendAttachmentsParams,
    remind_picker::{format_post_body_preview, reminder_preset_label},
    scheduled::ScheduledAction,
    types::{
        Action, ClipboardTarget, DmAction, MediaAction, PostAction, ReplyOrigin, SearchAction,
        SentPost, ThreadAction, WorkspaceAction, WorkspaceSnapshot, WorkspaceSwitchOutcome,
    },
};
use crate::state::AppState;

/// Pure TEA reducer: updates [`AppState`] and returns declarative [`Effect`]s.
pub(crate) fn reduce(state: &mut AppState, action: Action) -> Vec<Effect> {
    match action {
        Action::Key(key) => with_focus_recovery(state, |s| input::handle_key(s, key)),
        Action::Mouse(mouse) => with_focus_recovery(state, |s| mouse::handle_mouse(s, mouse)),
        Action::Paste(text) => with_focus_recovery(state, |s| input::handle_paste(s, &text)),
        Action::FocusChanged(focused) => {
            state.terminal_focused = focused;
            if focused {
                focus_regained_effects(state)
            } else {
                state.keymap.reset_pending();
                sidebar_move::cancel_sidebar_move(state)
            }
        }
        Action::ColorSchemeChanged(scheme) => {
            state.detected_color_scheme = Some(scheme);
            if state.theme_auto && !matches!(state.overlay, crate::state::Overlay::ThemePicker(_)) {
                let current = state.theme_name.clone();
                state.apply_theme_name(&current);
            }
            Vec::new()
        }
        Action::Realtime { generation, event } => {
            realtime::handle_realtime(state, generation, event)
        }
        Action::Tick => handle_tick(state),
        Action::Workspace(action) => workspace_dispatch::reduce_workspace(state, action),
        Action::Post(action) => posts::reduce_post(state, action),
        Action::Thread(action) => thread::reduce_thread(state, action),
        Action::Media(action) => media::reduce_media(state, action),
        Action::Search(action) => search::reduce_search(state, action),
        Action::Dm(action) => dm::reduce_dm(state, action),
        Action::ChannelLifecycle(a) => channel_preview::reduce_channel_lifecycle(state, a),
        Action::MentionSearch(action) => mention_search::reduce_mention_search(state, action),
        Action::Meet(action) => meet::reduce_meet(state, action),
        Action::Scheduled(action) => scheduled::reduce_scheduled(state, action),
        Action::ChannelInfo(action) => channel_info::reduce_channel_info(state, action),
    }
}

fn with_focus_recovery(
    state: &mut AppState,
    run: impl FnOnce(&mut AppState) -> Vec<Effect>,
) -> Vec<Effect> {
    let regained_focus = !state.terminal_focused;
    state.terminal_focused = true;
    let mut effects = run(state);
    if regained_focus && !state.should_quit {
        effects.extend(focus_regained_effects(state));
    }
    effects
}

fn focus_regained_effects(state: &mut AppState) -> Vec<Effect> {
    let mut effects = workspace::maybe_emit_read_receipt(state);
    if matches!(
        state.connection_state,
        kerm_chat_rt::ConnectionState::Connected
            | kerm_chat_rt::ConnectionState::Reconnecting { .. }
    ) {
        effects.push(Effect::Session(SessionEffect::WakeRealtime));
    }
    effects
}

fn handle_tick(state: &mut AppState) -> Vec<Effect> {
    state.prune_expired_typing();
    if !state.reduced_motion
        && (state.is_loading() || state.is_thread_loading() || state.needs_tick())
    {
        state.spinner_frame = state.spinner_frame.wrapping_add(1);
    }
    let mut effects = search::tick_search_debounce(state);
    effects.extend(channel_info::tick_add_member_debounce(state));
    effects
}
