//! TEA application state for `kirck`.

use std::collections::{HashMap, HashSet};

use kchat_api::models::{
    channel::{
        Channel, ChannelCategory, ChannelMember, ChannelType, ChannelUnreadSummary,
        compute_channel_unread,
    },
    post::{Post, PostList},
    server::Server,
    user::{CurrentUser, PresenceState, User},
};
use rust_i18n::t;
use uuid::Uuid;

use crate::theme::Theme;

/// Currently focused UI pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusPane {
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
#[derive(Debug, Clone)]
pub(crate) struct OnboardingState {
    pub(crate) token_input: String,
    pub(crate) save_token: bool,
    pub(crate) verifying: bool,
    pub(crate) error: Option<String>,
    pub(crate) env_path_display: String,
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

/// Complete mutable TUI state owned by the single UI event loop.
#[derive(Debug)]
pub(crate) struct AppState {
    pub(crate) theme: Theme,
    pub(crate) screen: Screen,
    pub(crate) focus: FocusPane,
    pub(crate) load_status: LoadStatus,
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
    pub(crate) has_limitation: bool,
    pub(crate) scroll_from_bottom: u16,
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
        Self {
            theme,
            screen,
            focus: FocusPane::Sidebar,
            load_status,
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
            has_limitation: false,
            scroll_from_bottom: 0,
            error_banner: None,
        }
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

    /// Cycles focus between sidebar and messages pane.
    pub(crate) const fn cycle_focus(&mut self) {
        self.focus = match self.focus {
            FocusPane::Sidebar => FocusPane::Messages,
            FocusPane::Messages => FocusPane::Sidebar,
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

    /// Replaces the active channel's posts with a newly fetched [`PostList`].
    pub(crate) fn apply_post_list(&mut self, channel_id: Uuid, list: &PostList, users: Vec<User>) {
        for user in users {
            self.users.insert(user.id, user);
        }
        if self.active_channel_id != Some(channel_id) {
            return;
        }

        let mut ordered: Vec<Post> = list
            .order
            .iter()
            .rev()
            .filter_map(|id| list.posts.get(id).cloned())
            .filter(|post| !post.is_thread_reply())
            .collect();
        ordered.sort_by_key(|post| post.create_at);

        self.posts = ordered;
        self.has_limitation = list.has_limitation;
        self.scroll_from_bottom = 0;
        self.load_status = LoadStatus::Ready;
    }

    /// Rebuilds the grouped sidebar rows (Favorites, Channels, Direct Messages).
    pub(crate) fn rebuild_sidebar(&mut self) {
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
        self.ensure_valid_selection();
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

    fn ensure_valid_selection(&mut self) {
        if matches!(
            self.sidebar_rows.get(self.selected_row),
            Some(SidebarRow::Channel(_))
        ) {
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
