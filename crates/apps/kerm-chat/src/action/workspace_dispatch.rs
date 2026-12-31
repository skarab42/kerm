//! Top-level reducer dispatch for [`WorkspaceAction`] variants.

use super::{
    Effect, WorkspaceAction, broadcast_confirm, category_crud, category_manage, category_ops,
    channel_notify, commands, mute, server_cmd, status_cmd, workspace,
};
use crate::state::AppState;

pub(super) fn reduce_workspace(state: &mut AppState, action: WorkspaceAction) -> Vec<Effect> {
    match action {
        WorkspaceAction::Loaded {
            generation,
            snapshot,
        } => workspace::apply_workspace(state, generation, *snapshot),
        WorkspaceAction::SwitchCompleted(outcome) => {
            workspace::handle_workspace_switch(state, outcome)
        }
        refresh @ (WorkspaceAction::ChannelsRefreshed { .. }
        | WorkspaceAction::StatusesRefreshed { .. }
        | WorkspaceAction::MeRefreshed { .. }
        | WorkspaceAction::UsersRefreshed { .. }
        | WorkspaceAction::CustomEmojisRefreshed { .. }
        | WorkspaceAction::DeletedPostsRefreshed { .. }
        | WorkspaceAction::DraftsRefreshed { .. }
        | WorkspaceAction::ServersRefreshed { .. }
        | WorkspaceAction::ConferencesRefreshed { .. }) => {
            workspace::apply_refresh_action(state, refresh)
        }
        WorkspaceAction::StatusUpdated { generation, status } => {
            status_cmd::apply_status_updated(state, generation, status)
        }
        WorkspaceAction::CustomStatusUpdated { generation, status } => {
            status_cmd::apply_custom_status_updated(state, generation, status)
        }
        WorkspaceAction::ChannelStatsLoaded {
            generation,
            channel_id,
            broadcast_check_request_id,
            member_count,
        } => broadcast_confirm::apply_channel_stats_loaded(
            state,
            generation,
            channel_id,
            broadcast_check_request_id,
            member_count,
        ),
        other => reduce_workspace_updates(state, other),
    }
}

fn reduce_workspace_updates(state: &mut AppState, action: WorkspaceAction) -> Vec<Effect> {
    match action {
        WorkspaceAction::ChannelNotifyPropsUpdated {
            generation,
            request,
            origin,
        } => channel_notify::apply_channel_notify_props_updated(state, generation, request, origin),
        WorkspaceAction::ChannelNotifyPropsFailed {
            generation,
            channel_id,
            message,
        } => channel_notify::apply_channel_notify_props_failed(
            state, generation, channel_id, message,
        ),
        WorkspaceAction::CategoryUpdated {
            generation,
            category,
            origin,
        } => mute::apply_category_updated(state, generation, category, origin),
        WorkspaceAction::CategoryUpdateFailed {
            generation,
            category_id,
            rollback_collapsed,
            rollback_display_name,
            rollback_sorting,
            message,
        } => mute::apply_category_update_failed(
            state,
            generation,
            &category_id,
            (rollback_collapsed, rollback_display_name, rollback_sorting),
            message,
        ),
        other => reduce_category_manage_updates(state, other),
    }
}

fn reduce_category_manage_updates(state: &mut AppState, action: WorkspaceAction) -> Vec<Effect> {
    match action {
        crud @ (WorkspaceAction::CategoryCreated { .. }
        | WorkspaceAction::CategoryCreateFailed { .. }
        | WorkspaceAction::CategoryDeleted { .. }
        | WorkspaceAction::CategoryDeleteFailed { .. }) => {
            category_crud::reduce_category_crud_action(state, crud)
        }
        WorkspaceAction::CategoriesUpdated {
            generation,
            categories,
            origin,
        } => category_manage::apply_categories_updated(state, generation, categories, origin),
        WorkspaceAction::CategoriesUpdateFailed {
            generation,
            rollback_categories,
            message,
        } => category_manage::rollback_sidebar_mutation(state, generation, message, |s| {
            s.categories = rollback_categories;
        }),
        WorkspaceAction::CategoryOrderUpdated { generation, order } => {
            category_manage::apply_category_order_updated(state, generation, order)
        }
        WorkspaceAction::CategoryOrderUpdateFailed {
            generation,
            rollback_order,
            message,
        } => category_manage::rollback_sidebar_mutation(state, generation, message, |s| {
            s.category_order = rollback_order;
        }),
        ops @ (WorkspaceAction::ChannelsMarkedRead { .. }
        | WorkspaceAction::ChannelsMarkReadFailed { .. }
        | WorkspaceAction::ShowUnreadSectionUpdated { .. }
        | WorkspaceAction::ShowUnreadSectionUpdateFailed { .. }) => {
            category_ops::reduce_category_ops_action(state, ops)
        }
        WorkspaceAction::CollapsePreviewsUpdateFailed {
            generation,
            previous,
            message,
        } => commands::apply_collapse_previews_update_failed(state, generation, previous, message),
        other => reduce_workspace_session_errors(state, other),
    }
}

fn reduce_workspace_session_errors(state: &mut AppState, action: WorkspaceAction) -> Vec<Effect> {
    match action {
        WorkspaceAction::MarkViewedFailed {
            channel_id,
            post_id,
        } => {
            state.rollback_read_receipt(channel_id, post_id);
            Vec::new()
        }
        WorkspaceAction::AuthFailed {
            generation,
            reason,
            env_path_display,
        } => workspace::handle_auth_failed(state, generation, reason, env_path_display),
        WorkspaceAction::LoggedOut {
            generation,
            message,
            is_error,
            env_path_display,
        } => workspace::handle_logged_out(state, generation, message, is_error, env_path_display),
        WorkspaceAction::ApiError {
            generation,
            channel_id,
            request_id,
            message,
        } => workspace::handle_api_error(state, generation, channel_id, request_id, message),
        other => server_cmd::reduce_server_cmd_or_config(state, other),
    }
}
