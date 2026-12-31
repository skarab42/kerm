//! Best-effort secondary workspace bootstrap loaders (`WorkspaceExtras`).

use std::collections::HashSet;

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{
        channel::{Channel, ChannelCategoriesResponse, ChannelMember},
        conference::Conference,
        server::Server,
        user::{CurrentUser, User, UserStatus},
    },
};
use uuid::Uuid;

use super::load_conferences;
use crate::{
    command::{COMMAND_SPECS, ServerCommand, normalize_server_commands},
    loader::{
        LoadError, UnreadThreadsTotals, load_drafts, load_flagged_post_ids, load_scheduled_posts,
        load_unread_threads_totals,
    },
    messages::parse_collapse_previews_pref,
    model::WorkspaceSnapshot,
    sidebar::{HiddenConversations, parse_hidden_conversations, parse_show_unread_section_pref},
    validation::DEFAULT_MAX_POST_SIZE,
};

pub(super) struct WorkspaceExtrasContext<'a> {
    pub(super) subdomain: &'a Subdomain,
    pub(super) team_id: Uuid,
    pub(super) me_id: Uuid,
    pub(super) first_channel_id: Option<Uuid>,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "internal bootstrap DTO carrying independent workspace capability and user preference flags"
)]
pub(super) struct WorkspaceExtras {
    pub(super) unread_threads_totals: UnreadThreadsTotals,
    pub(super) drafts: Vec<kerm_chat_api::models::draft::Draft>,
    pub(super) scheduled_posts: Vec<kerm_chat_api::models::scheduled::ScheduledPost>,
    pub(super) flagged_post_ids: HashSet<Uuid>,
    pub(super) custom_emojis: Vec<kerm_chat_api::models::emoji::CustomEmoji>,
    pub(super) server_commands: Vec<ServerCommand>,
    pub(super) reminder_custom_date: bool,
    pub(super) sidebar_categories_limit: Option<u32>,
    pub(super) show_unread_section: bool,
    pub(super) hidden_conversations: HiddenConversations,
    pub(super) collapse_previews: bool,
    pub(super) max_post_size: usize,
    pub(super) has_image_proxy: bool,
    pub(super) active_conferences: Vec<Conference>,
}

impl WorkspaceExtras {
    #[expect(
        clippy::too_many_arguments,
        reason = "internal snapshot assembly helper combining parallel bootstrap outputs"
    )]
    pub(super) fn into_snapshot(
        self,
        servers: Vec<Server>,
        active_server_idx: usize,
        me: CurrentUser,
        channels: Vec<Channel>,
        members: Vec<ChannelMember>,
        categories: ChannelCategoriesResponse,
        users: Vec<User>,
        status_list: Vec<UserStatus>,
    ) -> WorkspaceSnapshot {
        WorkspaceSnapshot {
            servers,
            active_server_idx,
            me,
            channels,
            members,
            categories: categories.categories,
            category_order: categories.order,
            users,
            statuses: status_list
                .into_iter()
                .map(|e| (e.user_id, e.status))
                .collect(),
            unread_threads_totals: self.unread_threads_totals,
            drafts: self.drafts,
            scheduled_posts: self.scheduled_posts,
            flagged_post_ids: self.flagged_post_ids,
            custom_emojis: self.custom_emojis,
            server_commands: self.server_commands,
            reminder_custom_date: self.reminder_custom_date,
            sidebar_categories_limit: self.sidebar_categories_limit,
            show_unread_section: self.show_unread_section,
            hidden_conversations: self.hidden_conversations,
            collapse_previews: self.collapse_previews,
            max_post_size: self.max_post_size,
            has_image_proxy: self.has_image_proxy,
            active_conferences: self.active_conferences,
        }
    }
}

pub(super) async fn load_workspace_extras(
    api: &ChatClient,
    ctx: WorkspaceExtrasContext<'_>,
    before_drafts: impl AsyncFnOnce(&Subdomain, Uuid),
) -> WorkspaceExtras {
    let sub = ctx.subdomain;
    let drafts_fut = async {
        before_drafts(sub, ctx.me_id).await;
        best_effort_vec(sub, "drafts", load_drafts(api, sub, ctx.team_id)).await
    };
    let (
        unread_threads_totals,
        drafts,
        scheduled_posts,
        flagged_post_ids,
        custom_emojis,
        server_commands,
        (reminder_custom_date, sidebar_categories_limit),
        (show_unread_section, hidden_conversations, collapse_previews),
        (max_post_size, has_image_proxy),
        active_conferences,
    ) = tokio::join!(
        load_unread_threads_totals(api, sub, ctx.team_id),
        drafts_fut,
        best_effort_vec(
            sub,
            "scheduled posts",
            load_scheduled_posts(api, sub, ctx.team_id)
        ),
        load_flagged_post_ids(api, sub, ctx.team_id),
        load_custom_emojis(api, sub),
        load_server_commands(api, sub, ctx.team_id, ctx.first_channel_id),
        load_cloud_limits_extras(api, sub),
        load_sidebar_preferences_best_effort(api, sub),
        load_client_config(api, sub),
        best_effort_vec(sub, "active conferences", load_conferences(api, sub)),
    );
    WorkspaceExtras {
        unread_threads_totals,
        drafts,
        scheduled_posts,
        flagged_post_ids,
        custom_emojis,
        server_commands,
        reminder_custom_date,
        sidebar_categories_limit,
        show_unread_section,
        hidden_conversations,
        collapse_previews,
        max_post_size,
        has_image_proxy,
        active_conferences,
    }
}

async fn best_effort_vec<T>(
    subdomain: &Subdomain,
    what: &'static str,
    fut: impl Future<Output = Result<Vec<T>, LoadError>>,
) -> Vec<T> {
    fut.await.unwrap_or_else(|err| {
        tracing::warn!(
            subdomain = %subdomain,
            error = %err,
            "failed to load {what} during bootstrap"
        );
        Vec::new()
    })
}

pub(super) async fn load_server_commands(
    api: &ChatClient,
    subdomain: &Subdomain,
    team_id: Uuid,
    first_channel_id: Option<Uuid>,
) -> Vec<ServerCommand> {
    let Some(channel_id) = first_channel_id else {
        return Vec::new();
    };
    match api
        .list_command_suggestions(subdomain, team_id, channel_id, "/")
        .await
    {
        Ok(suggestions) => normalize_server_commands(suggestions, COMMAND_SPECS),
        Err(err) => {
            tracing::warn!(
                subdomain = %subdomain,
                %team_id,
                %channel_id,
                error = ?err,
                "failed to load server slash commands; continuing without server commands"
            );
            Vec::new()
        }
    }
}

async fn load_custom_emojis(
    api: &ChatClient,
    subdomain: &Subdomain,
) -> Vec<kerm_chat_api::models::emoji::CustomEmoji> {
    match api.list_custom_emojis(subdomain, 0, 200).await {
        Ok(emojis) => emojis,
        Err(err) => {
            tracing::warn!(
                subdomain = %subdomain,
                error = ?err,
                "failed to load custom emojis; continuing without custom emojis"
            );
            Vec::new()
        }
    }
}

async fn best_effort_default<T: Default>(
    subdomain: &Subdomain,
    what: &'static str,
    fut: impl Future<Output = Result<T, kerm_chat_api::ApiError>>,
) -> T {
    match fut.await {
        Ok(value) => value,
        Err(err) => {
            tracing::debug!(
                subdomain = %subdomain,
                error = ?err,
                "failed to load {what}; falling back to default"
            );
            T::default()
        }
    }
}

pub(super) async fn load_cloud_limits_extras(
    api: &ChatClient,
    sub: &Subdomain,
) -> (bool, Option<u32>) {
    let lim = best_effort_default(sub, "cloud limits", api.get_cloud_limits(sub)).await;
    (
        lim.reminder_custom_date.unwrap_or(true),
        lim.sidebar_categories,
    )
}

pub(super) async fn load_sidebar_preferences_best_effort(
    api: &ChatClient,
    sub: &Subdomain,
) -> (bool, HiddenConversations, bool) {
    let prefs = best_effort_default(sub, "user preferences", api.list_my_preferences(sub)).await;
    (
        parse_show_unread_section_pref(&prefs),
        parse_hidden_conversations(&prefs),
        parse_collapse_previews_pref(&prefs),
    )
}

pub(super) async fn load_client_config(api: &ChatClient, sub: &Subdomain) -> (usize, bool) {
    let c = best_effort_default(sub, "client config", api.get_client_config(sub)).await;
    let max_len = c.max_post_size.unwrap_or(DEFAULT_MAX_POST_SIZE);
    (max_len, c.has_image_proxy)
}
