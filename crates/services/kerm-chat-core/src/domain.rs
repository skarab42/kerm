//! UI-agnostic chat domain value types, sidebar models, drafts, pagination, and thread views.

use kerm_chat_api::models::{
    channel::{Channel, ChannelType, ChannelUnreadSummary},
    draft::Draft,
    post::{PostList, PostPriority},
    user::{PresenceState, User},
};
use uuid::Uuid;

use crate::messages::normalize_scoped_priority;

/// Number of threads requested per page in the dedicated Threads view.
pub const THREADS_PAGE_SIZE: u16 = 30;

/// Sidebar display state for the `MUTED` channels section.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MutedVisibility {
    /// Shown collapsed at the bottom of the sidebar (startup default).
    #[default]
    Collapsed,
    /// Expanded by the user for the current session.
    Expanded,
    /// Omitted from the sidebar (`[chat] hide_muted = true` in `config.toml`).
    Hidden,
}

impl MutedVisibility {
    /// Updates collapse state unless hidden, returning `true` if the state changed.
    pub const fn set_collapsed(&mut self, collapsed: bool) -> bool {
        let next = if collapsed {
            Self::Collapsed
        } else {
            Self::Expanded
        };
        if matches!(*self, Self::Hidden)
            || matches!(
                (*self, next),
                (Self::Collapsed, Self::Collapsed) | (Self::Expanded, Self::Expanded)
            )
        {
            false
        } else {
            *self = next;
            true
        }
    }
}

/// Returns the visual prefix glyph (`#`, `🔒`, or `@`) for a channel kind.
#[must_use]
pub const fn channel_kind_glyph(kind: ChannelType) -> &'static str {
    match kind {
        ChannelType::Public => "#",
        ChannelType::Private => "🔒",
        ChannelType::Direct | ChannelType::Group => "@",
    }
}

/// Formats a channel display target (`#channel`, `🔒 channel`, or `@user`) from its kind and label.
#[must_use]
pub fn format_channel_target(kind: ChannelType, label: &str) -> String {
    let glyph = channel_kind_glyph(kind);
    if kind == ChannelType::Private {
        format!("{glyph} {label}")
    } else {
        format!("{glyph}{label}")
    }
}

/// Returns the effective CRT root/urgent unread mention count for a channel.
#[must_use]
pub fn effective_mention_count(unread: &ChannelUnreadSummary) -> u64 {
    unread.mention_root_count.max(unread.urgent_mention_count)
}

/// Composite key matching kChat's draft primary key `(channel_id, root_id)`.
pub type DraftKey = (Uuid, Option<Uuid>);

/// Local representation of an active channel or thread composer draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftEntry {
    /// Target channel ID.
    pub channel_id: Uuid,
    /// Optional root post ID for thread reply drafts.
    pub root_id: Option<Uuid>,
    /// Draft message body.
    pub message: String,
    /// Optional normalized message priority (always `None` for thread reply drafts).
    pub priority: Option<PostPriority>,
    /// Last modification timestamp in Unix milliseconds.
    pub update_at: u64,
    /// `true` when this entry was restored after a failed server `DELETE` and is awaiting retry.
    pub delete_failed: bool,
}

impl DraftEntry {
    /// Builds a [`DraftEntry`] from a server [`Draft`] payload.
    #[must_use]
    pub fn from_api(draft: Draft) -> Self {
        let priority = normalize_scoped_priority(draft.root_id, draft.priority);
        Self {
            channel_id: draft.channel_id,
            root_id: draft.root_id,
            message: draft.message,
            priority,
            update_at: draft.update_at.max(draft.create_at),
            delete_failed: false,
        }
    }

    /// Returns the composite `(channel_id, root_id)` key for this draft.
    #[must_use]
    pub const fn key(&self) -> DraftKey {
        (self.channel_id, self.root_id)
    }
}

/// Pre-resolved sidebar channel row.
#[derive(Debug, Clone)]
pub struct ChannelEntry {
    /// Underlying channel metadata.
    pub channel: Channel,
    /// Computed unread / mention summary for the current user.
    pub unread: ChannelUnreadSummary,
    /// Sanitized display label (channel name or DM peer name).
    pub label: String,
    /// Optional presence status for 1-on-1 DM peers.
    pub peer_status: Option<PresenceState>,
    /// Whether this channel or its parent category is muted.
    pub muted: bool,
}

impl ChannelEntry {
    /// Returns a formatted target string (`#channel`, `🔒 channel`, or `@user`) for UI display.
    #[must_use]
    pub fn display_target(&self) -> String {
        format_channel_target(self.channel.kind, &self.label)
    }
}

/// Locale-agnostic title for a collapsible sidebar section header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarSectionTitle {
    /// Optional top unreads section lifting all unread channels and mentions.
    Unreads,
    /// Favorites section.
    Favorites,
    /// Public/private channels section.
    Channels,
    /// Direct messages section.
    DirectMessages,
    /// Muted channels section.
    Muted,
    /// User-defined custom category title.
    Custom(String),
}

/// Collapsible sidebar section header metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarHeader {
    /// Stable section identifier (e.g. `"channels"`, `"cat:<id>"`).
    pub id: String,
    /// Locale-agnostic section title.
    pub title: SidebarSectionTitle,
    /// Whether the section is currently collapsed.
    pub collapsed: bool,
    /// Whether this category header itself is muted (custom categories).
    pub muted: bool,
    /// Number of items contained in this section.
    pub item_count: usize,
    /// Aggregated unread mention count across items in this section.
    pub unread_mentions: u64,
    /// Number of unmuted channels with unread messages in this section.
    pub unread_count: usize,
}

/// Single logical row in the left sidebar.
#[derive(Debug, Clone)]
pub enum SidebarRow {
    /// Dedicated Threads view entry row.
    ThreadsView,
    /// Dedicated Drafts & Scheduled view entry row.
    DraftsView,
    /// Collapsible section header row.
    Header(SidebarHeader),
    /// Channel or DM row.
    Channel(Box<ChannelEntry>),
    /// Progressive pagination control row revealing more hidden items in a section.
    ShowMore {
        /// Stable section identifier owning this control row.
        section_id: String,
        /// Number of remaining hidden items in the section.
        remaining: usize,
    },
}

/// Mutable sidebar target resolved from the currently highlighted sidebar row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarMuteTarget {
    /// A single channel row.
    Channel {
        /// Target channel ID.
        id: Uuid,
        /// Current mute state (`true` if muted).
        muted: bool,
    },
    /// A custom category header row.
    Category {
        /// Target custom category ID.
        id: String,
        /// Current mute state (`true` if muted).
        muted: bool,
    },
}

/// Locale-agnostic summary of who is currently typing in the active channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypingIndicator {
    /// One user is typing (`None` when the user profile is not cached yet).
    Single(Option<String>),
    /// Two users are typing.
    Pair(Option<String>, Option<String>),
    /// Three or more users are typing.
    Many(usize),
}

/// Active primary workspace view shown to the right of the sidebar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MainView {
    /// Standard channel/DM message stream and composer.
    #[default]
    Channel,
    /// Dedicated followed-threads inbox (`All` / `Unread`).
    Threads,
    /// Dedicated drafts and scheduled messages view (`Drafts` / `Scheduled`).
    Drafts,
}

/// Active tab inside the dedicated Drafts & Scheduled view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DraftsTab {
    /// Unsent channel and thread composer drafts.
    #[default]
    Drafts,
    /// Scheduled messages waiting for delivery (or failed delivery).
    Scheduled,
}

impl DraftsTab {
    /// Returns the opposite tab (`Drafts` ↔ `Scheduled`).
    #[must_use]
    pub const fn toggled(self) -> Self {
        let is_drafts = matches!(self, Self::Drafts);
        if is_drafts {
            Self::Scheduled
        } else {
            Self::Drafts
        }
    }

    /// Returns `true` when viewing scheduled messages.
    #[must_use]
    pub const fn is_scheduled(self) -> bool {
        matches!(self, Self::Scheduled)
    }
}

/// Active tab filter inside the dedicated Threads view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ThreadsFilter {
    /// All followed threads.
    #[default]
    All,
    /// Only followed threads with unread replies or mentions.
    Unread,
}

impl ThreadsFilter {
    /// Returns the opposite filter tab (`All` ↔ `Unread`).
    #[must_use]
    pub const fn toggled(self) -> Self {
        if self.is_unread() {
            Self::All
        } else {
            Self::Unread
        }
    }

    /// Returns `true` when restricting queries to unread threads.
    #[must_use]
    pub const fn is_unread(self) -> bool {
        matches!(self, Self::Unread)
    }
}

/// Asynchronous loading phase of the chat application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadStatus {
    /// Initial workspace metadata is loading.
    LoadingWorkspace,
    /// Active channel messages are loading.
    LoadingMessages,
    /// Workspace and active channel are ready.
    Ready,
}

/// Loaded channel post page bundled for stream application.
#[derive(Debug)]
pub struct LoadedPostPage {
    /// Target channel ID.
    pub channel_id: Uuid,
    /// Request fencing ID.
    pub request_id: u64,
    /// Server post page payload.
    pub posts: PostList,
    /// Newly resolved author profiles.
    pub users: Vec<User>,
    /// Whether this page came from an `Around(post_id)` jump query.
    pub is_around: bool,
}

/// Active composer edit session targeting an existing own post.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditingPost {
    /// Post ID being edited.
    pub post_id: Uuid,
    /// Channel ID containing the post.
    pub channel_id: Uuid,
    /// `true` when editing inside the thread reply composer.
    pub in_thread: bool,
}

/// State machine for upward history pagination (`before` cursor) in the active channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaginationState {
    /// More older pages may exist and no fetch is currently in flight.
    HasMore,
    /// An older-posts page fetch is currently in flight.
    Loading,
    /// All available older posts (or the local buffer cap) have been reached.
    #[default]
    Exhausted,
}
