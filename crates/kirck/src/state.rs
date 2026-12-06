//! TEA application state container and core helpers for `kirck`.

mod lookup;
mod posts;
mod sidebar;
mod types;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    time::Instant,
};

use kchat_api::models::{
    channel::{Channel, ChannelCategory, ChannelMember},
    post::Post,
    server::Server,
    user::{CurrentUser, PresenceState, User},
};
use kchat_realtime::ConnectionState;
use ratatui::style::{Modifier, Style};
use ratatui_textarea::TextArea;
use rust_i18n::t;
use uuid::Uuid;

pub(crate) use self::{
    sidebar::dm_peer_id,
    types::{
        Banner, BannerKind, ChannelEntry, FocusPane, LayoutRegions, LoadStatus, LoadedPostPage,
        MAX_CHANNEL_POSTS_BUFFER, MessageRenderCache, OnboardingState, Overlay, POSTS_PAGE_SIZE,
        PaginationState, QuickSwitcherState, Screen, SidebarRow,
    },
};
use crate::{
    history::InputHistory,
    theme::{Theme, ThemePreset},
};

/// Complete mutable TUI state owned by the single UI event loop.
#[derive(Debug)]
pub(crate) struct AppState {
    pub(crate) theme_preset: ThemePreset,
    pub(crate) theme: Theme,
    pub(crate) screen: Screen,
    pub(crate) focus: FocusPane,
    pub(crate) overlay: Overlay,
    pub(crate) load_status: LoadStatus,
    pub(crate) connection_state: ConnectionState,
    pub(crate) resync_on_reconnect: bool,
    pub(crate) should_quit: bool,
    pub(crate) servers: Vec<Server>,
    pub(crate) active_server_idx: usize,
    pub(crate) me: Option<CurrentUser>,
    pub(crate) channels: Vec<Channel>,
    pub(crate) members: HashMap<Uuid, ChannelMember>,
    pub(crate) categories: Vec<ChannelCategory>,
    pub(crate) users: HashMap<Uuid, User>,
    pub(crate) statuses: HashMap<Uuid, PresenceState>,
    pub(crate) sidebar_rows: Vec<SidebarRow>,
    pub(crate) selected_row: usize,
    pub(crate) active_channel_id: Option<Uuid>,
    pub(crate) posts: Vec<Post>,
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
    pub(crate) input_history: InputHistory,
    pub(crate) last_viewed_post: HashMap<Uuid, Uuid>,
    pub(crate) typing_users: HashMap<Uuid, Instant>,
    pub(crate) last_typing_sent: Option<Instant>,
    pub(crate) banner: Option<Banner>,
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

    fn with_screen(preset: ThemePreset, screen: Screen, load_status: LoadStatus) -> Self {
        let theme = Theme::from_preset(preset);
        let mut composer = TextArea::default();
        configure_composer(&mut composer, &theme, None, true);
        Self {
            theme_preset: preset,
            theme,
            screen,
            focus: FocusPane::Composer,
            overlay: Overlay::None,
            load_status,
            connection_state: ConnectionState::Disconnected,
            resync_on_reconnect: false,
            should_quit: false,
            servers: Vec::new(),
            active_server_idx: 0,
            me: None,
            channels: Vec::new(),
            members: HashMap::new(),
            categories: Vec::new(),
            users: HashMap::new(),
            statuses: HashMap::new(),
            sidebar_rows: Vec::new(),
            selected_row: 0,
            active_channel_id: None,
            posts: Vec::new(),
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
            composer,
            input_history: InputHistory::default(),
            last_viewed_post: HashMap::new(),
            typing_users: HashMap::new(),
            last_typing_sent: None,
            banner: None,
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

    /// Hot-swaps the active UI theme and invalidates cached message lines.
    pub(crate) fn apply_theme(&mut self, preset: ThemePreset) {
        self.theme_preset = preset;
        self.theme = Theme::from_preset(preset);
        self.posts_revision = self.posts_revision.wrapping_add(1);
        self.sync_composer_placeholder();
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
        self.input_history.reset_navigation();
    }

    /// Replaces the composer content with `text` while preserving active history navigation.
    pub(crate) fn replace_composer_text(&mut self, text: &str) {
        let target = self.active_channel().map(ChannelEntry::display_target);
        let mut fresh = TextArea::default();
        configure_composer(
            &mut fresh,
            &self.theme,
            target.as_deref(),
            self.focus == FocusPane::Composer && self.overlay == Overlay::None,
        );
        fresh.insert_str(text);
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
        set_composer_cursor(&mut self.composer, focused);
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

    /// Cycles focus forward across Composer → Sidebar → Messages.
    pub(crate) const fn cycle_focus(&mut self) {
        self.focus = match self.focus {
            FocusPane::Composer => FocusPane::Sidebar,
            FocusPane::Sidebar => FocusPane::Messages,
            FocusPane::Messages => FocusPane::Composer,
        };
    }

    /// Cycles focus backward across Composer → Messages → Sidebar.
    pub(crate) const fn cycle_focus_reverse(&mut self) {
        self.focus = match self.focus {
            FocusPane::Composer => FocusPane::Messages,
            FocusPane::Messages => FocusPane::Sidebar,
            FocusPane::Sidebar => FocusPane::Composer,
        };
    }
}

fn configure_composer(
    composer: &mut TextArea<'static>,
    theme: &Theme,
    channel_label: Option<&str>,
    focused: bool,
) {
    let placeholder = channel_label.map_or_else(
        || t!("composer.placeholder_empty").into_owned(),
        |channel| t!("composer.placeholder", channel = channel).into_owned(),
    );
    composer.set_placeholder_text(placeholder);
    composer.set_placeholder_style(Style::default().fg(theme.text_muted));
    composer.set_cursor_line_style(Style::default());
    composer.set_style(Style::default().fg(theme.text));
    set_composer_cursor(composer, focused);
}

fn set_composer_cursor(composer: &mut TextArea<'static>, focused: bool) {
    let style = if focused {
        Style::default().add_modifier(Modifier::REVERSED)
    } else {
        Style::default()
    };
    composer.set_cursor_style(style);
}
