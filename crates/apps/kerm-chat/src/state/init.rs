//! Constructors and default initialization for [`AppState`].

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
};

use kerm_chat_api::models::{
    channel::{Channel, ChannelType},
    server::Server,
    user::User,
};
use kerm_chat_core::{
    attachments::InlineImageCache,
    config::NotificationConfig,
    messages::{ComposerPriority, MediaCollapseState},
    sidebar::HiddenConversations,
    sync::InFlightTracker,
    typing::TypingTracker,
};
use kerm_chat_rt::ConnectionState;
use kerm_core::{AuthBackend, UpdateCheckFrequency};
use kerm_tui::{
    GraphicsProtocol, InlineCycleState, InputHistory, KeymapPreset, NotifyCapabilities, Theme,
    ThemePreset, ThemeRegistry,
};
use uuid::Uuid;

use super::{
    AppState, CompletionVisibility, DraftStore, DraftsViewState, FocusPane, LayoutRegions,
    LoadStatus, MainView, MentionSearchState, MessageStreamState, MouseCapture, MutedVisibility,
    OnboardingState, Overlay, PaginationState, RealtimeSyncState, ScheduledStore, Screen,
    ThreadsViewState, composer::new_configured_composer,
};
use crate::keymap::ChatKeymap;

impl AppState {
    /// Returns the single-cell spinner glyph respecting `reduced_motion`.
    #[must_use]
    pub(crate) const fn spinner_glyph(&self) -> &'static str {
        self.spinner().glyph()
    }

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
            composer_priority: ComposerPriority::default(),
            composer_preview: false,
            theme_registry: ThemeRegistry::builtin(),
            theme_name: preset.as_str().to_owned(),
            theme,
            theme_auto: true,
            detected_color_scheme: None,
            keymap_registry: kerm_tui::KeymapRegistry::built_in(),
            keymap_name: KeymapPreset::default().as_str().to_owned(),
            keymap: ChatKeymap::default(),
            mouse_capture: MouseCapture::Enabled,
            graphics_protocol: GraphicsProtocol::Halfblocks,
            osc8_hyperlinks: false,
            code_line_numbers: true,
            hyperlink_regions: RefCell::new(Vec::new()),
            reduced_motion: false,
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
            bookmark_requests: InFlightTracker::new(),
            pin_requests: InFlightTracker::new(),
            ack_requests: InFlightTracker::new(),
            custom_emojis: Vec::new(),
            active_conferences: Vec::new(),
            server_commands: Vec::new(),
            reminder_custom_date: true,
            sidebar_categories_limit: None,
            max_post_size: kerm_chat_core::DEFAULT_MAX_POST_SIZE,
            has_image_proxy: false,
            media_collapse: MediaCollapseState::default(),
            inline_images: InlineImageCache::default(),
            users: HashMap::new(),
            statuses: HashMap::new(),
            channel_entries: Vec::new(),
            ephemeral_collapsed_sections: HashSet::new(),
            sidebar_section_limits: HashMap::new(),
            muted_visibility: MutedVisibility::Collapsed,
            sidebar_unread_only: false,
            show_unread_section: false,
            hidden_conversations: HiddenConversations::default(),
            sidebar_rows: Vec::new(),
            selected_row: 0,
            sidebar_move: None,
            deferred_channels_refresh: false,
            active_channel_id: None,
            preview_channel: None,
            preview_return_channel_id: None,
            joining_channel_id: None,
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
            pinned_modal_request_id: 0,
            channel_info_request_id: 0,
            dm_search_request_id: 0,
            forward_post_request_id: 0,
            move_thread_request_id: 0,
            edit_history_request_id: 0,
            browse_channels_gen: 0,
            switcher_channels_gen: 0,
            auth_backend: AuthBackend::Auto,
            help_scroll: 0,
        }
    }

    /// Inserts or updates cached user profiles and invalidates rendered message lines if non-empty.
    pub(crate) fn insert_users(&mut self, users: impl IntoIterator<Item = User>) {
        let mut changed = false;
        for user in users {
            self.users.insert(user.id, user);
            changed = true;
        }
        if changed {
            self.invalidate_streams();
        }
    }

    /// Invalidates both main channel and open thread message stream render caches.
    pub(crate) fn invalidate_streams(&mut self) {
        self.stream.bump_revision();
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.bump_revision();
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
    pub(crate) fn channel_kind(&self, channel_id: Uuid) -> ChannelType {
        self.channel_or_preview(channel_id)
            .map_or(ChannelType::Public, |ch| ch.kind)
    }
}
