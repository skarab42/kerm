//! TEA application state container and core helpers for `kerm-chat`.

mod lookup;
mod posts;
mod sidebar;
mod stream;
mod thread;
mod types;

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    time::Instant,
};

use kerm_chat_api::models::{
    channel::{Channel, ChannelCategory, ChannelMember},
    emoji::CustomEmoji,
    post::Post,
    server::Server,
    thread::ThreadSummary,
    user::{CurrentUser, CustomStatus, PresenceState, User},
};
use kerm_chat_rt::ConnectionState;
use kerm_tui::{Theme, ThemePreset};
use ratatui::style::Style;
use ratatui_textarea::TextArea;
use rust_i18n::t;
use uuid::Uuid;

pub(crate) use self::{
    sidebar::dm_peer_id,
    thread::{LoadedThreadPage, ThreadState},
    types::{
        Banner, BannerKind, ChannelEntry, CompletionVisibility, DeleteConfirmState, EditingPost,
        FocusPane, LayoutRegions, LoadStatus, LoadedPostPage, MAX_CHANNEL_POSTS_BUFFER,
        MediaPreviewContent, MediaPreviewState, MessageRenderCache, OnboardingState, Overlay,
        POSTS_PAGE_SIZE, PaginationState, PostSpan, PreviewSource, QuickSwitcherState,
        ReactionPickerState, Screen, SidebarHeader, SidebarRow, StatusPickerState,
        ThemePickerState, WorkspacePickerState,
    },
};
use crate::{
    attachments::{GraphicsProtocol, PendingAttachment},
    history::InputHistory,
};

/// Complete mutable TUI state owned by the single UI event loop.
#[derive(Debug)]
pub(crate) struct AppState {
    pub(crate) theme_preset: ThemePreset,
    pub(crate) theme: Theme,
    pub(crate) graphics_protocol: GraphicsProtocol,
    pub(crate) spinner_frame: usize,
    pub(crate) screen: Screen,
    pub(crate) focus: FocusPane,
    pub(crate) overlay: Overlay,
    pub(crate) load_status: LoadStatus,
    pub(crate) connection_state: ConnectionState,
    pub(crate) resync_on_reconnect: bool,
    pub(crate) should_quit: bool,
    pub(crate) workspace_generation: u64,
    pub(crate) servers: Vec<Server>,
    pub(crate) active_server_idx: usize,
    pub(crate) me: Option<CurrentUser>,
    pub(crate) my_custom_status: Option<CustomStatus>,
    pub(crate) channels: Vec<Channel>,
    pub(crate) members: HashMap<Uuid, ChannelMember>,
    pub(crate) categories: Vec<ChannelCategory>,
    pub(crate) unread_threads: Vec<ThreadSummary>,
    pub(crate) custom_emojis: Vec<CustomEmoji>,
    pub(crate) users: HashMap<Uuid, User>,
    pub(crate) statuses: HashMap<Uuid, PresenceState>,
    pub(crate) channel_entries: Vec<ChannelEntry>,
    pub(crate) collapsed_sections: HashSet<String>,
    pub(crate) sidebar_rows: Vec<SidebarRow>,
    pub(crate) selected_row: usize,
    pub(crate) active_channel_id: Option<Uuid>,
    pub(crate) posts: Vec<Post>,
    pub(crate) selected_post_id: Option<Uuid>,
    pub(crate) posts_revision: u64,
    pub(crate) posts_request_id: u64,
    pub(crate) older_posts_request_id: u64,
    pub(crate) oldest_post_id: Option<Uuid>,
    pub(crate) pagination: PaginationState,
    pub(crate) has_limitation: bool,
    pub(crate) scroll_from_bottom: u16,
    pub(crate) last_max_scroll: Cell<u16>,
    pub(crate) layout: Cell<LayoutRegions>,
    pub(crate) render_cache: RefCell<MessageRenderCache>,
    pub(crate) composer: TextArea<'static>,
    pub(crate) pending_attachments: Vec<PendingAttachment>,
    pub(crate) editing_post: Option<EditingPost>,
    pub(crate) completion_visibility: CompletionVisibility,
    pub(crate) input_history: InputHistory,
    pub(crate) last_viewed_post: HashMap<Uuid, Uuid>,
    pub(crate) typing_users: HashMap<Uuid, Instant>,
    pub(crate) last_typing_sent: Option<Instant>,
    pub(crate) banner: Option<Banner>,
    pub(crate) thread: Option<Box<ThreadState>>,
    pub(crate) thread_request_id: u64,
    pub(crate) preview_request_id: u64,
    pub(crate) help_scroll: u16,
}

impl AppState {
    /// Creates an initial loading state for the chat screen with the chosen [`ThemePreset`].
    #[must_use]
    pub(crate) fn new(preset: ThemePreset) -> Self {
        Self::with_screen(preset, Screen::Chat, LoadStatus::LoadingWorkspace)
    }

    /// Creates an initial state opening directly on the Charm onboarding screen.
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
            graphics_protocol,
            spinner_frame: 0,
            screen,
            focus: FocusPane::Composer,
            overlay: Overlay::None,
            load_status,
            connection_state: ConnectionState::Disconnected,
            resync_on_reconnect: false,
            should_quit: false,
            workspace_generation: 1,
            servers: Vec::new(),
            active_server_idx: 0,
            me: None,
            my_custom_status: None,
            channels: Vec::new(),
            members: HashMap::new(),
            categories: Vec::new(),
            unread_threads: Vec::new(),
            custom_emojis: Vec::new(),
            users: HashMap::new(),
            statuses: HashMap::new(),
            channel_entries: Vec::new(),
            collapsed_sections: HashSet::new(),
            sidebar_rows: Vec::new(),
            selected_row: 0,
            active_channel_id: None,
            posts: Vec::new(),
            selected_post_id: None,
            posts_revision: 1,
            posts_request_id: 0,
            older_posts_request_id: 0,
            oldest_post_id: None,
            pagination: PaginationState::Exhausted,
            has_limitation: false,
            scroll_from_bottom: 0,
            last_max_scroll: Cell::new(0),
            layout: Cell::new(LayoutRegions::default()),
            render_cache: RefCell::new(MessageRenderCache::default()),
            pending_attachments: Vec::new(),
            editing_post: None,
            completion_visibility: CompletionVisibility::Visible,
            input_history: InputHistory::default(),
            last_viewed_post: HashMap::new(),
            typing_users: HashMap::new(),
            last_typing_sent: None,
            banner: None,
            thread: None,
            thread_request_id: 0,
            preview_request_id: 0,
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
        self.posts_revision = self.posts_revision.wrapping_add(1);
        if let Some(thread) = self.thread.as_deref_mut() {
            thread.stream.posts_revision = thread.stream.posts_revision.wrapping_add(1);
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

    /// Returns `true` when the runtime loop should wake periodically for typing expiry, spinners,
    /// or animated GIF playback.
    #[must_use]
    pub(crate) fn needs_tick(&self) -> bool {
        let preview_animating = matches!(
            &self.overlay,
            Overlay::MediaPreview(p)
                if matches!(p.content, MediaPreviewContent::Loading)
                    || matches!(&p.content, MediaPreviewContent::Image { frames, .. } if frames.len() > 1)
        );
        !self.typing_users.is_empty()
            || self.is_loading()
            || self.is_thread_loading()
            || preview_animating
    }

    /// Allocates a new monotonic request ID for media preview loads.
    pub(crate) const fn next_preview_request_id(&mut self) -> u64 {
        self.preview_request_id = self.preview_request_id.wrapping_add(1);
        self.preview_request_id
    }

    /// Seeds session history with persisted slash commands loaded from disk.
    pub(crate) fn seed_command_history(&mut self, entries: Vec<String>) {
        self.input_history = InputHistory::from_entries(entries);
    }

    /// Seeds collapsed sidebar section IDs loaded from `config.toml`.
    pub(crate) fn seed_collapsed_sections(&mut self, sections: Vec<String>) {
        self.collapsed_sections = sections.into_iter().collect();
    }

    /// Resets the composer buffer while preserving theme styling and channel placeholder.
    pub(crate) fn clear_composer(&mut self) {
        let target = self.active_channel().map(ChannelEntry::display_target);
        let mut fresh = TextArea::default();
        configure_composer(
            &mut fresh,
            &self.theme,
            target.as_deref(),
            self.focus == FocusPane::Composer && self.overlay == Overlay::None,
        );
        self.composer = fresh;
        self.completion_visibility = CompletionVisibility::Visible;
        self.input_history.reset_navigation();
    }

    /// Replaces the composer content with `text` while preserving active history navigation.
    pub(crate) fn replace_composer_text(&mut self, text: &str) {
        self.replace_composer_text_with_cursor(text, false);
    }

    /// Replaces the composer content with `text` and places the cursor at the top row (used when
    /// stepping backward into multi-line history entries so consecutive `Up` presses keep navigating).
    pub(crate) fn replace_composer_text_at_start(&mut self, text: &str) {
        self.replace_composer_text_with_cursor(text, true);
    }

    fn replace_composer_text_with_cursor(&mut self, text: &str, cursor_at_start: bool) {
        let target = self.active_channel().map(ChannelEntry::display_target);
        let mut fresh = TextArea::default();
        configure_composer(
            &mut fresh,
            &self.theme,
            target.as_deref(),
            self.focus == FocusPane::Composer && self.overlay == Overlay::None,
        );
        fresh.insert_str(text);
        if cursor_at_start {
            fresh.move_cursor(ratatui_textarea::CursorMove::Top);
            fresh.move_cursor(ratatui_textarea::CursorMove::End);
        }
        self.composer = fresh;
    }

    /// Refreshes the composer placeholder and focus cursor style.
    pub(crate) fn sync_composer_placeholder(&mut self) {
        let target = self.active_channel().map(ChannelEntry::display_target);
        let focused = self.focus == FocusPane::Composer && self.overlay == Overlay::None;
        configure_composer(&mut self.composer, &self.theme, target.as_deref(), focused);
    }

    /// Updates the composer's cursor visibility to reflect whether the composer is focused.
    pub(crate) fn sync_composer_focus(&mut self) {
        let focused = self.focus == FocusPane::Composer && self.overlay == Overlay::None;
        set_composer_cursor(&mut self.composer, &self.theme, focused);
        let thread_focused =
            self.focus == FocusPane::ThreadComposer && self.overlay == Overlay::None;
        let theme = &self.theme;
        if let Some(thread) = self.thread.as_deref_mut() {
            set_composer_cursor(&mut thread.composer, theme, thread_focused);
        }
    }

    /// Allocates a new monotonic workspace generation ID to fence stale async tasks.
    pub(crate) const fn next_workspace_generation(&mut self) -> u64 {
        self.workspace_generation = self.workspace_generation.wrapping_add(1);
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
            self.posts_revision = self.posts_revision.wrapping_add(1);
            if let Some(thread) = self.thread.as_deref_mut() {
                thread.stream.posts_revision = thread.stream.posts_revision.wrapping_add(1);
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

    /// Returns the currently active workspace server, if loaded.
    #[must_use]
    pub(crate) fn active_server(&self) -> Option<&Server> {
        self.servers.get(self.active_server_idx)
    }

    /// Returns `true` when an open thread replaces the main chat column on narrow terminals.
    #[must_use]
    pub(crate) const fn is_narrow_thread_only(&self) -> bool {
        self.thread.is_some() && self.layout.get().narrow_thread_only
    }

    /// Cycles focus forward across visible panes (skipping hidden chat panes in narrow thread view).
    pub(crate) const fn cycle_focus(&mut self) {
        if self.is_narrow_thread_only() {
            self.focus = match self.focus {
                FocusPane::Sidebar => FocusPane::ThreadMessages,
                FocusPane::ThreadMessages => FocusPane::ThreadComposer,
                FocusPane::Composer | FocusPane::Messages | FocusPane::ThreadComposer => {
                    FocusPane::Sidebar
                }
            };
            return;
        }
        let has_thread = self.thread.is_some();
        self.focus = match self.focus {
            FocusPane::Composer => FocusPane::Sidebar,
            FocusPane::Sidebar => FocusPane::Messages,
            FocusPane::Messages if has_thread => FocusPane::ThreadMessages,
            FocusPane::ThreadMessages if has_thread => FocusPane::ThreadComposer,
            FocusPane::Messages | FocusPane::ThreadMessages | FocusPane::ThreadComposer => {
                FocusPane::Composer
            }
        };
    }

    /// Cycles focus backward across visible panes (skipping hidden chat panes in narrow thread view).
    pub(crate) const fn cycle_focus_reverse(&mut self) {
        if self.is_narrow_thread_only() {
            self.focus = match self.focus {
                FocusPane::Sidebar => FocusPane::ThreadComposer,
                FocusPane::ThreadComposer => FocusPane::ThreadMessages,
                FocusPane::Composer | FocusPane::Messages | FocusPane::ThreadMessages => {
                    FocusPane::Sidebar
                }
            };
            return;
        }
        let has_thread = self.thread.is_some();
        self.focus = match self.focus {
            FocusPane::Composer if has_thread => FocusPane::ThreadComposer,
            FocusPane::ThreadComposer if has_thread => FocusPane::ThreadMessages,
            FocusPane::Composer | FocusPane::ThreadComposer | FocusPane::ThreadMessages => {
                FocusPane::Messages
            }
            FocusPane::Messages => FocusPane::Sidebar,
            FocusPane::Sidebar => FocusPane::Composer,
        };
    }
}

fn new_configured_composer(theme: &Theme) -> TextArea<'static> {
    let mut composer = TextArea::default();
    configure_composer(&mut composer, theme, None, true);
    composer
}

fn configure_composer(
    composer: &mut TextArea<'static>,
    theme: &Theme,
    channel_label: Option<&str>,
    focused: bool,
) {
    let placeholder = channel_label.map_or_else(
        || t!("composer.placeholder_empty").into_owned(),
        |channel| {
            let safe = crate::format::sanitize_terminal_text(channel);
            t!("composer.placeholder", channel = safe.as_str()).into_owned()
        },
    );
    composer.set_placeholder_text(placeholder);
    composer.set_placeholder_style(Style::default().fg(theme.text_muted));
    composer.set_cursor_line_style(Style::default());
    composer.set_style(Style::default().fg(theme.text));
    set_composer_cursor(composer, theme, focused);
}

pub(super) fn set_composer_cursor(composer: &mut TextArea<'static>, theme: &Theme, focused: bool) {
    let style = if focused {
        theme.pill_style()
    } else {
        Style::default()
    };
    composer.set_cursor_style(style);
}
