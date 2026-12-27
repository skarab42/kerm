//! State types and display-row projection for the Channel Info & Members modal (`Ctrl+Alt+I`).

mod files;

use kerm_chat_api::models::{
    channel::{ChannelGroup, ChannelType, PendingGuestInvite},
    user::User,
};
use kerm_chat_core::channel_info::{ChannelInfoSnapshot, ChannelInfoTab, ChannelMemberEntry};
use uuid::Uuid;

pub(crate) use self::files::ChannelInfoFilesState;

/// Number of UI ticks (~250ms) to debounce Add Member user searches.
pub(crate) const ADD_MEMBER_DEBOUNCE_TICKS: u8 = 2;

/// Quick actions listed on the `Info` tab of [`ChannelInfoModalState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChannelInfoQuickAction {
    Favorite,
    Mute,
    Notifications,
    CopyLink,
}

impl ChannelInfoQuickAction {
    /// All quick actions in display order.
    pub(crate) const ALL: &[Self] = &[
        Self::Favorite,
        Self::Mute,
        Self::Notifications,
        Self::CopyLink,
    ];

    /// Read-only quick actions shown for unjoined previewed channels.
    pub(crate) const PREVIEW: &[Self] = &[Self::CopyLink];

    /// Returns the quick actions available for `is_preview`.
    #[must_use]
    pub(crate) const fn available(is_preview: bool) -> &'static [Self] {
        if is_preview { Self::PREVIEW } else { Self::ALL }
    }
}

/// Inline confirmation state inside the Channel Info & Members modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChannelInfoConfirm {
    /// Confirm removing a member from the channel.
    RemoveMember { user_id: Uuid, label: String },
    /// Confirm cancelling a pending external guest email invitation.
    CancelPendingGuest { invite_id: String, email: String },
}

/// Inline Add Member search picker sub-mode inside the `Members` tab.
#[derive(Debug, Clone, Default)]
pub(crate) struct AddMemberPickerState {
    pub(crate) query: String,
    pub(crate) debounce_ticks: u8,
    pub(crate) loading: bool,
    pub(crate) candidates: Vec<User>,
    pub(crate) selected: usize,
    pub(crate) request_id: u64,
}

impl PartialEq for AddMemberPickerState {
    fn eq(&self, other: &Self) -> bool {
        self.query == other.query
            && self.debounce_ticks == other.debounce_ticks
            && self.loading == other.loading
            && self.selected == other.selected
            && self.request_id == other.request_id
            && self.candidates.len() == other.candidates.len()
            && self
                .candidates
                .iter()
                .zip(&other.candidates)
                .all(|(a, b)| a.id == b.id)
    }
}

impl AddMemberPickerState {
    /// Creates a new Add Member sub-mode initialized for an immediate or debounced search.
    #[must_use]
    pub(crate) const fn open(request_id: u64) -> Self {
        Self {
            query: String::new(),
            debounce_ticks: 0,
            loading: true,
            candidates: Vec::new(),
            selected: 0,
            request_id,
        }
    }

    /// Returns candidate workspace users excluding users already present in `existing_members`.
    #[must_use]
    pub(crate) fn eligible_candidates<'a>(
        &'a self,
        existing_members: &[ChannelMemberEntry],
    ) -> Vec<&'a User> {
        self.candidates
            .iter()
            .filter(|user| {
                !existing_members
                    .iter()
                    .any(|member| member.user_id() == user.id)
            })
            .collect()
    }
}

/// Section header kind in the grouped `Members` tab list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MembersSectionKind {
    Admins,
    Teams,
    Members,
    PendingInvitations,
}

/// Single visual row rendered in the `Members` tab list.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ChannelMembersDisplayRow<'a> {
    /// Non-selectable blank separator row between member groups.
    Spacer,
    /// Non-selectable section header with item count.
    SectionHeader(MembersSectionKind, usize),
    /// Selectable channel member entry (admin or regular/guest member).
    Member(&'a ChannelMemberEntry),
    /// Selectable linked user group / team row.
    Group(&'a ChannelGroup),
    /// Selectable pending external guest email invitation row.
    PendingGuest(&'a PendingGuestInvite),
    /// Selectable pagination footer row to fetch the next page of members.
    LoadMore,
}

impl ChannelMembersDisplayRow<'_> {
    /// Returns `true` if this row can be highlighted/selected by keyboard or mouse.
    #[must_use]
    pub(crate) const fn is_selectable(&self) -> bool {
        !matches!(self, Self::Spacer | Self::SectionHeader(_, _))
    }
}

/// Builds the flattened visual row list for the `Members` tab from `snapshot`.
#[must_use]
pub(crate) fn build_members_display_rows<'a>(
    snapshot: &'a ChannelInfoSnapshot,
    query: &str,
    channel_kind: ChannelType,
    viewer_is_guest: bool,
) -> Vec<ChannelMembersDisplayRow<'a>> {
    let grouped = snapshot.grouped_members(query, channel_kind, viewer_is_guest);
    let mut rows = Vec::with_capacity(grouped.total_count() + 6);
    push_section(
        &mut rows,
        MembersSectionKind::Admins,
        grouped.admins,
        ChannelMembersDisplayRow::Member,
    );
    push_section(
        &mut rows,
        MembersSectionKind::Teams,
        grouped.groups,
        ChannelMembersDisplayRow::Group,
    );
    push_section(
        &mut rows,
        MembersSectionKind::Members,
        grouped.members,
        ChannelMembersDisplayRow::Member,
    );
    if snapshot.members_has_more {
        rows.push(ChannelMembersDisplayRow::LoadMore);
    }
    push_section(
        &mut rows,
        MembersSectionKind::PendingInvitations,
        grouped.pending_guests,
        ChannelMembersDisplayRow::PendingGuest,
    );
    rows
}

fn push_section<'a, T>(
    rows: &mut Vec<ChannelMembersDisplayRow<'a>>,
    kind: MembersSectionKind,
    items: Vec<T>,
    map: impl Fn(T) -> ChannelMembersDisplayRow<'a>,
) {
    if !items.is_empty() {
        if !rows.is_empty() {
            rows.push(ChannelMembersDisplayRow::Spacer);
        }
        rows.push(ChannelMembersDisplayRow::SectionHeader(kind, items.len()));
        rows.extend(items.into_iter().map(map));
    }
}

/// Returns the visual row indices of all selectable rows in `rows`.
#[must_use]
pub(crate) fn selectable_member_row_indices(rows: &[ChannelMembersDisplayRow<'_>]) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter_map(|(idx, row)| row.is_selectable().then_some(idx))
        .collect()
}

/// Interactive state for the tabbed Channel Info & Members modal (`Ctrl+Alt+I`).
#[expect(
    clippy::struct_excessive_bools,
    reason = "modal tracks independent loading, pagination, mutation, and filter focus flags"
)]
#[derive(Debug, Clone)]
pub(crate) struct ChannelInfoModalState {
    pub(crate) channel_id: Uuid,
    pub(crate) active_tab: ChannelInfoTab,
    pub(crate) loading: bool,
    pub(crate) loading_more: bool,
    pub(crate) mutating: bool,
    pub(crate) error: Option<String>,
    pub(crate) snapshot: Option<ChannelInfoSnapshot>,
    pub(crate) info_selected: usize,
    pub(crate) members_selected: usize,
    pub(crate) filter_query: String,
    pub(crate) filter_focused: bool,
    pub(crate) add_member: Option<AddMemberPickerState>,
    pub(crate) pending_confirm: Option<ChannelInfoConfirm>,
    pub(crate) files: ChannelInfoFilesState,
}

impl PartialEq for ChannelInfoModalState {
    fn eq(&self, other: &Self) -> bool {
        self.channel_id == other.channel_id
            && self.active_tab == other.active_tab
            && self.loading == other.loading
            && self.loading_more == other.loading_more
            && self.mutating == other.mutating
            && self.error == other.error
            && self.info_selected == other.info_selected
            && self.members_selected == other.members_selected
            && self.filter_query == other.filter_query
            && self.filter_focused == other.filter_focused
            && self.add_member == other.add_member
            && self.pending_confirm == other.pending_confirm
            && self.files == other.files
            && self.snapshot.as_ref().map(|s| {
                (
                    s.channel_id,
                    s.members.len(),
                    s.groups.len(),
                    s.pending_guests.len(),
                    s.members_has_more,
                )
            }) == other.snapshot.as_ref().map(|s| {
                (
                    s.channel_id,
                    s.members.len(),
                    s.groups.len(),
                    s.pending_guests.len(),
                    s.members_has_more,
                )
            })
    }
}

impl ChannelInfoModalState {
    /// Creates a new modal state for `channel_id` starting on `active_tab`.
    #[must_use]
    pub(crate) fn open(channel_id: Uuid, active_tab: ChannelInfoTab) -> Self {
        Self {
            channel_id,
            active_tab,
            loading: true,
            loading_more: false,
            mutating: false,
            error: None,
            snapshot: None,
            info_selected: 0,
            members_selected: 0,
            filter_query: String::new(),
            filter_focused: false,
            add_member: None,
            pending_confirm: None,
            files: ChannelInfoFilesState::default(),
        }
    }

    /// Returns `true` when any async load, mutation, or debounced search is active.
    #[must_use]
    pub(crate) fn is_busy(&self) -> bool {
        self.loading
            || self.loading_more
            || self.mutating
            || self.files.is_busy()
            || self
                .add_member
                .as_ref()
                .is_some_and(|add| add.loading || add.debounce_ticks > 0)
    }

    /// Switches to `tab` (`Info`, `Members`, or `Files`), clearing transient sub-modes.
    pub(crate) fn set_tab(&mut self, tab: ChannelInfoTab) {
        if self.active_tab != tab {
            self.active_tab = tab;
            self.filter_focused = false;
            self.add_member = None;
            self.pending_confirm = None;
        }
    }

    /// Cycles across `Info` -> `Members` -> `Files` (forward or backward).
    pub(crate) fn cycle_tab(&mut self, forward: bool) {
        let next = if forward {
            self.active_tab.next()
        } else {
            self.active_tab.prev()
        };
        self.set_tab(next);
    }
}
