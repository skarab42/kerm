//! TEA effect and action types for the Channel Info & Members panel (`Ctrl+Alt+I`).

use kerm_chat_api::{
    FileSearchResults, Subdomain,
    models::{
        channel::{ChannelMember, ChannelType},
        user::User,
    },
};
use kerm_chat_core::channel_info::{ChannelInfoSnapshot, ChannelMemberEntry};
use uuid::Uuid;

/// Wrapper around [`User`] providing identity-based `PartialEq`/`Eq` for TEA effect assertions.
#[derive(Debug, Clone)]
pub(crate) struct MemberUser(pub(crate) Box<User>);

impl PartialEq for MemberUser {
    fn eq(&self, other: &Self) -> bool {
        self.0.id == other.0.id
    }
}

impl Eq for MemberUser {}

/// Shared workspace generation, subdomain, and target channel for [`ChannelInfoEffect`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChannelInfoTarget {
    pub(crate) generation: u64,
    pub(crate) subdomain: Subdomain,
    pub(crate) channel_id: Uuid,
}

/// Shared workspace generation and channel ID for [`ChannelInfoAction`] responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChannelInfoOrigin {
    pub(crate) generation: u64,
    pub(crate) channel_id: Uuid,
}

/// Parameters for [`ChannelInfoEffect::LoadFilesPage`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChannelFilesLoadParams {
    pub(crate) target: ChannelInfoTarget,
    pub(crate) request_id: u64,
    pub(crate) team_id: Uuid,
    pub(crate) query: String,
    pub(crate) page: u32,
    pub(crate) time_zone_offset: Option<i32>,
}

/// Asynchronous API effects for the Channel Info & Members panel.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ChannelInfoEffect {
    LoadChannelInfo {
        target: ChannelInfoTarget,
        channel_kind: ChannelType,
        viewer_is_guest: bool,
    },
    LoadChannelMembersPage {
        target: ChannelInfoTarget,
        page: u32,
        guest_ids: Vec<Uuid>,
    },
    SearchAddMemberUsers {
        target: ChannelInfoTarget,
        request_id: u64,
        team_id: Uuid,
        query: String,
    },
    AddChannelMember {
        target: ChannelInfoTarget,
        user: MemberUser,
    },
    RemoveChannelMember {
        target: ChannelInfoTarget,
        user_id: Uuid,
        label: String,
    },
    SetChannelMemberAdmin {
        target: ChannelInfoTarget,
        user_id: Uuid,
        is_admin: bool,
        label: String,
    },
    CancelPendingGuestInvite {
        target: ChannelInfoTarget,
        invite_id: String,
        email: String,
    },
    LoadFilesPage(ChannelFilesLoadParams),
}

/// Failure category for [`ChannelInfoAction::Failed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChannelInfoFailureKind {
    Snapshot,
    MembersPage,
    AddMemberSearch { request_id: u64 },
    FilesPage { request_id: u64 },
    Mutation,
}

/// Asynchronous API responses for the Channel Info & Members panel.
#[derive(Debug)]
pub(crate) enum ChannelInfoAction {
    SnapshotLoaded {
        origin: ChannelInfoOrigin,
        snapshot: Box<ChannelInfoSnapshot>,
    },
    MembersPageLoaded {
        origin: ChannelInfoOrigin,
        page: u32,
        entries: Vec<ChannelMemberEntry>,
        has_more: bool,
    },
    AddMemberCandidatesLoaded {
        origin: ChannelInfoOrigin,
        request_id: u64,
        users: Vec<User>,
    },
    FilesPageLoaded {
        origin: ChannelInfoOrigin,
        request_id: u64,
        page: u32,
        results: Box<FileSearchResults>,
        users: Vec<User>,
    },
    MemberAdded {
        origin: ChannelInfoOrigin,
        member: Box<ChannelMember>,
        user: Box<User>,
    },
    MemberRemoved {
        origin: ChannelInfoOrigin,
        user_id: Uuid,
        label: String,
    },
    MemberAdminUpdated {
        origin: ChannelInfoOrigin,
        user_id: Uuid,
        is_admin: bool,
        label: String,
    },
    PendingGuestCancelled {
        origin: ChannelInfoOrigin,
        invite_id: String,
        email: String,
    },
    Failed {
        origin: ChannelInfoOrigin,
        kind: ChannelInfoFailureKind,
        message: String,
    },
}
