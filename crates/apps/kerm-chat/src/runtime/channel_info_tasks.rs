//! Asynchronous kChat API tasks for the Channel Info & Members panel (`Ctrl+Alt+I`).

use std::collections::HashSet;

use kerm_chat_api::{
    ChatClient,
    models::{channel::ChannelType, user::User},
};
use kerm_chat_core::loader::{
    LoadError, SEARCH_PAGE_SIZE, SearchQueryParams, add_channel_member,
    cancel_pending_guest_invite, load_channel_info_snapshot, load_channel_members_page,
    load_search_files, remove_channel_member, search_users, set_channel_member_admin,
};
use uuid::Uuid;

use super::{RuntimeContext, unauthorized_action};
use crate::{
    action::{
        Action, ChannelFilesLoadParams, ChannelInfoAction, ChannelInfoEffect,
        ChannelInfoFailureKind, ChannelInfoOrigin, ChannelInfoTarget,
    },
    i18n::format_load_error,
};

/// Spawns an asynchronous API task for a [`ChannelInfoEffect`].
pub(super) fn spawn_channel_info_effect(
    ctx: &RuntimeContext,
    effect: ChannelInfoEffect,
    known_users: &HashSet<Uuid>,
) {
    let (origin, kind) = effect_meta(&effect);
    let known = if matches!(effect, ChannelInfoEffect::LoadFilesPage { .. }) {
        known_users.clone()
    } else {
        HashSet::new()
    };
    ctx.spawn_api_result_or(
        move |api| async move { execute_channel_info_effect(&api, effect, &known).await },
        Action::ChannelInfo,
        move |err, env| {
            unauthorized_action(&err, env, origin.generation).unwrap_or_else(|| {
                Action::ChannelInfo(ChannelInfoAction::Failed {
                    origin,
                    kind,
                    message: format_load_error(&err),
                })
            })
        },
    );
}

const fn effect_meta(effect: &ChannelInfoEffect) -> (ChannelInfoOrigin, ChannelInfoFailureKind) {
    let (target, kind) = match effect {
        ChannelInfoEffect::LoadChannelInfo { target, .. } => {
            (target, ChannelInfoFailureKind::Snapshot)
        }
        ChannelInfoEffect::LoadChannelMembersPage { target, .. } => {
            (target, ChannelInfoFailureKind::MembersPage)
        }
        ChannelInfoEffect::SearchAddMemberUsers {
            target, request_id, ..
        } => (
            target,
            ChannelInfoFailureKind::AddMemberSearch {
                request_id: *request_id,
            },
        ),
        ChannelInfoEffect::LoadFilesPage(params) => (
            &params.target,
            ChannelInfoFailureKind::FilesPage {
                request_id: params.request_id,
            },
        ),
        ChannelInfoEffect::AddChannelMember { target, .. }
        | ChannelInfoEffect::RemoveChannelMember { target, .. }
        | ChannelInfoEffect::SetChannelMemberAdmin { target, .. }
        | ChannelInfoEffect::CancelPendingGuestInvite { target, .. } => {
            (target, ChannelInfoFailureKind::Mutation)
        }
    };
    (
        ChannelInfoOrigin {
            generation: target.generation,
            channel_id: target.channel_id,
        },
        kind,
    )
}

async fn execute_channel_info_effect(
    api: &ChatClient,
    effect: ChannelInfoEffect,
    known_users: &HashSet<Uuid>,
) -> Result<ChannelInfoAction, LoadError> {
    use ChannelInfoEffect as E;
    use VoidMutation as V;
    match effect {
        E::LoadChannelInfo {
            target,
            channel_kind,
            viewer_is_guest,
        } => run_load_info(api, target, channel_kind, viewer_is_guest).await,
        E::LoadChannelMembersPage {
            target,
            page,
            guest_ids,
        } => run_load_members_page(api, target, page, guest_ids).await,
        E::SearchAddMemberUsers {
            target,
            request_id,
            team_id,
            query,
        } => run_search_add_member(api, target, request_id, team_id, &query).await,
        E::LoadFilesPage(params) => run_load_files_page(api, params, known_users).await,
        E::AddChannelMember { target, user } => run_add_member(api, target, user.0).await,
        E::RemoveChannelMember {
            target,
            user_id,
            label,
        } => run_void_mutation(api, target, V::Remove(user_id, label)).await,
        E::SetChannelMemberAdmin {
            target,
            user_id,
            is_admin,
            label,
        } => run_void_mutation(api, target, V::SetAdmin(user_id, is_admin, label)).await,
        E::CancelPendingGuestInvite {
            target,
            invite_id,
            email,
        } => run_void_mutation(api, target, V::CancelGuest(invite_id, email)).await,
    }
}

const fn origin_of(target: &ChannelInfoTarget) -> ChannelInfoOrigin {
    ChannelInfoOrigin {
        generation: target.generation,
        channel_id: target.channel_id,
    }
}

enum VoidMutation {
    Remove(Uuid, String),
    SetAdmin(Uuid, bool, String),
    CancelGuest(String, String),
}

async fn run_void_mutation(
    api: &ChatClient,
    target: ChannelInfoTarget,
    mutation: VoidMutation,
) -> Result<ChannelInfoAction, LoadError> {
    let origin = origin_of(&target);
    match mutation {
        VoidMutation::Remove(user_id, label) => {
            remove_channel_member(api, &target.subdomain, target.channel_id, user_id).await?;
            Ok(ChannelInfoAction::MemberRemoved {
                origin,
                user_id,
                label,
            })
        }
        VoidMutation::SetAdmin(user_id, is_admin, label) => {
            set_channel_member_admin(api, &target.subdomain, target.channel_id, user_id, is_admin)
                .await?;
            Ok(ChannelInfoAction::MemberAdminUpdated {
                origin,
                user_id,
                is_admin,
                label,
            })
        }
        VoidMutation::CancelGuest(invite_id, email) => {
            cancel_pending_guest_invite(api, &target.subdomain, &invite_id).await?;
            Ok(ChannelInfoAction::PendingGuestCancelled {
                origin,
                invite_id,
                email,
            })
        }
    }
}

async fn run_load_info(
    api: &ChatClient,
    target: ChannelInfoTarget,
    channel_kind: ChannelType,
    viewer_is_guest: bool,
) -> Result<ChannelInfoAction, LoadError> {
    let origin = origin_of(&target);
    let snapshot = load_channel_info_snapshot(
        api,
        &target.subdomain,
        target.channel_id,
        channel_kind,
        viewer_is_guest,
    )
    .await?;
    Ok(ChannelInfoAction::SnapshotLoaded {
        origin,
        snapshot: Box::new(snapshot),
    })
}

async fn run_load_members_page(
    api: &ChatClient,
    target: ChannelInfoTarget,
    page: u32,
    guest_ids: Vec<Uuid>,
) -> Result<ChannelInfoAction, LoadError> {
    let origin = origin_of(&target);
    let guest_set: HashSet<_> = guest_ids.into_iter().collect();
    let (entries, has_more) =
        load_channel_members_page(api, &target.subdomain, target.channel_id, page, &guest_set)
            .await?;
    Ok(ChannelInfoAction::MembersPageLoaded {
        origin,
        page,
        entries,
        has_more,
    })
}

async fn run_search_add_member(
    api: &ChatClient,
    target: ChannelInfoTarget,
    request_id: u64,
    team_id: Uuid,
    query: &str,
) -> Result<ChannelInfoAction, LoadError> {
    let origin = origin_of(&target);
    let users = search_users(api, &target.subdomain, team_id, query).await?;
    Ok(ChannelInfoAction::AddMemberCandidatesLoaded {
        origin,
        request_id,
        users,
    })
}

async fn run_add_member(
    api: &ChatClient,
    target: ChannelInfoTarget,
    user: Box<User>,
) -> Result<ChannelInfoAction, LoadError> {
    let origin = origin_of(&target);
    let member = add_channel_member(api, &target.subdomain, target.channel_id, user.id).await?;
    Ok(ChannelInfoAction::MemberAdded {
        origin,
        member: Box::new(member),
        user,
    })
}

async fn run_load_files_page(
    api: &ChatClient,
    p: ChannelFilesLoadParams,
    known_users: &HashSet<Uuid>,
) -> Result<ChannelInfoAction, LoadError> {
    let origin = origin_of(&p.target);
    let params = SearchQueryParams {
        terms: &p.query,
        page: p.page,
        per_page: SEARCH_PAGE_SIZE,
        is_or_search: false,
        time_zone_offset: p.time_zone_offset,
    };
    let (results, users) =
        load_search_files(api, &p.target.subdomain, p.team_id, params, known_users).await?;
    Ok(ChannelInfoAction::FilesPageLoaded {
        origin,
        request_id: p.request_id,
        page: p.page,
        results: Box::new(results),
        users,
    })
}
