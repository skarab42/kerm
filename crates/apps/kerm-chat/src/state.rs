//! TEA application state container and core helpers for `kerm-chat`.

mod composer;
mod drafts;
mod lookup;
mod overlays;
mod post_nav;
mod posts;
mod reactions;
mod search;
mod sidebar;
mod sidebar_sections;
mod stream;
mod thread;
mod types;
mod typing;

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    time::Instant,
};

use kerm_chat_api::models::{
    channel::{Channel, ChannelCategory, ChannelMember},
    emoji::CustomEmoji,
    server::Server,
    thread::ThreadSummary,
    user::{CurrentUser, CustomStatus, PresenceState, User},
};
use kerm_chat_rt::ConnectionState;
use kerm_tui::{
    GraphicsProtocol, InlineCycleState, InputHistory, NotifyCapabilities, Theme, ThemePreset,
};
use ratatui_textarea::TextArea;
use uuid::Uuid;

use self::composer::new_configured_composer;
pub(crate) use self::{
    drafts::{DraftEntry, DraftKey},
    overlays::{
        DeleteConfirmState, MediaPreviewContent, MediaPreviewState, NotifySettingsState, Overlay,
        PreviewSource, QuickSwitcherState, ReactionPickerState, SearchModalState, SearchTab,
        StatusPickerState, ThemePickerState, WorkspacePickerState,
    },
    reactions::{ReactionCandidate, filtered_reactions_for_post},
    sidebar::dm_peer_id,
    sidebar_sections::effective_mention_count,
    stream::MessageStreamState,
    thread::{InFlightThreadReply, LoadedThreadPage, ThreadState},
    types::{
        Banner, BannerKind, ChannelEntry, CompletionVisibility, EditingPost, FocusPane,
        LayoutRegions, LoadStatus, LoadedPostPage, MAX_CHANNEL_POSTS_BUFFER, MessageRenderCache,
        MouseCapture, MutedVisibility, OnboardingState, POSTS_PAGE_SIZE, PaginationState, PostSpan,
        RealtimeSyncState, Screen, SidebarHeader, SidebarMuteTarget, SidebarRow,
        channel_kind_glyph,
    },
};
#[cfg(test)]
pub(crate) use self::{overlays::SEARCH_DEBOUNCE_TICKS, stream::PREFETCH_THRESHOLD_LINES};
use crate::{attachments::PendingAttachment, config::NotificationConfig};

/// Complete mutable TUI state owned by the single UI event loop.
#[derive(Debug)]
pub(crate) struct AppState {
    pub(crate) theme_preset: ThemePreset,
    pub(crate) theme: Theme,
    pub(crate) mouse_capture: MouseCapture,
    pub(crate) graphics_protocol: GraphicsProtocol,
    pub(crate) spinner_frame: usize,
    pub(crate) screen: Screen,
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
    pub(crate) workspace_generation: u64,
    pub(crate) workspace_switch_request_id: u64,
    pub(crate) servers: Vec<Server>,
    pub(crate) active_server_idx: usize,
    pub(crate) me: Option<CurrentUser>,
    pub(crate) my_custom_status: Option<CustomStatus>,
    pub(crate) channels: Vec<Channel>,
    pub(crate) members: HashMap<Uuid, ChannelMember>,
    pub(crate) categories: Vec<ChannelCategory>,
    pub(crate) category_order: Vec<String>,
    pub(crate) unread_threads: Vec<ThreadSummary>,
    pub(crate) drafts: HashMap<DraftKey, DraftEntry>,
    pub(crate) flagged_post_ids: HashSet<Uuid>,
    pub(crate) bookmark_request_ids: HashMap<Uuid, u64>,
    pub(crate) custom_emojis: Vec<CustomEmoji>,
    pub(crate) users: HashMap<Uuid, User>,
    pub(crate) statuses: HashMap<Uuid, PresenceState>,
    pub(crate) channel_entries: Vec<ChannelEntry>,
    pub(crate) collapsed_sections: HashSet<String>,
    pub(crate) muted_visibility: MutedVisibility,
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
    pub(crate) has_limitation: bool,
    pub(crate) layout: Cell<LayoutRegions>,
    pub(crate) composer: TextArea<'static>,
    pub(crate) pending_attachments: Vec<PendingAttachment>,
    pub(crate) protected_channel_draft: Option<Uuid>,
    pub(crate) editing_post: Option<EditingPost>,
    pub(crate) completion_visibility: CompletionVisibility,
    pub(crate) inline_cycle: InlineCycleState,
    pub(crate) input_history: InputHistory,
    pub(crate) last_viewed_post: HashMap<Uuid, Uuid>,
    pub(crate) typing_users: HashMap<Uuid, Instant>,
    pub(crate) last_typing_sent: Option<Instant>,
    pub(crate) banner: Option<Banner>,
    pub(crate) thread: Option<Box<ThreadState>>,
    pub(crate) thread_request_id: u64,
    pub(crate) preview_request_id: u64,
    pub(crate) search_request_id: u64,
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
        let theme = Theme::resolve(preset, Theme::env_no_color());
        let graphics_protocol = GraphicsProtocol::detect(theme.monochrome);
        Self {
            composer: new_configured_composer(&theme),
            theme_preset: preset,
            theme,
            mouse_capture: MouseCapture::Enabled,
            graphics_protocol,
            spinner_frame: 0,
            screen,
            focus: FocusPane::Composer,
            overlay: Overlay::None,
            load_status,
            connection_state: ConnectionState::Disconnected,
            realtime_sync: RealtimeSyncState::Synced,
            should_quit: false,
            terminal_focused: true,
            notifications: NotificationConfig::default(),
            notify_caps: NotifyCapabilities::detect_from_env(|_| None),
            last_notify_at: HashMap::new(),
            last_window_title: None,
            workspace_generation: 1,
            workspace_switch_request_id: 0,
            servers: Vec::new(),
            active_server_idx: 0,
            me: None,
            my_custom_status: None,
            channels: Vec::new(),
            members: HashMap::new(),
            categories: Vec::new(),
            category_order: Vec::new(),
            unread_threads: Vec::new(),
            drafts: HashMap::new(),
            flagged_post_ids: HashSet::new(),
            bookmark_request_ids: HashMap::new(),
            custom_emojis: Vec::new(),
            users: HashMap::new(),
            statuses: HashMap::new(),
            channel_entries: Vec::new(),
            collapsed_sections: HashSet::new(),
            muted_visibility: MutedVisibility::Collapsed,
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
            has_limitation: false,
            layout: Cell::new(LayoutRegions::default()),
            pending_attachments: Vec::new(),
            protected_channel_draft: None,
            editing_post: None,
            completion_visibility: CompletionVisibility::Visible,
            inline_cycle: InlineCycleState::default(),
            input_history: InputHistory::default(),
            last_viewed_post: HashMap::new(),
            typing_users: HashMap::new(),
            last_typing_sent: None,
            banner: None,
            thread: None,
            thread_request_id: 0,
            preview_request_id: 0,
            search_request_id: 0,
            help_scroll: 0,
        }
    }

    /// Sets an error toast banner above the composer.
    pub(crate) fn set_error(&mut self, text: String) {
        self.banner = Some(Banner {
            kind: BannerKind::Error,
            text,
        });
    }

    /// Sets an informational toast banner above the composer.
    pub(crate) fn set_info(&mut self, text: String) {
        self.banner = Some(Banner {
            kind: BannerKind::Info,
            text,
        });
    }

    /// Clears any active toast banner.
    pub(crate) fn clear_banner(&mut self) {
        self.banner = None;
    }

    /// Hot-swaps the active UI theme and invalidates cached message & thread lines.
    pub(crate) fn apply_theme(&mut self, preset: ThemePreset) {
        self.theme_preset = preset;
        self.theme = Theme::resolve(preset, self.theme.monochrome);
        self.stream.bump_revision();
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.bump_revision();
        }
        self.sync_composer_placeholder();
        self.sync_thread_composer();
    }

    /// Returns `true` when the workspace or active channel messages are currently loading.
    #[must_use]
    pub(crate) const fn is_loading(&self) -> bool {
        matches!(
            self.load_status,
            LoadStatus::LoadingWorkspace | LoadStatus::LoadingMessages
        )
    }

    /// Returns `true` when the runtime loop should wake periodically for typing expiry or spinners.
    #[must_use]
    pub(crate) fn needs_tick(&self) -> bool {
        let preview_loading = matches!(
            &self.overlay,
            Overlay::MediaPreview(p) if matches!(p.content, MediaPreviewContent::Loading)
        );
        !self.typing_users.is_empty()
            || self.is_loading()
            || self.is_thread_loading()
            || self.is_search_loading()
            || preview_loading
    }

    /// Returns `(request_id, frame_idx, delay)` for the active animated media preview frame, if any.
    #[must_use]
    pub(crate) fn animated_preview_frame(&self) -> Option<(u64, usize, std::time::Duration)> {
        match &self.overlay {
            Overlay::MediaPreview(p) => p.animated_frame_delay(),
            _ => None,
        }
    }

    /// Seeds collapsed sidebar section IDs loaded from `config.toml`.
    pub(crate) fn seed_collapsed_sections(&mut self, sections: Vec<String>) {
        self.collapsed_sections = sections.into_iter().collect();
    }

    /// Allocates a new monotonic workspace generation ID to fence stale async tasks.
    pub(crate) const fn next_workspace_generation(&mut self) -> u64 {
        self.workspace_generation = self.workspace_generation.wrapping_add(1);
        self.workspace_switch_request_id = self.workspace_switch_request_id.wrapping_add(1);
        self.workspace_generation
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

    /// Allocates a new monotonic request ID for channel post loads.
    pub(crate) const fn next_posts_request_id(&mut self) -> u64 {
        self.posts_request_id = self.posts_request_id.wrapping_add(1);
        self.posts_request_id
    }

    /// Allocates a new monotonic request ID for upward pagination (`before`) loads.
    pub(crate) const fn next_older_posts_request_id(&mut self) -> u64 {
        self.older_posts_request_id = self.older_posts_request_id.wrapping_add(1);
        self.older_posts_request_id
    }

    /// Allocates a new monotonic request ID for downward pagination (`after`) loads.
    pub(crate) const fn next_newer_posts_request_id(&mut self) -> u64 {
        self.newer_posts_request_id = self.newer_posts_request_id.wrapping_add(1);
        self.newer_posts_request_id
    }

    /// Returns `true` while viewing a historical `around` window detached from the live tail.
    #[must_use]
    pub(crate) const fn is_detached_from_live_tail(&self) -> bool {
        !matches!(self.newer_pagination, PaginationState::Exhausted)
    }

    /// Returns the currently active workspace server, if loaded.
    #[must_use]
    pub(crate) fn active_server(&self) -> Option<&Server> {
        self.servers.get(self.active_server_idx)
    }
}
