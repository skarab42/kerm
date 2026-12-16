//! Channel and custom sidebar category mute/unmute command and state transitions.

use std::collections::BTreeMap;

use kerm_chat_api::{
    ChannelMarkUnread,
    models::channel::{ChannelCategory, ChannelMember, UpdateChannelCategoryRequest},
};
use kerm_chat_core::params::{CategoryMuteParams, ChannelMuteParams};
use rust_i18n::t;
use serde_json::Value;
use uuid::Uuid;

use super::{Effect, PostEffect};
use crate::{
    format::sanitize_terminal_text,
    state::{AppState, SidebarMuteTarget},
};

/// Executes `/mute [target]` or `/unmute [target]`.
pub(super) fn cmd_mute(state: &mut AppState, arg: Option<String>, muted: bool) -> Vec<Effect> {
    let Some(query) = arg else {
        let Some(channel_id) = state.active_channel_id else {
            return Vec::new();
        };
        return request_channel_mute(state, channel_id, muted);
    };
    resolve_mute_target(state, &query, muted)
}

/// Toggles mute state for the currently selected sidebar channel or custom category (`m`).
pub(super) fn toggle_selected_sidebar_mute(state: &mut AppState) -> Vec<Effect> {
    match state.selected_sidebar_mute_target() {
        Some(SidebarMuteTarget::Channel { id, muted }) => request_channel_mute(state, id, !muted),
        Some(SidebarMuteTarget::Category { id, muted }) => {
            request_category_mute(state, &id, !muted)
        }
        None => Vec::new(),
    }
}

fn resolve_mute_target(state: &mut AppState, query: &str, muted: bool) -> Vec<Effect> {
    let trimmed = query.trim();
    if trimmed.starts_with('#') {
        return match state.find_channel_by_query(trimmed) {
            Some(id) => request_channel_mute(state, id, muted),
            None => target_not_found(state, trimmed),
        };
    }
    if trimmed.starts_with('@') {
        return match state.find_dm_by_user(trimmed) {
            Some(id) => request_channel_mute(state, id, muted),
            None => target_not_found(state, trimmed),
        };
    }

    let lower = trimmed.to_lowercase();
    let exact_cat_id = state
        .categories
        .iter()
        .find(|cat| cat.kind == "custom" && cat.display_name.to_lowercase() == lower)
        .map(|cat| cat.id.clone());
    let has_exact_channel = state.channel_entries.iter().any(|entry| {
        entry.label.to_lowercase() == lower || entry.channel.name.to_lowercase() == lower
    });
    if let Some(cat_id) = exact_cat_id
        && !has_exact_channel
    {
        return request_category_mute(state, &cat_id, muted);
    }

    if let Some(channel_id) = state
        .find_channel_by_query(trimmed)
        .or_else(|| state.find_dm_by_user(trimmed))
    {
        return request_channel_mute(state, channel_id, muted);
    }
    if let Some(cat_id) = state
        .find_custom_category_by_query(trimmed)
        .map(|cat| cat.id.clone())
    {
        return request_category_mute(state, &cat_id, muted);
    }
    target_not_found(state, trimmed)
}

fn target_not_found(state: &mut AppState, query: &str) -> Vec<Effect> {
    let safe = sanitize_terminal_text(query);
    state.set_error(t!("cmd.mute_target_not_found", query = safe.as_str()).into_owned());
    Vec::new()
}

fn request_channel_mute(state: &mut AppState, channel_id: Uuid, muted: bool) -> Vec<Effect> {
    if !muted
        && !state
            .members
            .get(&channel_id)
            .is_some_and(ChannelMember::is_muted)
        && let Some(cat) = state
            .categories
            .iter()
            .find(|cat| cat.muted && cat.channel_ids.contains(&channel_id))
    {
        let ch_name = channel_display_label(state, channel_id);
        let cat_name = sanitize_terminal_text(&cat.display_name);
        state.set_info(
            t!(
                "cmd.channel_muted_by_category",
                channel = ch_name.as_str(),
                category = cat_name.as_str()
            )
            .into_owned(),
        );
        return Vec::new();
    }

    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    vec![Effect::Post(PostEffect::UpdateChannelMute(
        ChannelMuteParams {
            generation: state.workspace_generation,
            subdomain: server.name.clone(),
            channel_id,
            user_id: me.id,
            muted,
        },
    ))]
}

fn request_category_mute(state: &AppState, cat_id: &str, muted: bool) -> Vec<Effect> {
    let (Some(server), Some(me)) = (state.active_server(), state.me.as_ref()) else {
        return Vec::new();
    };
    let Some(cat) = state
        .categories
        .iter()
        .find(|cat| cat.kind == "custom" && cat.id == cat_id)
    else {
        return Vec::new();
    };
    let team_id = cat.team_id.unwrap_or_else(|| server.effective_team_id());
    let request = UpdateChannelCategoryRequest {
        id: cat.id.clone(),
        user_id: cat.user_id.unwrap_or(me.id),
        team_id,
        kind: cat.kind.clone(),
        display_name: cat.display_name.clone(),
        collapsed: cat.collapsed,
        muted,
        channel_ids: cat.channel_ids.clone(),
    };
    vec![Effect::Post(PostEffect::UpdateCategoryMute(
        CategoryMuteParams {
            generation: state.workspace_generation,
            subdomain: server.name.clone(),
            team_id,
            category: request,
        },
    ))]
}

/// Applies a confirmed per-channel mute update and rebuilds the sidebar.
pub(super) fn apply_channel_mute_updated(
    state: &mut AppState,
    generation: u64,
    channel_id: Uuid,
    muted: bool,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let mark_unread = if muted {
        ChannelMarkUnread::Mention
    } else {
        ChannelMarkUnread::All
    };
    let value = Value::String(mark_unread.as_str().to_owned());
    if let Some(member) = state.members.get_mut(&channel_id) {
        member.notify_props.insert("mark_unread".to_owned(), value);
    } else if let Some(me) = &state.me {
        let mut notify_props = BTreeMap::new();
        notify_props.insert("mark_unread".to_owned(), value);
        state.members.insert(
            channel_id,
            ChannelMember {
                channel_id,
                user_id: me.id,
                last_viewed_at: 0,
                msg_count: 0,
                mention_count: 0,
                msg_count_root: 0,
                mention_count_root: 0,
                urgent_mention_count: 0,
                notify_props,
            },
        );
    }
    state.rebuild_sidebar();
    let label = channel_display_label(state, channel_id);
    let msg = if muted {
        t!("cmd.channel_muted", channel = label.as_str()).into_owned()
    } else {
        t!("cmd.channel_unmuted", channel = label.as_str()).into_owned()
    };
    state.set_info(msg);
    super::notify::sync_window_title(state)
        .into_iter()
        .collect()
}

/// Applies a confirmed custom category mute update and rebuilds the sidebar.
pub(super) fn apply_category_mute_updated(
    state: &mut AppState,
    generation: u64,
    updated: ChannelCategory,
) -> Vec<Effect> {
    if generation != state.workspace_generation {
        return Vec::new();
    }
    let muted = updated.muted;
    let label = sanitize_terminal_text(&updated.display_name);
    if let Some(existing) = state.categories.iter_mut().find(|c| c.id == updated.id) {
        existing.muted = updated.muted;
        existing.collapsed = updated.collapsed;
        if !updated.channel_ids.is_empty() {
            existing.channel_ids = updated.channel_ids;
        }
    }
    state.rebuild_sidebar();
    let msg = if muted {
        t!("cmd.category_muted", category = label.as_str()).into_owned()
    } else {
        t!("cmd.category_unmuted", category = label.as_str()).into_owned()
    };
    state.set_info(msg);
    super::notify::sync_window_title(state)
        .into_iter()
        .collect()
}

fn channel_display_label(state: &AppState, channel_id: Uuid) -> String {
    let raw = state
        .channel_entries
        .iter()
        .find(|entry| entry.channel.id == channel_id)
        .map(|entry| entry.label.as_str())
        .or_else(|| {
            state
                .channels
                .iter()
                .find(|ch| ch.id == channel_id)
                .map(|ch| {
                    if ch.display_name.trim().is_empty() {
                        ch.name.as_str()
                    } else {
                        ch.display_name.as_str()
                    }
                })
        })
        .unwrap_or("channel");
    sanitize_terminal_text(raw)
}
