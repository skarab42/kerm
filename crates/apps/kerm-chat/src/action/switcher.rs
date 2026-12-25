//! Opening, discovery search, and selection handlers for the `Ctrl+K` quick-switcher modal.

use kerm_chat_api::models::channel::Channel;
use kerm_tui::wrap_index;

use super::{
    Effect, QueryEffect, channel_preview::trigger_join_channel, dm::create_dm_with_user,
    params::SwitcherChannelsParams, workspace::open_channel_by_id,
};
use crate::state::{AppState, FocusPane, Overlay, QuickSwitcherState, SwitcherItem};

/// Opens `Overlay::QuickSwitcher` and kicks off a background fetch of public team channels.
pub(super) fn open_quick_switcher(state: &mut AppState) -> Vec<Effect> {
    let search_gen = state.next_switcher_channels_gen();
    let fetch_effect = state.active_server().map(|server| {
        Effect::Query(QueryEffect::LoadSwitcherPublicChannels(
            SwitcherChannelsParams {
                generation: state.workspace_generation,
                search_gen,
                subdomain: server.name.clone(),
                team_id: server.effective_team_id(),
                query: String::new(),
                debounced: false,
            },
        ))
    });
    state.open_overlay(Overlay::QuickSwitcher(QuickSwitcherState {
        query: String::new(),
        selected: 0,
        unjoined_channels: Vec::new(),
        loading_unjoined: fetch_effect.is_some(),
        search_gen,
    }));
    fetch_effect.into_iter().collect()
}

/// Schedules a debounced public-channel search when the Quick Switcher query changes.
pub(super) fn trigger_switcher_query_search(state: &mut AppState) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let subdomain = server.name.clone();
    let team_id = server.effective_team_id();
    let search_gen = state.next_switcher_channels_gen();
    let query = {
        let Overlay::QuickSwitcher(sw) = &mut state.overlay else {
            return Vec::new();
        };
        sw.selected = 0;
        sw.search_gen = search_gen;
        sw.loading_unjoined = true;
        sw.query.clone()
    };
    vec![Effect::Query(QueryEffect::LoadSwitcherPublicChannels(
        SwitcherChannelsParams {
            generation: state.workspace_generation,
            search_gen,
            subdomain,
            team_id,
            query,
            debounced: true,
        },
    ))]
}

pub(super) fn move_switcher_selection(state: &mut AppState, delta: isize) {
    let Overlay::QuickSwitcher(sw) = &state.overlay else {
        return;
    };
    let count = state
        .filtered_switcher_items(&sw.query, &sw.unjoined_channels)
        .len();
    let selected = sw.selected;
    if let (Overlay::QuickSwitcher(sw), Some(idx)) =
        (&mut state.overlay, wrap_index(selected, delta, count))
    {
        sw.selected = idx;
    }
}

enum ChosenSwitcherTarget {
    Channel(uuid::Uuid),
    UnjoinedChannel(Box<Channel>),
    NewDm(uuid::Uuid),
}

pub(super) fn confirm_switcher_selection(state: &mut AppState) -> Vec<Effect> {
    let Overlay::QuickSwitcher(sw) = state.take_overlay() else {
        return Vec::new();
    };
    let items = state.filtered_switcher_items(&sw.query, &sw.unjoined_channels);
    let idx = sw.selected.min(items.len().saturating_sub(1));
    let chosen = items.get(idx).map(|item| match item {
        SwitcherItem::Channel(entry) => ChosenSwitcherTarget::Channel(entry.channel.id),
        SwitcherItem::UnjoinedChannel(ch) => {
            ChosenSwitcherTarget::UnjoinedChannel(Box::new((*ch).clone()))
        }
        SwitcherItem::NewDm(user) => ChosenSwitcherTarget::NewDm(user.id),
    });
    let mut effects = Vec::new();
    if sw.loading_unjoined {
        effects.push(Effect::Query(QueryEffect::CancelSwitcherChannelSearch));
    }
    let Some(chosen) = chosen else {
        return effects;
    };
    state.focus = FocusPane::Composer;
    state.sync_composer_focus();
    match chosen {
        ChosenSwitcherTarget::Channel(channel_id) => {
            effects.extend(open_channel_by_id(state, channel_id));
        }
        ChosenSwitcherTarget::UnjoinedChannel(channel) => {
            effects.extend(trigger_join_channel(state, *channel, true));
        }
        ChosenSwitcherTarget::NewDm(user_id) => {
            effects.extend(create_dm_with_user(state, user_id, None));
        }
    }
    effects
}
