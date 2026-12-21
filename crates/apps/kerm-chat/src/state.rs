//! TEA application state container and core helpers for `kerm-chat`.

mod appearance;
mod broadcast_confirm;
mod channel_notify;
mod composer;
mod dm_picker;
mod drafts;
mod drafts_view;
mod lookup;
mod media_preview;
mod onboarding;
mod overlays;
mod pin;
mod pinned_modal;
mod post_items_picker;
mod post_nav;
mod posts;
mod reactions;
mod remind_picker;
mod reminders_modal;
pub(crate) mod render_cache;
mod schedule_modal;
mod search;
mod sidebar;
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
    server::Server,
    user::{CurrentUser, CustomStatus, PresenceState, User},
};
use kerm_chat_core::{
    attachments::PendingAttachment, command::ServerCommand, config::NotificationConfig,
    typing::TypingTracker,
};
use kerm_chat_rt::ConnectionState;
use kerm_core::{AuthBackend, UpdateCheckFrequency};
use kerm_tui::{
    GraphicsProtocol, HyperlinkRegion, InlineCycleState, InputHistory, KeymapPreset,
    NotifyCapabilities, Theme, ThemePreset, ThemeRegistry,
};
use ratatui_textarea::TextArea;
use uuid::Uuid;

use self::composer::new_configured_composer;
pub(crate) use self::{
    broadcast_confirm::{BroadcastConfirmState, BroadcastSendTarget, PendingBroadcastSend},
    channel_notify::ChannelNotifyState,
    dm_picker::{DmCandidate, DmPickerState, SwitcherItem},
    drafts::{DraftEntry, DraftKey, DraftStore},
    drafts_view::{DraftsTab, DraftsViewState, ScheduledPostEntry, ScheduledStore},
    onboarding::{
        OnboardingFeedback, OnboardingFocus, OnboardingSaveMode, OnboardingState, Screen,
        cycle_onboarding_save_mode,
    },
    overlays::{
        DeleteConfirmState, KeymapPickerState, MarkAllReadConfirmState, MediaPreviewContent,
        MediaPreviewState, NotifySettingsState, Overlay, PreviewSource, QuickSwitcherState,
        ReactionPickerState, SearchModalState, SearchTab, StatusPickerState, ThemePickerState,
        WorkspacePickerState,
    },
    pinned_modal::PinnedModalState,
    post_items_picker::{PostItemAction, PostItemsPickerState, PostPickerItem},
    reactions::{ReactionCandidate, filtered_reactions_for_post},
    remind_picker::{RemindPickerFocus, RemindPickerState},
    reminders_modal::RemindersModalState,
    render_cache::{MediaPreviewTextCache, MessageRenderCache, PostMarkdownCache},
    schedule_modal::{ScheduleModalFocus, ScheduleModalMode, ScheduleModalState, ScheduleSource},
    sidebar_sections::{CategoryCollapseChange, dm_peer_id, effective_mention_count},
    stream::MessageStreamState,
    thread::{InFlightThreadReply, LoadedThreadPage, ThreadState},
    threads_view::{MainView, THREADS_PAGE_SIZE, ThreadsFilter, ThreadsViewState},
    types::{
        Banner, BannerKind, ChannelEntry, CompletionVisibility, EditingPost, FocusPane,
        InlineScrollbarHit, LayoutRegions, LineLink, LoadStatus, LoadedPostPage,
        MAX_CHANNEL_POSTS_BUFFER, MentionSearchState, MouseCapture, MutedVisibility,
        POSTS_PAGE_SIZE, PaginationState, PostSpan, RealtimeSyncState, SidebarHeader,
        SidebarMuteTarget, SidebarRow, SidebarSectionTitle, channel_kind_glyph,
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
    pub(crate) keymap_registry: kerm_tui::KeymapRegistry,
    pub(crate) keymap_name: String,
    pub(crate) keymap: ChatKeymap,
    pub(crate) mouse_capture: MouseCapture,
    pub(crate) graphics_protocol: GraphicsProtocol,
    pub(crate) osc8_hyperlinks: bool,
    pub(crate) hyperlink_regions: RefCell<Vec<HyperlinkRegion>>,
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
    pub(crate) bookmark_request_ids: HashMap<Uuid, u64>,
    pub(crate) pin_request_ids: HashMap<Uuid, u64>,
    pub(crate) custom_emojis: Vec<CustomEmoji>,
    pub(crate) active_conferences: Vec<Conference>,
    pub(crate) server_commands: Vec<ServerCommand>,
    pub(crate) reminder_custom_date: bool,
    pub(crate) max_post_size: usize,
    pub(crate) users: HashMap<Uuid, User>,
    pub(crate) statuses: HashMap<Uuid, PresenceState>,
    pub(crate) channel_entries: Vec<ChannelEntry>,
    pub(crate) ephemeral_collapsed_sections: HashSet<String>,
    pub(crate) muted_visibility: MutedVisibility,
    pub(crate) sidebar_unread_only: bool,
    pub(crate) sidebar_rows: Vec<SidebarRow>,
    pub(crate) selected_row: usize,
    pub(crate) active_channel_id: Option<Uuid>,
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
    pub(crate) pin_request_id: u64,
    pub(crate) pinned_modal_request_id: u64,
    pub(crate) dm_search_request_id: u64,
    pub(crate) auth_backend: AuthBackend,
    pub(crate) help_scroll: u16,
}

impl AppState {
    /// Creates an initial loading state for the chat screen with the chosen [`ThemePreset`].
    #[must_use]
    pub(crate) fn new(preset: ThemePreset) -> Self {
        Self::with_screen(preset, Screen::Chat, LoadStatus::LoadingWorkspace)
    }

    /// Creates an initial state opening directly on the onboarding screen.
    #[must_use]
    pub(crate) fn onboarding(
        preset: ThemePreset,
        env_path_display: String,
        initial_error: Option<String>,
    ) -> Self {
        Self::with_screen(
            preset,
            Screen::Onboarding(Box::new(OnboardingState::new(
                env_path_display,
                initial_error,
            ))),
            LoadStatus::Ready,
        )
    }

    #[expect(
        clippy::too_many_lines,
        reason = "single struct literal initializing all AppState fields"
    )]
    fn with_screen(preset: ThemePreset, screen: Screen, load_status: LoadStatus) -> Self {
        let theme = Theme::from_preset(preset);
        Self {
            composer: new_configured_composer(&theme),
            theme_registry: ThemeRegistry::builtin(),
            theme_name: preset.as_str().to_owned(),
            theme,
            keymap_registry: kerm_tui::KeymapRegistry::built_in(),
            keymap_name: KeymapPreset::default().as_str().to_owned(),
            keymap: ChatKeymap::default(),
            mouse_capture: MouseCapture::Enabled,
            graphics_protocol: GraphicsProtocol::Halfblocks,
            osc8_hyperlinks: false,
            hyperlink_regions: RefCell::new(Vec::new()),
            spinner_frame: 0,
            screen,
            main_view: MainView::Channel,
            focus: FocusPane::Composer,
            overlay: Overlay::None,
            load_status,
            connection_state: ConnectionState::Disconnected,
            realtime_sync: RealtimeSyncState::synced(),
            should_quit: false,
            terminal_focused: true,
            notifications: NotificationConfig::default(),
            notify_caps: NotifyCapabilities::detect_from_env(|_| None),
            last_notify_at: HashMap::new(),
            last_window_title: None,
            update_check: UpdateCheckFrequency::default(),
            available_update_version: None,
            workspace_generation: 1,
            workspace_switch_request_id: 0,
            servers: Vec::new(),
            active_server_idx: 0,
            me: None,
            my_custom_status: None,
            channels: Vec::new(),
            members: HashMap::new(),
            channel_member_counts: HashMap::new(),
            pending_broadcast_check: None,
            broadcast_check_request_id: 0,
            categories: Vec::new(),
            category_order: Vec::new(),
            threads_view: ThreadsViewState::default(),
            drafts_view: DraftsViewState::default(),
            drafts: DraftStore::new(),
            scheduled: ScheduledStore::new(),
            flagged_post_ids: HashSet::new(),
            bookmark_request_ids: HashMap::new(),
            pin_request_ids: HashMap::new(),
            custom_emojis: Vec::new(),
            active_conferences: Vec::new(),
            server_commands: Vec::new(),
            reminder_custom_date: true,
            max_post_size: kerm_chat_core::DEFAULT_MAX_POST_SIZE,
            users: HashMap::new(),
            statuses: HashMap::new(),
            channel_entries: Vec::new(),
            ephemeral_collapsed_sections: HashSet::new(),
            muted_visibility: MutedVisibility::Collapsed,
            sidebar_unread_only: false,
            sidebar_rows: Vec::new(),
            selected_row: 0,
            active_channel_id: None,
            stream: MessageStreamState::default(),
            posts_request_id: 0,
            older_posts_request_id: 0,
            newer_posts_request_id: 0,
            oldest_post_id: None,
            newest_post_id: None,
            pagination: PaginationState::Exhausted,
            newer_pagination: PaginationState::Exhausted,
            pending_jump_post_id: None,
            unread_divider_at: None,
            suppress_channel_read_receipt: false,
            has_limitation: false,
            layout: Cell::new(LayoutRegions::default()),
            pending_attachments: Vec::new(),
            editing_post: None,
            editing_scheduled: None,
            completion_visibility: CompletionVisibility::Visible,
            inline_cycle: InlineCycleState::default(),
            mention_search: MentionSearchState::default(),
            input_history: InputHistory::default(),
            last_viewed_post: HashMap::new(),
            typing: TypingTracker::new(),
            banner: None,
            thread: None,
            thread_request_id: 0,
            preview_request_id: 0,
            search_request_id: 0,
            flagged_request_id: 0,
            pin_request_id: 0,
            pinned_modal_request_id: 0,
            dm_search_request_id: 0,
            auth_backend: AuthBackend::Auto,
            help_scroll: 0,
        }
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
}
