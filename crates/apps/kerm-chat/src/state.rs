//! TEA application state container and core helpers for `kerm-chat`.

mod ack;
mod appearance;
mod broadcast_confirm;
mod browse_channels;
mod category_crud;
mod category_ops;
mod channel_info;
mod channel_lifecycle;
mod channel_notify;
mod composer;
mod dm_picker;
mod drafts;
mod drafts_view;
mod edit_history_modal;
mod forward_modal;
mod init;
mod lookup;
mod media_preview;
mod move_channel;
mod move_thread_modal;
mod onboarding;
mod overlays;
mod pin;
mod pinned_modal;
mod post_items_picker;
mod post_nav;
mod posts;
mod priority_picker;
mod reactions;
mod remind_picker;
mod reminders_modal;
pub(crate) mod render_cache;
mod schedule_modal;
mod search;
mod search_modal;
mod sidebar;
mod sidebar_actions;
mod sidebar_sections;
mod stream;
mod thread;
mod threads_view;
mod types;
mod typing;

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    time::Instant,
};

use kerm_chat_api::models::{
    channel::{Channel, ChannelCategory, ChannelMember},
    conference::Conference,
    emoji::CustomEmoji,
    post::PostAcknowledgement,
    server::Server,
    user::{CurrentUser, CustomStatus, PresenceState, User},
};
use kerm_chat_core::{
    attachments::PendingAttachment,
    command::ServerCommand,
    config::NotificationConfig,
    messages::ComposerPriority,
    sidebar::{HiddenConversations, SidebarMoveSession},
    sync::InFlightTracker,
    typing::TypingTracker,
};
use kerm_chat_rt::ConnectionState;
use kerm_core::{AuthBackend, UpdateCheckFrequency};
use kerm_tui::{
    ColorScheme, GraphicsProtocol, HyperlinkRegion, InlineCycleState, InputHistory,
    NotifyCapabilities, SpinnerFrame, Theme, ThemeRegistry,
};
use ratatui_textarea::TextArea;
use uuid::Uuid;

pub(crate) use self::{
    broadcast_confirm::{BroadcastConfirmState, BroadcastSendTarget, PendingBroadcastSend},
    browse_channels::BrowseChannelsModalState,
    category_crud::{CategoryDeleteConfirmState, CategoryInputModalState, CategoryInputMode},
    category_ops::{CategoryMarkReadConfirmState, CategorySortModalState},
    channel_info::{
        ADD_MEMBER_DEBOUNCE_TICKS, AddMemberPickerState, ChannelInfoConfirm, ChannelInfoModalState,
        ChannelInfoQuickAction, ChannelMembersDisplayRow, MembersSectionKind,
        build_members_display_rows, selectable_member_row_indices,
    },
    channel_lifecycle::{
        ChannelArchiveConfirmState, ChannelEditModalState, ChannelPrivacyConfirmState,
        ConvertGmModalState, CreateChannelField, CreateChannelModalState,
    },
    channel_notify::ChannelNotifyState,
    dm_picker::{DmCandidate, DmPickerItem, DmPickerState, SwitcherItem},
    drafts::{DraftEntry, DraftKey, DraftStore},
    drafts_view::{DraftsTab, DraftsViewState, ScheduledPostEntry, ScheduledStore},
    edit_history_modal::{EditHistoryModalState, EditHistoryPreviewMode},
    forward_modal::{ForwardModalFocus, ForwardPostModalState, ForwardPostPreview},
    move_channel::MoveChannelModalState,
    move_thread_modal::MoveThreadModalState,
    onboarding::{
        OnboardingFeedback, OnboardingFocus, OnboardingSaveMode, OnboardingState, Screen,
        cycle_onboarding_save_mode,
    },
    overlays::{
        AckDetailsModalState, DeleteConfirmState, InfoCardModalState, KeymapPickerState,
        MarkAllReadConfirmState, MediaPreviewContent, MediaPreviewState, NotifySettingsState,
        Overlay, PreviewSource, QuickSwitcherState, ReactionPickerState, SearchModalState,
        SearchTab, StatusPickerState, ThemePickerState, WorkspacePickerState, clamp_list_index,
    },
    pinned_modal::PinnedModalState,
    post_items_picker::{PostItemAction, PostItemsPickerState, PostPickerItem},
    priority_picker::PriorityPickerState,
    reactions::{ReactionCandidate, filtered_reactions_for_post},
    remind_picker::{RemindPickerFocus, RemindPickerState},
    reminders_modal::RemindersModalState,
    render_cache::{MediaPreviewTextCache, MessageRenderCache, PostMarkdownCache},
    schedule_modal::{ScheduleModalFocus, ScheduleModalMode, ScheduleModalState, ScheduleSource},
    sidebar_actions::SidebarActionsModalState,
    sidebar_sections::{CategoryCollapseChange, dm_peer_id, effective_mention_count},
    stream::MessageStreamState,
    thread::{InFlightThreadReply, LoadedThreadPage, ThreadState},
    threads_view::{MainView, THREADS_PAGE_SIZE, ThreadsFilter, ThreadsViewState},
    types::{
        Banner, BannerKind, ChannelEntry, CompletionVisibility, EditingPost, FocusPane,
        InlineScrollbarHit, LayoutRegions, LineLink, LoadStatus, LoadedPostPage,
        MAX_CHANNEL_POSTS_BUFFER, MentionSearchState, MouseCapture, MutedVisibility,
        PaginationState, PostSpan, RealtimeSyncState, SidebarHeader, SidebarMuteTarget, SidebarRow,
        SidebarSectionTitle, channel_kind_glyph,
    },
    typing::TypingIndicator,
};
#[cfg(test)]
pub(crate) use self::{
    overlays::SEARCH_DEBOUNCE_TICKS, stream::PREFETCH_THRESHOLD_LINES,
    threads_view::ThreadsLoadPhase,
};
use crate::keymap::ChatKeymap;

/// Complete mutable TUI state owned by the single UI event loop.
#[expect(
    clippy::struct_excessive_bools,
    reason = "top-level TEA AppState holds orthogonal runtime and capability flags"
)]
#[derive(Debug)]
pub(crate) struct AppState {
    pub(crate) theme_registry: ThemeRegistry,
    pub(crate) theme_name: String,
    pub(crate) theme: Theme,
    pub(crate) theme_auto: bool,
    pub(crate) detected_color_scheme: Option<ColorScheme>,
    pub(crate) keymap_registry: kerm_tui::KeymapRegistry,
    pub(crate) keymap_name: String,
    pub(crate) keymap: ChatKeymap,
    pub(crate) mouse_capture: MouseCapture,
    pub(crate) graphics_protocol: GraphicsProtocol,
    pub(crate) osc8_hyperlinks: bool,
    pub(crate) code_line_numbers: bool,
    pub(crate) hyperlink_regions: RefCell<Vec<HyperlinkRegion>>,
    pub(crate) reduced_motion: bool,
    pub(crate) spinner_frame: usize,
    pub(crate) screen: Screen,
    pub(crate) main_view: MainView,
    pub(crate) focus: FocusPane,
    pub(crate) overlay: Overlay,
    pub(crate) load_status: LoadStatus,
    pub(crate) connection_state: ConnectionState,
    pub(crate) realtime_sync: RealtimeSyncState,
    pub(crate) should_quit: bool,
    pub(crate) terminal_focused: bool,
    pub(crate) notifications: NotificationConfig,
    pub(crate) notify_caps: NotifyCapabilities,
    pub(crate) last_notify_at: HashMap<Uuid, Instant>,
    pub(crate) last_window_title: Option<String>,
    pub(crate) update_check: UpdateCheckFrequency,
    pub(crate) available_update_version: Option<String>,
    pub(crate) workspace_generation: u64,
    pub(crate) workspace_switch_request_id: u64,
    pub(crate) servers: Vec<Server>,
    pub(crate) active_server_idx: usize,
    pub(crate) me: Option<CurrentUser>,
    pub(crate) my_custom_status: Option<CustomStatus>,
    pub(crate) channels: Vec<Channel>,
    pub(crate) members: HashMap<Uuid, ChannelMember>,
    pub(crate) channel_member_counts: HashMap<Uuid, u64>,
    pub(crate) pending_broadcast_check: Option<PendingBroadcastSend>,
    pub(crate) broadcast_check_request_id: u64,
    pub(crate) categories: Vec<ChannelCategory>,
    pub(crate) category_order: Vec<String>,
    pub(crate) threads_view: ThreadsViewState,
    pub(crate) drafts_view: DraftsViewState,
    pub(crate) drafts: DraftStore,
    pub(crate) scheduled: ScheduledStore,
    pub(crate) flagged_post_ids: HashSet<Uuid>,
    pub(crate) bookmark_requests: InFlightTracker<Uuid, bool>,
    pub(crate) pin_requests: InFlightTracker<Uuid, bool>,
    pub(crate) ack_requests: InFlightTracker<Uuid, Option<PostAcknowledgement>>,
    pub(crate) custom_emojis: Vec<CustomEmoji>,
    pub(crate) active_conferences: Vec<Conference>,
    pub(crate) server_commands: Vec<ServerCommand>,
    pub(crate) reminder_custom_date: bool,
    pub(crate) sidebar_categories_limit: Option<u32>,
    pub(crate) max_post_size: usize,
    pub(crate) users: HashMap<Uuid, User>,
    pub(crate) statuses: HashMap<Uuid, PresenceState>,
    pub(crate) channel_entries: Vec<ChannelEntry>,
    pub(crate) ephemeral_collapsed_sections: HashSet<String>,
    pub(crate) sidebar_section_limits: HashMap<String, usize>,
    pub(crate) muted_visibility: MutedVisibility,
    pub(crate) sidebar_unread_only: bool,
    pub(crate) show_unread_section: bool,
    pub(crate) hidden_conversations: HiddenConversations,
    pub(crate) sidebar_rows: Vec<SidebarRow>,
    pub(crate) selected_row: usize,
    pub(crate) sidebar_move: Option<SidebarMoveSession>,
    pub(crate) deferred_channels_refresh: bool,
    pub(crate) active_channel_id: Option<Uuid>,
    pub(crate) preview_channel: Option<Channel>,
    pub(crate) preview_return_channel_id: Option<Uuid>,
    pub(crate) joining_channel_id: Option<Uuid>,
    pub(crate) stream: MessageStreamState,
    pub(crate) posts_request_id: u64,
    pub(crate) older_posts_request_id: u64,
    pub(crate) newer_posts_request_id: u64,
    pub(crate) oldest_post_id: Option<Uuid>,
    pub(crate) newest_post_id: Option<Uuid>,
    pub(crate) pagination: PaginationState,
    pub(crate) newer_pagination: PaginationState,
    pub(crate) pending_jump_post_id: Option<Uuid>,
    pub(crate) unread_divider_at: Option<u64>,
    pub(crate) suppress_channel_read_receipt: bool,
    pub(crate) has_limitation: bool,
    pub(crate) layout: Cell<LayoutRegions>,
    pub(crate) composer: TextArea<'static>,
    pub(crate) composer_priority: ComposerPriority,
    pub(crate) composer_preview: bool,
    pub(crate) pending_attachments: Vec<PendingAttachment>,
    pub(crate) editing_post: Option<EditingPost>,
    pub(crate) editing_scheduled: Option<ScheduledPostEntry>,
    pub(crate) completion_visibility: CompletionVisibility,
    pub(crate) inline_cycle: InlineCycleState,
    pub(crate) mention_search: MentionSearchState,
    pub(crate) input_history: InputHistory,
    pub(crate) last_viewed_post: HashMap<Uuid, Uuid>,
    pub(crate) typing: TypingTracker,
    pub(crate) banner: Option<Banner>,
    pub(crate) thread: Option<Box<ThreadState>>,
    pub(crate) thread_request_id: u64,
    pub(crate) preview_request_id: u64,
    pub(crate) search_request_id: u64,
    pub(crate) flagged_request_id: u64,
    pub(crate) pinned_modal_request_id: u64,
    pub(crate) channel_info_request_id: u64,
    pub(crate) dm_search_request_id: u64,
    pub(crate) forward_post_request_id: u64,
    pub(crate) move_thread_request_id: u64,
    pub(crate) edit_history_request_id: u64,
    pub(crate) browse_channels_gen: u64,
    pub(crate) switcher_channels_gen: u64,
    pub(crate) auth_backend: AuthBackend,
    pub(crate) help_scroll: u16,
}

impl AppState {
    /// Returns the active [`SpinnerFrame`] respecting `reduced_motion`.
    #[must_use]
    pub(crate) const fn spinner(&self) -> SpinnerFrame {
        SpinnerFrame::from_state(self.spinner_frame, self.reduced_motion)
    }

    /// Allocates a new monotonic workspace generation ID to fence stale async tasks.
    pub(crate) const fn next_workspace_generation(&mut self) -> u64 {
        self.workspace_generation = self.workspace_generation.wrapping_add(1);
        self.workspace_switch_request_id = self.workspace_switch_request_id.wrapping_add(1);
        self.workspace_generation
    }

    /// Allocates a new monotonic request ID for on-demand channel stats broadcast checks.
    pub(crate) const fn next_broadcast_check_request_id(&mut self) -> u64 {
        self.broadcast_check_request_id = self.broadcast_check_request_id.wrapping_add(1);
        self.broadcast_check_request_id
    }

    /// Allocates a new monotonic request ID for Channel Info Add Member user searches.
    pub(crate) const fn next_channel_info_request_id(&mut self) -> u64 {
        self.channel_info_request_id = self.channel_info_request_id.wrapping_add(1);
        self.channel_info_request_id
    }

    /// Allocates a new monotonic request ID for Forward Post modal submissions.
    pub(crate) const fn next_forward_post_request_id(&mut self) -> u64 {
        self.forward_post_request_id = self.forward_post_request_id.wrapping_add(1);
        self.forward_post_request_id
    }

    /// Allocates a new monotonic request ID for Move Thread modal submissions.
    pub(crate) const fn next_move_thread_request_id(&mut self) -> u64 {
        self.move_thread_request_id = self.move_thread_request_id.wrapping_add(1);
        self.move_thread_request_id
    }

    /// Allocates a new monotonic request ID for Post Edit History loads and restores.
    pub(crate) const fn next_edit_history_request_id(&mut self) -> u64 {
        self.edit_history_request_id = self.edit_history_request_id.wrapping_add(1);
        self.edit_history_request_id
    }

    /// Inserts or updates cached user profiles and invalidates rendered message lines if non-empty.
    pub(crate) fn insert_users(&mut self, users: impl IntoIterator<Item = User>) {
        let mut changed = false;
        for user in users {
            self.users.insert(user.id, user);
            changed = true;
        }
        if changed {
            self.stream.bump_revision();
            if let Some(thread) = self.thread.as_deref_mut() {
                thread.stream.bump_revision();
            }
        }
    }

    /// Returns the currently active workspace server, if loaded.
    #[must_use]
    pub(crate) fn active_server(&self) -> Option<&Server> {
        self.servers.get(self.active_server_idx)
    }

    /// Finds `channel_id` in joined workspace channels or the active preview channel.
    #[must_use]
    pub(crate) fn channel_or_preview(&self, channel_id: Uuid) -> Option<&Channel> {
        self.channels
            .iter()
            .find(|ch| ch.id == channel_id)
            .or_else(|| {
                self.preview_channel
                    .as_ref()
                    .filter(|ch| ch.id == channel_id)
            })
    }

    /// Returns the [`ChannelType`] for `channel_id`, defaulting to [`ChannelType::Public`].
    #[must_use]
    pub(crate) fn channel_kind(
        &self,
        channel_id: Uuid,
    ) -> kerm_chat_api::models::channel::ChannelType {
        self.channel_or_preview(channel_id)
            .map_or(kerm_chat_api::models::channel::ChannelType::Public, |ch| {
                ch.kind
            })
    }
}
