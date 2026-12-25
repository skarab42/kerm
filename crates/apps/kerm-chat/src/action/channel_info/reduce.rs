//! Async response reducer for [`ChannelInfoAction`] with stale-response fencing.

use kerm_chat_api::models::{
    channel::{ChannelMember, ChannelType},
    user::{CurrentUser, User},
};
use kerm_chat_core::channel_info::{ChannelInfoSnapshot, ChannelMemberEntry};
use rust_i18n::t;
use uuid::Uuid;

use super::{
    ChannelInfoAction, ChannelInfoFailureKind, ChannelInfoOrigin,
    files::{apply_files_page_failed, apply_files_page_loaded},
};
use crate::{
    action::Effect,
    format::sanitize_terminal_text,
    state::{
        AppState, ChannelInfoModalState, Overlay, build_members_display_rows, clamp_list_index,
        selectable_member_row_indices,
    },
};

/// Reduces async [`ChannelInfoAction`] results with workspace generation and open-channel fencing.
pub(in crate::action) fn reduce_channel_info(
    state: &mut AppState,
    action: ChannelInfoAction,
) -> Vec<Effect> {
    use ChannelInfoAction as A;
    match action {
        A::SnapshotLoaded { origin, snapshot } => apply_snapshot_loaded(state, origin, *snapshot),
        A::MembersPageLoaded {
            origin,
            page,
            entries,
            has_more,
        } => apply_members_page_loaded(state, origin, page, entries, has_more),
        A::AddMemberCandidatesLoaded {
            origin,
            request_id,
            users,
        } => apply_add_member_candidates(state, origin, request_id, users),
        A::FilesPageLoaded {
            origin,
            request_id,
            page,
            results,
            users,
        } => apply_files_page_loaded(state, origin, (request_id, page), *results, users),
        A::MemberAdded {
            origin,
            member,
            user,
        } => apply_member_added(state, origin, *member, *user),
        A::MemberRemoved {
            origin,
            user_id,
            label,
        } => apply_member_change(state, origin, MemberChange::Remove(user_id, label)),
        A::MemberAdminUpdated {
            origin: o,
            user_id: u,
            is_admin: a,
            label: l,
        } => apply_member_change(state, o, MemberChange::SetAdmin(u, a, l)),
        A::PendingGuestCancelled {
            origin: o,
            invite_id: i,
            email: e,
        } => apply_member_change(state, o, MemberChange::CancelGuest(i, e)),
        A::Failed {
            origin: o,
            kind: k,
            message: m,
        } => apply_channel_info_failed(state, o, k, m),
    }
}

enum MemberChange {
    Remove(Uuid, String),
    SetAdmin(Uuid, bool, String),
    CancelGuest(String, String),
}

fn apply_member_change(
    state: &mut AppState,
    origin: ChannelInfoOrigin,
    change: MemberChange,
) -> Vec<Effect> {
    match change {
        MemberChange::Remove(user_id, label) => {
            let safe = sanitize_terminal_text(&label);
            let notice = t!("channel_info.member_removed", user = safe.as_str()).into_owned();
            apply_snapshot_mutation(state, origin, notice, |snap| {
                snap.remove_member(user_id);
            })
        }
        MemberChange::SetAdmin(user_id, is_admin, label) => {
            let safe = sanitize_terminal_text(&label);
            let notice = if is_admin {
                t!("channel_info.member_promoted", user = safe.as_str())
            } else {
                t!("channel_info.member_demoted", user = safe.as_str())
            }
            .into_owned();
            apply_snapshot_mutation(state, origin, notice, |snap| {
                snap.set_member_admin(user_id, is_admin);
            })
        }
        MemberChange::CancelGuest(invite_id, email) => {
            let safe = sanitize_terminal_text(&email);
            let notice = t!(
                "channel_info.pending_guest_cancelled",
                email = safe.as_str()
            )
            .into_owned();
            apply_snapshot_mutation(state, origin, notice, |snap| {
                snap.remove_pending_guest(&invite_id);
            })
        }
    }
}

fn apply_snapshot_loaded(
    state: &mut AppState,
    origin: ChannelInfoOrigin,
    snapshot: ChannelInfoSnapshot,
) -> Vec<Effect> {
    if origin.generation != state.workspace_generation {
        return Vec::new();
    }
    let users: Vec<_> = snapshot
        .members
        .iter()
        .filter_map(|entry| entry.user.clone())
        .collect();
    state.insert_users(users);
    state
        .channel_member_counts
        .insert(origin.channel_id, snapshot.stats.member_count);
    let viewer_is_guest = state.me.as_ref().is_some_and(CurrentUser::is_guest);
    let kind = state.channel_kind(origin.channel_id);
    if let Overlay::ChannelInfo(modal) = &mut state.overlay
        && modal.channel_id == origin.channel_id
    {
        modal.loading = false;
        modal.loading_more = false;
        modal.error = None;
        modal.snapshot = Some(snapshot);
        clamp_members_selection(modal, kind, viewer_is_guest);
    }
    Vec::new()
}

fn apply_members_page_loaded(
    state: &mut AppState,
    origin: ChannelInfoOrigin,
    page: u32,
    entries: Vec<ChannelMemberEntry>,
    has_more: bool,
) -> Vec<Effect> {
    if origin.generation != state.workspace_generation {
        return Vec::new();
    }
    let users: Vec<_> = entries
        .iter()
        .filter_map(|entry| entry.user.clone())
        .collect();
    state.insert_users(users);
    let viewer_is_guest = state.me.as_ref().is_some_and(CurrentUser::is_guest);
    let kind = state.channel_kind(origin.channel_id);
    if let Overlay::ChannelInfo(modal) = &mut state.overlay
        && modal.channel_id == origin.channel_id
    {
        modal.loading_more = false;
        if let Some(snapshot) = &mut modal.snapshot {
            snapshot.merge_members_page(entries, page, has_more);
        }
        clamp_members_selection(modal, kind, viewer_is_guest);
    }
    Vec::new()
}

fn apply_add_member_candidates(
    state: &mut AppState,
    origin: ChannelInfoOrigin,
    request_id: u64,
    users: Vec<User>,
) -> Vec<Effect> {
    if origin.generation != state.workspace_generation {
        return Vec::new();
    }
    if let Overlay::ChannelInfo(modal) = &mut state.overlay
        && modal.channel_id == origin.channel_id
        && let Some(add) = &mut modal.add_member
        && add.request_id == request_id
    {
        add.loading = false;
        add.candidates = users;
        let existing = modal
            .snapshot
            .as_ref()
            .map_or(&[][..], |snap| snap.members.as_slice());
        let eligible_len = add.eligible_candidates(existing).len();
        clamp_list_index(&mut add.selected, eligible_len);
    }
    Vec::new()
}

fn apply_member_added(
    state: &mut AppState,
    origin: ChannelInfoOrigin,
    member: ChannelMember,
    user: User,
) -> Vec<Effect> {
    if origin.generation != state.workspace_generation {
        return Vec::new();
    }
    let label = sanitize_terminal_text(user.display_label());
    state.insert_users([user.clone()]);
    let msg = t!("channel_info.member_added", user = label.as_str()).into_owned();
    apply_snapshot_mutation(state, origin, msg, move |snap| {
        let is_guest = snap.guest_ids.contains(&user.id);
        snap.upsert_member(ChannelMemberEntry::from_parts(member, Some(user), is_guest));
    })
}

fn apply_snapshot_mutation(
    state: &mut AppState,
    origin: ChannelInfoOrigin,
    notice: String,
    mutate: impl FnOnce(&mut ChannelInfoSnapshot),
) -> Vec<Effect> {
    if origin.generation != state.workspace_generation {
        return Vec::new();
    }
    let viewer_is_guest = state.me.as_ref().is_some_and(CurrentUser::is_guest);
    let kind = state.channel_kind(origin.channel_id);
    let mut updated_count = None;
    if let Overlay::ChannelInfo(modal) = &mut state.overlay
        && modal.channel_id == origin.channel_id
    {
        modal.mutating = false;
        if let Some(snapshot) = &mut modal.snapshot {
            mutate(snapshot);
            updated_count = Some(snapshot.stats.member_count);
        }
        clamp_members_selection(modal, kind, viewer_is_guest);
    }
    if let Some(count) = updated_count {
        state.channel_member_counts.insert(origin.channel_id, count);
    }
    state.set_info(notice);
    Vec::new()
}

fn apply_channel_info_failed(
    state: &mut AppState,
    origin: ChannelInfoOrigin,
    kind: ChannelInfoFailureKind,
    message: String,
) -> Vec<Effect> {
    if origin.generation != state.workspace_generation {
        return Vec::new();
    }
    if kind == ChannelInfoFailureKind::Mutation {
        if let Overlay::ChannelInfo(modal) = &mut state.overlay
            && modal.channel_id == origin.channel_id
        {
            modal.mutating = false;
        }
        state.set_error(message);
        return Vec::new();
    }
    let Overlay::ChannelInfo(modal) = &mut state.overlay else {
        return Vec::new();
    };
    if modal.channel_id != origin.channel_id {
        return Vec::new();
    }
    if apply_modal_failure(modal, kind, &message) {
        state.set_error(message);
    }
    Vec::new()
}

fn apply_modal_failure(
    modal: &mut ChannelInfoModalState,
    kind: ChannelInfoFailureKind,
    message: &str,
) -> bool {
    match kind {
        ChannelInfoFailureKind::Snapshot => {
            modal.loading = false;
            if modal.snapshot.is_none() {
                modal.error = Some(message.to_owned());
                false
            } else {
                true
            }
        }
        ChannelInfoFailureKind::MembersPage => {
            modal.loading_more = false;
            true
        }
        ChannelInfoFailureKind::AddMemberSearch { request_id } => {
            if let Some(add) = &mut modal.add_member
                && add.request_id == request_id
            {
                add.loading = false;
                true
            } else {
                false
            }
        }
        ChannelInfoFailureKind::FilesPage { request_id } => {
            apply_files_page_failed(modal, request_id, message)
        }
        ChannelInfoFailureKind::Mutation => true,
    }
}

fn clamp_members_selection(
    modal: &mut ChannelInfoModalState,
    kind: ChannelType,
    viewer_is_guest: bool,
) {
    let Some(snapshot) = modal.snapshot.as_ref() else {
        modal.members_selected = 0;
        return;
    };
    let rows = build_members_display_rows(snapshot, &modal.filter_query, kind, viewer_is_guest);
    let selectable = selectable_member_row_indices(&rows);
    clamp_list_index(&mut modal.members_selected, selectable.len());
}
