//! TEA application state for `kirck`.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    fmt,
    time::{Duration, Instant},
};

use kchat_api::models::{
    channel::{
        Channel, ChannelCategory, ChannelMember, ChannelType, ChannelUnreadSummary,
        compute_channel_unread,
    },
    post::{Post, PostList},
    server::Server,
    user::{CurrentUser, PresenceState, User},
};
use kchat_realtime::ConnectionState;
use ratatui::{
    style::{Modifier, Style},
    text::Line,
};
use ratatui_textarea::TextArea;
use rust_i18n::t;
use uuid::Uuid;

use crate::theme::Theme;

/// Currently focused UI pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusPane {
    Composer,
    Sidebar,
    Messages,
}

/// Pre-resolved sidebar channel row.
#[derive(Debug, Clone)]
pub(crate) struct ChannelEntry {
    pub(crate) channel: Channel,
    pub(crate) unread: ChannelUnreadSummary,
    pub(crate) label: String,
    pub(crate) peer_status: Option<PresenceState>,
}

/// Single visual row in the left sidebar.
#[derive(Debug, Clone)]
pub(crate) enum SidebarRow {
    Header(String),
    Channel(Box<ChannelEntry>),
}

/// Asynchronous loading phase of the TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadStatus {
    LoadingWorkspace,
    LoadingMessages,
    Ready,
}

/// Active screen in the TUI.
#[derive(Debug, Clone)]
pub(crate) enum Screen {
    Onboarding(Box<OnboardingState>),
    Chat,
}

/// Interactive onboarding state when no valid token is configured yet.
#[derive(Clone)]
pub(crate) struct OnboardingState {
    pub(crate) token_input: String,
    pub(crate) save_token: bool,
    pub(crate) verifying: bool,
    pub(crate) error: Option<String>,
    pub(crate) env_path_display: String,
}

impl fmt::Debug for OnboardingState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OnboardingState")
            .field("token_input", &"[REDACTED]")
            .field("save_token", &self.save_token)
            .field("verifying", &self.verifying)
            .field("error", &self.error)
            .field("env_path_display", &self.env_path_display)
            .finish()
    }
}

/// Loaded channel post page bundled for [`AppState::apply_post_list`].
#[derive(Debug)]
pub(crate) struct LoadedPostPage {
    pub(crate) channel_id: Uuid,
    pub(crate) request_id: u64,
    pub(crate) posts: PostList,
    pub(crate) users: Vec<User>,
    pub(crate) reset_scroll: bool,
}

/// Cached rendered message stream lines keyed by `(posts_revision, width)`.
#[derive(Debug, Default)]
pub(crate) struct MessageRenderCache {
    pub(crate) revision: u64,
    pub(crate) width: u16,
    pub(crate) lines: Vec<Line<'static>>,
}

impl OnboardingState {
    /// Creates an initial onboarding screen displaying the target `.env` path.
    #[must_use]
    pub(crate) const fn new(env_path_display: String, initial_error: Option<String>) -> Self {
        Self {
            token_input: String::new(),
            save_token: true,
            verifying: false,
            error: initial_error,
            env_path_display,
        }
    }
}

/// Duration before a received `client-user_typing` indicator expires automatically.
const TYPING_INDICATOR_TTL: Duration = Duration::from_secs(5);

/// Minimum interval between outgoing `client-user_typing` broadcasts.
const TYPING_SEND_THROTTLE: Duration = Duration::from_secs(4);

/// Complete mutable TUI state owned by the single UI event loop.
#[derive(Debug)]
pub(crate) struct AppState {
    pub(crate) theme: Theme,
    pub(crate) screen: Screen,
    pub(crate) focus: FocusPane,
    pub(crate) load_status: LoadStatus,
    pub(crate) connection_state: ConnectionState,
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
    pub(crate) has_limitation: bool,
    pub(crate) scroll_from_bottom: u16,
    pub(crate) last_max_scroll: Cell<u16>,
    pub(crate) render_cache: RefCell<MessageRenderCache>,
    pub(crate) composer: TextArea<'static>,
    pub(crate) last_viewed_post: HashMap<Uuid, Uuid>,
    pub(crate) typing_users: HashMap<Uuid, Instant>,
    pub(crate) last_typing_sent: Option<Instant>,
    pub(crate) error_banner: Option<String>,
}

impl AppState {
    /// Creates an initial loading state for the chat screen with the chosen [`Theme`].
    #[must_use]
    pub(crate) fn new(theme: Theme) -> Self {
        Self::with_screen(theme, Screen::Chat, LoadStatus::LoadingWorkspace)
    }

    /// Creates an initial state opening directly on the Charm onboarding screen.
    #[must_use]
    pub(crate) fn onboarding(
        theme: Theme,
        env_path_display: String,
        initial_error: Option<String>,
    ) -> Self {
        Self::with_screen(
            theme,
            Screen::Onboarding(Box::new(OnboardingState::new(
                env_path_display,
                initial_error,
            ))),
            LoadStatus::Ready,
        )
    }

    fn with_screen(theme: Theme, screen: Screen, load_status: LoadStatus) -> Self {
        let mut composer = TextArea::default();
        configure_composer(&mut composer, &theme, None, true);
        Self {
            theme,
            screen,
            focus: FocusPane::Composer,
            load_status,
            connection_state: ConnectionState::Disconnected,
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
            has_limitation: false,
            scroll_from_bottom: 0,
            last_max_scroll: Cell::new(0),
            render_cache: RefCell::new(MessageRenderCache::default()),
            composer,
            last_viewed_post: HashMap::new(),
            typing_users: HashMap::new(),
            last_typing_sent: None,
            error_banner: None,
        }
    }

    /// Resets the composer buffer while preserving theme styling and channel placeholder.
    pub(crate) fn clear_composer(&mut self) {
        let label = self.active_channel().map(|entry| entry.label.clone());
        let mut fresh = TextArea::default();
        configure_composer(
            &mut fresh,
            &self.theme,
            label.as_deref(),
            self.focus == FocusPane::Composer,
        );
        self.composer = fresh;
    }

    /// Refreshes the composer placeholder and focus cursor style.
    pub(crate) fn sync_composer_placeholder(&mut self) {
        let label = self.active_channel().map(|entry| entry.label.clone());
        configure_composer(
            &mut self.composer,
            &self.theme,
            label.as_deref(),
            self.focus == FocusPane::Composer,
        );
    }

    /// Updates the composer's cursor visibility to reflect whether the composer is focused.
    pub(crate) fn sync_composer_focus(&mut self) {
        set_composer_cursor(&mut self.composer, self.focus == FocusPane::Composer);
    }

    /// Allocates a new monotonic request ID for channel post loads.
    pub(crate) const fn next_posts_request_id(&mut self) -> u64 {
        self.posts_request_id = self.posts_request_id.wrapping_add(1);
        self.posts_request_id
    }

    /// Returns the currently active workspace server, if loaded.
    #[must_use]
    pub(crate) fn active_server(&self) -> Option<&Server> {
        self.servers.get(self.active_server_idx)
    }

    /// Returns the currently active channel entry, if one is open.
    #[must_use]
    pub(crate) fn active_channel(&self) -> Option<&ChannelEntry> {
        let id = self.active_channel_id?;
        self.sidebar_rows.iter().find_map(|row| match row {
            SidebarRow::Channel(entry) if entry.channel.id == id => Some(entry.as_ref()),
            SidebarRow::Header(_) | SidebarRow::Channel(_) => None,
        })
    }

    /// Returns the channel UUID currently highlighted in the sidebar.
    #[must_use]
    pub(crate) fn selected_channel_id(&self) -> Option<Uuid> {
        match self.sidebar_rows.get(self.selected_row) {
            Some(SidebarRow::Channel(entry)) => Some(entry.channel.id),
            _ => None,
        }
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

    /// Moves sidebar highlight to the next/previous selectable channel row.
    pub(crate) fn move_sidebar(&mut self, delta: isize) {
        let indices: Vec<usize> = self
            .sidebar_rows
            .iter()
            .enumerate()
            .filter_map(|(idx, row)| matches!(row, SidebarRow::Channel(_)).then_some(idx))
            .collect();

        if indices.is_empty() {
            return;
        }

        let current_pos = indices
            .iter()
            .position(|&idx| idx == self.selected_row)
            .unwrap_or(0);
        let len = indices.len().cast_signed();
        let next_pos = (current_pos.cast_signed() + delta).rem_euclid(len);
        if let Ok(pos) = usize::try_from(next_pos) {
            self.selected_row = indices[pos];
        }
    }

    /// Replaces the active channel's posts with a newly fetched [`PostList`] if not stale.
    pub(crate) fn apply_post_list(&mut self, page: LoadedPostPage) {
        for user in page.users {
            self.users.insert(user.id, user);
        }
        if self.active_channel_id != Some(page.channel_id)
            || page.request_id != self.posts_request_id
        {
            return;
        }

        let mut ordered: Vec<Post> = page
            .posts
            .order
            .iter()
            .rev()
            .filter_map(|id| page.posts.posts.get(id).cloned())
            .filter(|post| !post.is_thread_reply())
            .collect();
        ordered.sort_by_key(|post| post.create_at);

        self.posts = ordered;
        self.posts_revision = self.posts_revision.wrapping_add(1);
        self.has_limitation = page.posts.has_limitation;
        if page.reset_scroll {
            self.scroll_from_bottom = 0;
        }
        self.load_status = LoadStatus::Ready;
    }

    /// Inserts or updates a single post in the active channel stream (used after sending).
    pub(crate) fn upsert_post(&mut self, post: Post) {
        if self.active_channel_id != Some(post.channel_id) || post.is_thread_reply() {
            return;
        }
        if let Some(existing) = self.posts.iter_mut().find(|p| p.id == post.id) {
            *existing = post;
        } else {
            self.posts.push(post);
            self.posts.sort_by_key(|p| p.create_at);
        }
        self.posts_revision = self.posts_revision.wrapping_add(1);
        self.posts_request_id = self.posts_request_id.wrapping_add(1);
    }

    /// Returns `Some((channel_id, latest_post_id))` if a deduplicated `view_channel` read receipt
    /// should be sent (active channel scrolled to bottom and latest post not yet acknowledged).
    pub(crate) fn take_pending_read_receipt(&mut self) -> Option<(Uuid, Uuid)> {
        if self.scroll_from_bottom != 0 {
            return None;
        }
        let channel_id = self.active_channel_id?;
        let latest_id = self.posts.last()?.id;
        if self.last_viewed_post.get(&channel_id) == Some(&latest_id) {
            return None;
        }
        self.last_viewed_post.insert(channel_id, latest_id);
        Some((channel_id, latest_id))
    }

    /// Rolls back an optimistic read-receipt entry when `view_channel` fails.
    pub(crate) fn rollback_read_receipt(&mut self, channel_id: Uuid, post_id: Uuid) {
        if self.last_viewed_post.get(&channel_id) == Some(&post_id) {
            self.last_viewed_post.remove(&channel_id);
        }
    }

    /// Records that `user_id` is currently typing in the active channel.
    pub(crate) fn record_typing(&mut self, channel_id: Uuid, user_id: Uuid) {
        if self.active_channel_id != Some(channel_id) {
            return;
        }
        if self.me.as_ref().is_some_and(|me| me.id == user_id) {
            return;
        }
        self.typing_users.insert(user_id, Instant::now());
    }

    /// Removes expired typing indicators older than [`TYPING_INDICATOR_TTL`].
    pub(crate) fn prune_expired_typing(&mut self) {
        let now = Instant::now();
        self.typing_users
            .retain(|_, seen_at| now.saturating_duration_since(*seen_at) < TYPING_INDICATOR_TTL);
    }

    /// Returns `true` if enough time has passed to broadcast another `client-user_typing` event.
    pub(crate) fn should_emit_local_typing(&mut self) -> bool {
        let now = Instant::now();
        let ready = self
            .last_typing_sent
            .is_none_or(|prev| now.saturating_duration_since(prev) >= TYPING_SEND_THROTTLE);
        if ready {
            self.last_typing_sent = Some(now);
        }
        ready
    }

    /// Returns a formatted localized typing status string if anyone is typing in the active channel.
    #[must_use]
    pub(crate) fn typing_banner(&self) -> Option<String> {
        let now = Instant::now();
        let mut names: Vec<String> = self
            .typing_users
            .iter()
            .filter(|(_, seen_at)| now.saturating_duration_since(**seen_at) < TYPING_INDICATOR_TTL)
            .map(|(uid, _)| {
                self.users.get(uid).map_or_else(
                    || t!("messages.unknown_author").into_owned(),
                    |user| user.display_label().to_owned(),
                )
            })
            .collect();
        names.sort();
        names.dedup();

        match names.as_slice() {
            [] => None,
            [one] => Some(t!("typing.single", name = one.as_str()).into_owned()),
            [first, second] => Some(
                t!(
                    "typing.pair",
                    first = first.as_str(),
                    second = second.as_str()
                )
                .into_owned(),
            ),
            many => Some(t!("typing.many", count = many.len()).into_owned()),
        }
    }

    /// Rebuilds the grouped sidebar rows (Favorites, Channels, Direct Messages)
    /// while preserving the highlighted channel by UUID.
    pub(crate) fn rebuild_sidebar(&mut self) {
        let prev_selected = self.selected_channel_id();
        let fav_ids = self.favorite_channel_ids();
        let mut favorites = Vec::new();
        let mut channels = Vec::new();
        let mut dms = Vec::new();

        for channel in &self.channels {
            let entry = self.build_channel_entry(channel);
            if fav_ids.contains(&channel.id) {
                favorites.push(entry);
            } else if matches!(channel.kind, ChannelType::Direct | ChannelType::Group) {
                dms.push(entry);
            } else {
                channels.push(entry);
            }
        }

        favorites.sort_by_key(|entry| entry.label.to_lowercase());
        channels.sort_by_key(|entry| entry.label.to_lowercase());
        dms.sort_by_key(|entry| std::cmp::Reverse(entry.channel.last_post_at));

        let mut rows = Vec::new();
        push_section(&mut rows, &t!("sidebar.favorites"), favorites);
        push_section(&mut rows, &t!("sidebar.channels"), channels);
        push_section(&mut rows, &t!("sidebar.direct_messages"), dms);

        self.sidebar_rows = rows;
        self.restore_selection(prev_selected);
    }

    fn favorite_channel_ids(&self) -> HashSet<Uuid> {
        self.categories
            .iter()
            .filter(|cat| cat.kind == "favorites")
            .flat_map(|cat| cat.channel_ids.iter().copied())
            .collect()
    }

    fn build_channel_entry(&self, channel: &Channel) -> ChannelEntry {
        let unread = self
            .members
            .get(&channel.id)
            .map_or_else(ChannelUnreadSummary::default, |member| {
                compute_channel_unread(channel, member)
            });

        let (label, peer_status) = self.resolve_channel_label(channel);
        ChannelEntry {
            channel: channel.clone(),
            unread,
            label,
            peer_status,
        }
    }

    fn resolve_channel_label(&self, channel: &Channel) -> (String, Option<PresenceState>) {
        if channel.kind == ChannelType::Direct
            && let Some(peer_id) = dm_peer_id(&channel.name, self.me.as_ref().map(|m| m.id))
        {
            let name = self
                .users
                .get(&peer_id)
                .map_or_else(|| channel.name.clone(), |u| u.display_label().to_owned());
            let status = self.statuses.get(&peer_id).cloned();
            return (name, status);
        }

        let label = if channel.display_name.trim().is_empty() {
            channel.name.clone()
        } else {
            channel.display_name.clone()
        };
        (label, None)
    }

    fn restore_selection(&mut self, prev_selected: Option<Uuid>) {
        if let Some(target) = prev_selected.or(self.active_channel_id)
            && let Some(pos) = self.sidebar_rows.iter().position(
                |row| matches!(row, SidebarRow::Channel(entry) if entry.channel.id == target),
            )
        {
            self.selected_row = pos;
            return;
        }
        if let Some(first) = self
            .sidebar_rows
            .iter()
            .position(|row| matches!(row, SidebarRow::Channel(_)))
        {
            self.selected_row = first;
        }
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

fn push_section(rows: &mut Vec<SidebarRow>, title: &str, items: Vec<ChannelEntry>) {
    if items.is_empty() {
        return;
    }
    rows.push(SidebarRow::Header(title.to_owned()));
    rows.extend(
        items
            .into_iter()
            .map(|entry| SidebarRow::Channel(Box::new(entry))),
    );
}

/// Extracts the other user's UUID from a kChat DM channel slug (`<uuid_a>__<uuid_b>`).
#[must_use]
pub(crate) fn dm_peer_id(channel_name: &str, me_id: Option<Uuid>) -> Option<Uuid> {
    let (left, right) = channel_name.split_once("__")?;
    let a = Uuid::parse_str(left).ok()?;
    let b = Uuid::parse_str(right).ok()?;
    match me_id {
        Some(me) if a == me => Some(b),
        Some(me) if b == me => Some(a),
        _ => Some(a),
    }
}
