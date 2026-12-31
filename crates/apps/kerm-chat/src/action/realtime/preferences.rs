//! Realtime Pusher v7 user preference event application (sidebar & media collapse sync).

use kerm_chat_core::realtime::{
    extract_collapse_previews_event, extract_conversation_visibility_events,
    extract_show_unread_section_event,
};
use serde_json::Value;

use crate::{
    action::{Effect, workspace::fallback_from_removed_channel},
    state::AppState,
};

pub(super) fn apply_preference_updates(
    state: &mut AppState,
    event_name: &str,
    data: &Value,
    effects: &mut Vec<Effect>,
) {
    if let Some(collapsed) = extract_collapse_previews_event(event_name, data)
        && state.media_collapse.default_collapsed() != collapsed
    {
        state.media_collapse.set_default_collapsed(collapsed);
        state.invalidate_streams();
        if !collapsed {
            effects.extend(crate::action::media::schedule_inline_image_loads(state));
        }
    }
    let mut sidebar_dirty = if let Some(enabled) =
        extract_show_unread_section_event(event_name, data)
        && state.show_unread_section != enabled
    {
        state.show_unread_section = enabled;
        true
    } else {
        false
    };
    for update in extract_conversation_visibility_events(event_name, data) {
        if state.hidden_conversations.apply_visibility_update(update) {
            sidebar_dirty = true;
        }
    }
    if !sidebar_dirty {
        return;
    }
    state.rebuild_sidebar();
    if let Some(active_id) = state.active_channel_id
        && !state.is_previewing_channel()
        && !state.has_channel_entry(active_id)
    {
        effects.extend(fallback_from_removed_channel(state, active_id));
    }
    if let Some(thread_channel_id) = state.thread.as_deref().map(|t| t.session.channel_id)
        && !state.is_thread_previewing()
        && !state.has_channel_entry(thread_channel_id)
    {
        effects.extend(fallback_from_removed_channel(state, thread_channel_id));
    }
}
