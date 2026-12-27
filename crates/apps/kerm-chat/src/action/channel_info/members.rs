//! Quick actions, member list navigation, and pagination for Channel Info.

use kerm_chat_api::models::{channel::PendingGuestInvite, user::CurrentUser};
use kerm_chat_core::{
    channel_info::{ChannelInfoTab, ChannelMemberEntry},
    permalink::build_channel_permalink,
};
use kerm_tui::wrap_index;
use rust_i18n::t;
use uuid::Uuid;

use super::{ChannelInfoEffect, ChannelInfoTarget, files::move_files_selection};
use crate::{
    action::{
        Effect, MediaEffect, category_manage::toggle_channel_favorite,
        channel_notify::open_channel_notify_modal, mute::request_channel_mute, params::CopyKind,
    },
    state::{
        AppState, ChannelInfoQuickAction, ChannelMembersDisplayRow, Overlay,
        build_members_display_rows, selectable_member_row_indices,
    },
};

/// Resolved selectable row target on the `Members` tab.
#[derive(Debug, Clone)]
pub(super) enum SelectedMemberTarget {
    Member(ChannelMemberEntry),
    PendingGuest(PendingGuestInvite),
    LoadMore,
    Group,
}

/// Resolves the currently selected target on the `Members` tab, if any.
pub(super) fn selected_member_row_action(state: &AppState) -> Option<SelectedMemberTarget> {
    let Overlay::ChannelInfo(modal) = &state.overlay else {
        return None;
    };
    let snapshot = modal.snapshot.as_ref()?;
    let channel_kind = state.channel_kind(modal.channel_id);
    let viewer_is_guest = state.me.as_ref().is_some_and(CurrentUser::is_guest);
    let rows =
        build_members_display_rows(snapshot, &modal.filter_query, channel_kind, viewer_is_guest);
    let selectable = selectable_member_row_indices(&rows);
    let visual_idx = *selectable.get(modal.members_selected)?;
    match rows.get(visual_idx)? {
        ChannelMembersDisplayRow::Member(entry) => {
            Some(SelectedMemberTarget::Member((*entry).clone()))
        }
        ChannelMembersDisplayRow::PendingGuest(invite) => {
            Some(SelectedMemberTarget::PendingGuest((*invite).clone()))
        }
        ChannelMembersDisplayRow::LoadMore => Some(SelectedMemberTarget::LoadMore),
        ChannelMembersDisplayRow::Group(_) => Some(SelectedMemberTarget::Group),
        ChannelMembersDisplayRow::Spacer | ChannelMembersDisplayRow::SectionHeader(_, _) => None,
    }
}

/// Moves selection inside the active Channel Info tab (Info quick actions, Add Member, or Members).
pub(in crate::action) fn move_channel_info_selection(
    state: &mut AppState,
    delta: isize,
) -> Vec<Effect> {
    let (tab, in_add_mode) = match &state.overlay {
        Overlay::ChannelInfo(modal) if modal.pending_confirm.is_none() => {
            (modal.active_tab, modal.add_member.is_some())
        }
        _ => return Vec::new(),
    };
    match tab {
        ChannelInfoTab::Info => {
            let action_count = match &state.overlay {
                Overlay::ChannelInfo(modal) => ChannelInfoQuickAction::available(
                    state.is_unjoined_preview_channel(modal.channel_id),
                )
                .len(),
                _ => 0,
            };
            if let Overlay::ChannelInfo(modal) = &mut state.overlay
                && let Some(next) = wrap_index(modal.info_selected, delta, action_count)
            {
                modal.info_selected = next;
            }
            Vec::new()
        }
        ChannelInfoTab::Files => move_files_selection(state, delta),
        ChannelInfoTab::Members if in_add_mode => {
            if let Overlay::ChannelInfo(modal) = &mut state.overlay
                && let Some(add) = &mut modal.add_member
            {
                let existing = modal
                    .snapshot
                    .as_ref()
                    .map_or(&[][..], |snap| snap.members.as_slice());
                let len = add.eligible_candidates(existing).len();
                if let Some(next) = wrap_index(add.selected, delta, len) {
                    add.selected = next;
                }
            }
            Vec::new()
        }
        ChannelInfoTab::Members => move_members_list_selection(state, delta),
    }
}

fn members_rows_for<'a>(
    state: &'a AppState,
    modal: &'a crate::state::ChannelInfoModalState,
) -> Option<(Vec<ChannelMembersDisplayRow<'a>>, Vec<usize>, bool)> {
    let snapshot = modal.snapshot.as_ref()?;
    let kind = state.channel_kind(modal.channel_id);
    let viewer_is_guest = state.me.as_ref().is_some_and(CurrentUser::is_guest);
    let rows = build_members_display_rows(snapshot, &modal.filter_query, kind, viewer_is_guest);
    let selectable = selectable_member_row_indices(&rows);
    Some((rows, selectable, snapshot.members_has_more))
}

fn move_members_list_selection(state: &mut AppState, delta: isize) -> Vec<Effect> {
    let Some((selectable_len, current, has_more)) = (match &state.overlay {
        Overlay::ChannelInfo(modal) => members_rows_for(state, modal)
            .map(|(_, selectable, has_more)| (selectable.len(), modal.members_selected, has_more)),
        _ => None,
    }) else {
        return Vec::new();
    };
    if let Overlay::ChannelInfo(modal) = &mut state.overlay
        && let Some(next) = wrap_index(current, delta, selectable_len)
    {
        modal.members_selected = next;
    }
    if delta > 0
        && has_more
        && selectable_len > 0
        && matches!(
            &state.overlay,
            Overlay::ChannelInfo(m) if !m.loading_more && m.members_selected + 2 >= selectable_len
        )
    {
        return load_next_members_page(state);
    }
    Vec::new()
}

/// Handles a mouse click on a visual row index in the `Members` tab.
pub(in crate::action) fn click_members_row(state: &mut AppState, visual_idx: usize) -> Vec<Effect> {
    let target = match &state.overlay {
        Overlay::ChannelInfo(modal) => members_rows_for(state, modal).and_then(|(rows, sel, _)| {
            let pos = sel.iter().position(|&idx| idx == visual_idx)?;
            let is_load_more = matches!(
                rows.get(visual_idx),
                Some(ChannelMembersDisplayRow::LoadMore)
            );
            Some((pos, is_load_more))
        }),
        _ => None,
    };
    let Some((sel_pos, is_load_more)) = target else {
        return Vec::new();
    };
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.filter_focused = false;
        modal.members_selected = sel_pos;
    }
    if is_load_more {
        return load_next_members_page(state);
    }
    Vec::new()
}

/// Triggers the next page of channel members if `members_has_more` and not already loading.
pub(super) fn load_next_members_page(state: &mut AppState) -> Vec<Effect> {
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let Overlay::ChannelInfo(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let Some(snapshot) = modal
        .snapshot
        .as_ref()
        .filter(|s| s.members_has_more && !modal.loading_more)
    else {
        return Vec::new();
    };
    let (channel_id, page, guest_ids) = (
        modal.channel_id,
        snapshot.members_page.saturating_add(1),
        snapshot.guest_ids.iter().copied().collect(),
    );
    modal.loading_more = true;
    vec![Effect::ChannelInfo(
        ChannelInfoEffect::LoadChannelMembersPage {
            target: ChannelInfoTarget {
                generation: state.workspace_generation,
                subdomain,
                channel_id,
            },
            page,
            guest_ids,
        },
    )]
}

/// Executes an `Info` tab quick action by index.
pub(in crate::action) fn activate_quick_action(state: &mut AppState, idx: usize) -> Vec<Effect> {
    let channel_id = match &state.overlay {
        Overlay::ChannelInfo(modal) => modal.channel_id,
        _ => return Vec::new(),
    };
    let is_preview = state.is_unjoined_preview_channel(channel_id);
    let Some(&action) = ChannelInfoQuickAction::available(is_preview).get(idx) else {
        return Vec::new();
    };
    if let Overlay::ChannelInfo(modal) = &mut state.overlay {
        modal.info_selected = idx;
    }
    match action {
        ChannelInfoQuickAction::Favorite => toggle_channel_favorite(state, channel_id),
        ChannelInfoQuickAction::Mute => {
            let currently_muted = state
                .channel_entries
                .iter()
                .find(|entry| entry.channel.id == channel_id)
                .is_some_and(|entry| entry.muted);
            request_channel_mute(state, channel_id, !currently_muted)
        }
        ChannelInfoQuickAction::Notifications => {
            open_channel_notify_modal(state, channel_id);
            Vec::new()
        }
        ChannelInfoQuickAction::CopyLink => copy_channel_link(state, channel_id),
    }
}

fn copy_channel_link(state: &mut AppState, channel_id: Uuid) -> Vec<Effect> {
    let Some(server) = state.active_server() else {
        return Vec::new();
    };
    let Some(channel) = state.channel_or_preview(channel_id) else {
        return Vec::new();
    };
    let Some(url) = build_channel_permalink(server.name.as_str(), &channel.name) else {
        state.set_error(t!("channel_info.link_unavailable").into_owned());
        return Vec::new();
    };
    vec![Effect::Media(MediaEffect::CopyToClipboard {
        text: url,
        kind: CopyKind::ChannelPermalink,
    })]
}

/// Confirms adding the candidate at `idx` in the Add Member sub-mode.
pub(in crate::action) fn execute_add_member_candidate(
    state: &mut AppState,
    idx: usize,
) -> Vec<Effect> {
    let Some(subdomain) = state.active_server().map(|s| s.name.clone()) else {
        return Vec::new();
    };
    let generation = state.workspace_generation;
    let Overlay::ChannelInfo(modal) = &mut state.overlay else {
        return Vec::new();
    };
    let existing = modal
        .snapshot
        .as_ref()
        .map_or(&[][..], |s| s.members.as_slice());
    let Some(user) = (!modal.mutating)
        .then(|| {
            modal
                .add_member
                .as_ref()
                .filter(|add| !add.loading && add.debounce_ticks == 0)
                .and_then(|add| add.eligible_candidates(existing).get(idx).copied().cloned())
        })
        .flatten()
    else {
        return Vec::new();
    };
    modal.mutating = true;
    modal.add_member = None;
    vec![Effect::ChannelInfo(ChannelInfoEffect::AddChannelMember {
        target: ChannelInfoTarget {
            generation,
            subdomain,
            channel_id: modal.channel_id,
        },
        user: super::types::MemberUser(Box::new(user)),
    })]
}
