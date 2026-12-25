//! UI-agnostic sidebar row context resolution and contextual action lists.

use kerm_chat_api::models::channel::{ChannelCategory, ChannelType};
use uuid::Uuid;

use super::{category_matches_section_id, is_channel_favorited, plan_reorder_category};
use crate::{
    channel_lifecycle::{is_lifecycle_manageable_channel, toggled_channel_privacy},
    domain::SidebarRow,
};

/// Semantic context of the currently highlighted [`SidebarRow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarRowContext {
    /// A channel or direct message row.
    Channel {
        /// Channel identifier.
        id: Uuid,
        /// Channel type (`Public`, `Private`, `Direct`, `Group`).
        kind: ChannelType,
        /// `true` when the channel belongs to the `favorites` category.
        favorited: bool,
        /// `true` when the channel (or its parent category) is muted.
        muted: bool,
    },
    /// A user-defined custom sidebar category header.
    CustomCategory {
        /// Server category ID (`ChannelCategory::id`).
        id: String,
        /// `true` when the category is muted.
        muted: bool,
        /// `true` when the category can move up in `category_order`.
        can_move_up: bool,
        /// `true` when the category can move down in `category_order`.
        can_move_down: bool,
    },
    /// A built-in server-backed category header (`favorites`, `channels`, `direct_messages`).
    StandardCategory {
        /// Server category ID (`ChannelCategory::id`).
        id: String,
        /// `true` when the category can move up in `category_order`.
        can_move_up: bool,
        /// `true` when the category can move down in `category_order`.
        can_move_down: bool,
    },
    /// A virtual or unbacked sidebar section header (`unreads`, `muted`, etc.).
    VirtualSection {
        /// Stable sidebar section identifier.
        section_id: String,
    },
    /// Dedicated Threads view entry row.
    ThreadsView,
    /// Dedicated Drafts & Scheduled view entry row.
    DraftsView,
    /// Progressive pagination `Show more` control row.
    ShowMore {
        /// Stable section identifier owning this control row.
        section_id: String,
    },
}

/// Contextual action available in the sidebar Actions menu for a [`SidebarRowContext`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarMenuAction {
    /// Move the selected channel to another sidebar category.
    MoveChannel,
    /// Toggle favorite status on the selected channel.
    ToggleFavorite {
        /// `true` when the channel is currently favorited.
        currently_favorited: bool,
    },
    /// Toggle mute status on the selected channel or custom category.
    ToggleMute {
        /// `true` when the target is currently muted.
        currently_muted: bool,
    },
    /// Open per-channel notification preferences.
    ChannelNotifications,
    /// Open the Channel Info & Members panel for the selected channel.
    ChannelInfo,
    /// Hide/close the selected direct or group message from the sidebar.
    CloseConversation,
    /// Convert the selected group message into a private channel.
    ConvertGroupToPrivate,
    /// Open the workspace channel browser modal (`/browse`).
    BrowseChannels,
    /// Open the Create Channel modal (`/channel create`).
    CreateChannel,
    /// Rename the selected public or private channel.
    RenameChannel,
    /// Edit the selected public or private channel's header/topic.
    EditChannelHeader,
    /// Edit the selected public or private channel's purpose.
    EditChannelPurpose,
    /// Convert the selected channel between public and private.
    ConvertChannelPrivacy {
        /// Target channel visibility (`Private` or `Public`).
        target: ChannelType,
    },
    /// Archive the selected public or private channel.
    ArchiveChannel,
    /// Rename the selected custom category.
    RenameCategory,
    /// Choose the sorting mode for the selected category.
    SortCategory,
    /// Mark all unread channels in the selected category or section as read.
    MarkCategoryRead,
    /// Move the selected category up in display order.
    ReorderCategoryUp,
    /// Move the selected category down in display order.
    ReorderCategoryDown,
    /// Delete the selected custom category.
    DeleteCategory,
    /// Create a new custom sidebar category.
    CreateCategory,
    /// Toggle the optional top `UNREADS` sidebar section.
    ToggleUnreadsSection {
        /// `true` when the `UNREADS` section is currently enabled.
        currently_enabled: bool,
    },
}

/// Resolves the semantic [`SidebarRowContext`] for a highlighted [`SidebarRow`].
///
/// Reuses [`category_matches_section_id`], [`is_channel_favorited`], and
/// [`plan_reorder_category`] so favorite state and reorder bounds stay consistent with
/// mutation planners.
#[must_use]
pub fn resolve_sidebar_row_context(
    row: Option<&SidebarRow>,
    categories: &[ChannelCategory],
    category_order: &[String],
) -> Option<SidebarRowContext> {
    match row? {
        SidebarRow::Channel(entry) => Some(SidebarRowContext::Channel {
            id: entry.channel.id,
            kind: entry.channel.kind,
            favorited: is_channel_favorited(entry.channel.id, categories),
            muted: entry.muted,
        }),
        SidebarRow::Header(header) => Some(resolve_header_context(
            &header.id,
            categories,
            category_order,
        )),
        SidebarRow::ThreadsView => Some(SidebarRowContext::ThreadsView),
        SidebarRow::DraftsView => Some(SidebarRowContext::DraftsView),
        SidebarRow::ShowMore { section_id, .. } => Some(SidebarRowContext::ShowMore {
            section_id: section_id.clone(),
        }),
    }
}

fn resolve_header_context(
    section_id: &str,
    categories: &[ChannelCategory],
    category_order: &[String],
) -> SidebarRowContext {
    let Some(cat) = categories
        .iter()
        .find(|cat| category_matches_section_id(cat, section_id))
    else {
        return SidebarRowContext::VirtualSection {
            section_id: section_id.to_owned(),
        };
    };
    let can_move_up = plan_reorder_category(&cat.id, -1, categories, category_order).is_some();
    let can_move_down = plan_reorder_category(&cat.id, 1, categories, category_order).is_some();
    if cat.kind == "custom" {
        SidebarRowContext::CustomCategory {
            id: cat.id.clone(),
            muted: cat.muted,
            can_move_up,
            can_move_down,
        }
    } else {
        SidebarRowContext::StandardCategory {
            id: cat.id.clone(),
            can_move_up,
            can_move_down,
        }
    }
}

/// Returns the ordered list of contextual [`SidebarMenuAction`]s available for `ctx`.
///
/// Rows without contextual sidebar actions (`ThreadsView`, `DraftsView`, `ShowMore`) return
/// an empty vector. When `is_guest` is `true`, guest-forbidden actions (such as converting a
/// group message to a private channel) are omitted.
#[must_use]
pub fn available_sidebar_actions(
    ctx: &SidebarRowContext,
    show_unread_section: bool,
    is_guest: bool,
) -> Vec<SidebarMenuAction> {
    match ctx {
        SidebarRowContext::Channel {
            kind,
            favorited,
            muted,
            ..
        } => channel_actions(*kind, *favorited, *muted, is_guest),
        SidebarRowContext::CustomCategory {
            muted,
            can_move_up,
            can_move_down,
            ..
        } => category_actions(
            Some(*muted),
            *can_move_up,
            *can_move_down,
            show_unread_section,
        ),
        SidebarRowContext::StandardCategory {
            can_move_up,
            can_move_down,
            ..
        } => category_actions(None, *can_move_up, *can_move_down, show_unread_section),
        SidebarRowContext::VirtualSection { .. } => vec![
            SidebarMenuAction::MarkCategoryRead,
            SidebarMenuAction::BrowseChannels,
            SidebarMenuAction::CreateChannel,
            SidebarMenuAction::CreateCategory,
            SidebarMenuAction::ToggleUnreadsSection {
                currently_enabled: show_unread_section,
            },
        ],
        SidebarRowContext::ThreadsView
        | SidebarRowContext::DraftsView
        | SidebarRowContext::ShowMore { .. } => Vec::new(),
    }
}

fn channel_actions(
    kind: ChannelType,
    favorited: bool,
    muted: bool,
    is_guest: bool,
) -> Vec<SidebarMenuAction> {
    let mut actions = Vec::with_capacity(13);
    actions.push(SidebarMenuAction::MoveChannel);
    actions.push(SidebarMenuAction::ToggleFavorite {
        currently_favorited: favorited,
    });
    actions.push(SidebarMenuAction::ToggleMute {
        currently_muted: muted,
    });
    actions.push(SidebarMenuAction::ChannelNotifications);
    actions.push(SidebarMenuAction::ChannelInfo);
    if matches!(kind, ChannelType::Direct | ChannelType::Group) {
        actions.push(SidebarMenuAction::CloseConversation);
    }
    if kind == ChannelType::Group && !is_guest {
        actions.push(SidebarMenuAction::ConvertGroupToPrivate);
    }
    if is_lifecycle_manageable_channel(kind) {
        actions.push(SidebarMenuAction::RenameChannel);
        actions.push(SidebarMenuAction::EditChannelHeader);
        actions.push(SidebarMenuAction::EditChannelPurpose);
        if let Some(target) = toggled_channel_privacy(kind) {
            actions.push(SidebarMenuAction::ConvertChannelPrivacy { target });
        }
        actions.push(SidebarMenuAction::ArchiveChannel);
    }
    actions.push(SidebarMenuAction::BrowseChannels);
    actions.push(SidebarMenuAction::CreateChannel);
    actions.push(SidebarMenuAction::CreateCategory);
    actions
}

fn category_actions(
    custom_muted: Option<bool>,
    can_move_up: bool,
    can_move_down: bool,
    show_unread_section: bool,
) -> Vec<SidebarMenuAction> {
    let mut actions = Vec::with_capacity(11);
    if custom_muted.is_some() {
        actions.push(SidebarMenuAction::RenameCategory);
    }
    actions.push(SidebarMenuAction::SortCategory);
    if let Some(currently_muted) = custom_muted {
        actions.push(SidebarMenuAction::ToggleMute { currently_muted });
    }
    actions.push(SidebarMenuAction::MarkCategoryRead);
    if can_move_up {
        actions.push(SidebarMenuAction::ReorderCategoryUp);
    }
    if can_move_down {
        actions.push(SidebarMenuAction::ReorderCategoryDown);
    }
    if custom_muted.is_some() {
        actions.push(SidebarMenuAction::DeleteCategory);
    }
    actions.push(SidebarMenuAction::BrowseChannels);
    actions.push(SidebarMenuAction::CreateChannel);
    actions.push(SidebarMenuAction::CreateCategory);
    actions.push(SidebarMenuAction::ToggleUnreadsSection {
        currently_enabled: show_unread_section,
    });
    actions
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::channel::{
        CategorySorting, Channel, ChannelCategory, ChannelUnreadSummary,
    };
    use uuid::Uuid;

    use super::*;
    use crate::{
        domain::{ChannelEntry, SidebarHeader, SidebarRow, SidebarSectionTitle},
        sidebar::{
            SECTION_CHANNELS, SECTION_DIRECT_MESSAGES, SECTION_FAVORITES, SECTION_MUTED,
            SECTION_UNREADS, custom_section_id,
        },
    };

    fn sample_entry(id: u128, name: &str, muted: bool) -> Result<ChannelEntry, serde_json::Error> {
        let channel: Channel = serde_json::from_value(serde_json::json!({
            "id": Uuid::from_u128(id),
            "team_id": Uuid::from_u128(100),
            "type": "O",
            "display_name": name,
            "name": name.to_lowercase(),
        }))?;
        Ok(ChannelEntry {
            channel,
            unread: ChannelUnreadSummary::default(),
            label: name.to_owned(),
            peer_status: None,
            muted,
        })
    }

    fn sample_cat(
        id: &str,
        kind: &str,
        name: &str,
        muted: bool,
        channel_ids: Vec<Uuid>,
    ) -> ChannelCategory {
        ChannelCategory {
            id: id.to_owned(),
            user_id: None,
            team_id: None,
            kind: kind.to_owned(),
            display_name: name.to_owned(),
            channel_ids,
            muted,
            collapsed: false,
            sorting: CategorySorting::Default,
        }
    }

    fn sample_header(id: &str, title: SidebarSectionTitle) -> SidebarRow {
        SidebarRow::Header(SidebarHeader {
            id: id.to_owned(),
            title,
            collapsed: false,
            muted: false,
            item_count: 1,
            unread_mentions: 0,
            unread_count: 0,
        })
    }

    fn sample_categories(fav_id: Uuid, muted_id: Uuid) -> (Vec<ChannelCategory>, Vec<String>) {
        let cats = vec![
            sample_cat("fav-1", "favorites", "Favorites", false, vec![fav_id]),
            sample_cat("cust-1", "custom", "Ops", true, vec![muted_id]),
            sample_cat("ch-1", "channels", "Channels", false, vec![]),
        ];
        let order = vec!["fav-1".to_owned(), "cust-1".to_owned(), "ch-1".to_owned()];
        (cats, order)
    }

    #[test]
    fn resolve_channel_and_utility_row_contexts() -> Result<(), serde_json::Error> {
        let fav_entry = sample_entry(1, "FavChan", false)?;
        let muted_entry = sample_entry(2, "MutedChan", true)?;
        let (cats, order) = sample_categories(fav_entry.channel.id, muted_entry.channel.id);

        assert_eq!(resolve_sidebar_row_context(None, &cats, &order), None);
        assert_eq!(
            resolve_sidebar_row_context(
                Some(&SidebarRow::Channel(Box::new(fav_entry.clone()))),
                &cats,
                &order,
            ),
            Some(SidebarRowContext::Channel {
                id: fav_entry.channel.id,
                kind: ChannelType::Public,
                favorited: true,
                muted: false,
            })
        );
        assert_eq!(
            resolve_sidebar_row_context(
                Some(&SidebarRow::Channel(Box::new(muted_entry.clone()))),
                &cats,
                &order,
            ),
            Some(SidebarRowContext::Channel {
                id: muted_entry.channel.id,
                kind: ChannelType::Public,
                favorited: false,
                muted: true,
            })
        );
        assert_eq!(
            resolve_sidebar_row_context(Some(&SidebarRow::ThreadsView), &cats, &order),
            Some(SidebarRowContext::ThreadsView)
        );
        assert_eq!(
            resolve_sidebar_row_context(Some(&SidebarRow::DraftsView), &cats, &order),
            Some(SidebarRowContext::DraftsView)
        );
        let show_more = SidebarRow::ShowMore {
            section_id: SECTION_CHANNELS.to_owned(),
            remaining: 5,
        };
        assert_eq!(
            resolve_sidebar_row_context(Some(&show_more), &cats, &order),
            Some(SidebarRowContext::ShowMore {
                section_id: SECTION_CHANNELS.to_owned(),
            })
        );
        Ok(())
    }

    #[test]
    fn resolve_category_and_virtual_header_contexts() {
        let (cats, order) = sample_categories(Uuid::from_u128(1), Uuid::from_u128(2));

        let fav_hdr = sample_header(SECTION_FAVORITES, SidebarSectionTitle::Favorites);
        assert_eq!(
            resolve_sidebar_row_context(Some(&fav_hdr), &cats, &order),
            Some(SidebarRowContext::StandardCategory {
                id: "fav-1".to_owned(),
                can_move_up: false,
                can_move_down: true,
            })
        );

        let cust_hdr = sample_header(
            &custom_section_id("cust-1"),
            SidebarSectionTitle::Custom("OPS".to_owned()),
        );
        assert_eq!(
            resolve_sidebar_row_context(Some(&cust_hdr), &cats, &order),
            Some(SidebarRowContext::CustomCategory {
                id: "cust-1".to_owned(),
                muted: true,
                can_move_up: true,
                can_move_down: true,
            })
        );

        let ch_hdr = sample_header(SECTION_CHANNELS, SidebarSectionTitle::Channels);
        assert_eq!(
            resolve_sidebar_row_context(Some(&ch_hdr), &cats, &order),
            Some(SidebarRowContext::StandardCategory {
                id: "ch-1".to_owned(),
                can_move_up: true,
                can_move_down: false,
            })
        );

        for (sec_id, title) in [
            (SECTION_UNREADS, SidebarSectionTitle::Unreads),
            (SECTION_MUTED, SidebarSectionTitle::Muted),
            (SECTION_DIRECT_MESSAGES, SidebarSectionTitle::DirectMessages),
        ] {
            let hdr = sample_header(sec_id, title);
            assert_eq!(
                resolve_sidebar_row_context(Some(&hdr), &cats, &order),
                Some(SidebarRowContext::VirtualSection {
                    section_id: sec_id.to_owned(),
                })
            );
        }
    }

    #[test]
    fn resolve_single_category_cannot_move_up_or_down() {
        let cats = vec![sample_cat("only", "custom", "Solo", false, vec![])];
        let hdr = sample_header(
            &custom_section_id("only"),
            SidebarSectionTitle::Custom("SOLO".to_owned()),
        );
        assert_eq!(
            resolve_sidebar_row_context(Some(&hdr), &cats, &[]),
            Some(SidebarRowContext::CustomCategory {
                id: "only".to_owned(),
                muted: false,
                can_move_up: false,
                can_move_down: false,
            })
        );
    }

    #[test]
    fn available_sidebar_actions_matches_channel_and_virtual_contexts() {
        let public_ctx = SidebarRowContext::Channel {
            id: Uuid::from_u128(1),
            kind: ChannelType::Public,
            favorited: true,
            muted: false,
        };
        assert_eq!(
            available_sidebar_actions(&public_ctx, false, false),
            vec![
                SidebarMenuAction::MoveChannel,
                SidebarMenuAction::ToggleFavorite {
                    currently_favorited: true,
                },
                SidebarMenuAction::ToggleMute {
                    currently_muted: false,
                },
                SidebarMenuAction::ChannelNotifications,
                SidebarMenuAction::ChannelInfo,
                SidebarMenuAction::RenameChannel,
                SidebarMenuAction::EditChannelHeader,
                SidebarMenuAction::EditChannelPurpose,
                SidebarMenuAction::ConvertChannelPrivacy {
                    target: ChannelType::Private,
                },
                SidebarMenuAction::ArchiveChannel,
                SidebarMenuAction::BrowseChannels,
                SidebarMenuAction::CreateChannel,
                SidebarMenuAction::CreateCategory,
            ]
        );
    }

    #[test]
    fn available_sidebar_actions_handles_virtual_and_empty_rows() {
        let virt_ctx = SidebarRowContext::VirtualSection {
            section_id: SECTION_UNREADS.to_owned(),
        };
        assert_eq!(
            available_sidebar_actions(&virt_ctx, true, false),
            vec![
                SidebarMenuAction::MarkCategoryRead,
                SidebarMenuAction::BrowseChannels,
                SidebarMenuAction::CreateChannel,
                SidebarMenuAction::CreateCategory,
                SidebarMenuAction::ToggleUnreadsSection {
                    currently_enabled: true,
                },
            ]
        );

        for empty_ctx in [
            SidebarRowContext::ThreadsView,
            SidebarRowContext::DraftsView,
            SidebarRowContext::ShowMore {
                section_id: SECTION_CHANNELS.to_owned(),
            },
        ] {
            assert_eq!(
                available_sidebar_actions(&empty_ctx, false, false),
                Vec::new()
            );
        }
    }

    #[test]
    fn available_sidebar_actions_handles_private_and_dm_channels() {
        let private_ctx = SidebarRowContext::Channel {
            id: Uuid::from_u128(2),
            kind: ChannelType::Private,
            favorited: false,
            muted: true,
        };
        let private_actions = available_sidebar_actions(&private_ctx, false, false);
        assert!(
            private_actions.contains(&SidebarMenuAction::ConvertChannelPrivacy {
                target: ChannelType::Public,
            })
        );
        assert!(!private_actions.contains(&SidebarMenuAction::CloseConversation));
        assert!(!private_actions.contains(&SidebarMenuAction::ConvertGroupToPrivate));

        let dm_ctx = SidebarRowContext::Channel {
            id: Uuid::from_u128(3),
            kind: ChannelType::Direct,
            favorited: false,
            muted: false,
        };
        assert_eq!(
            available_sidebar_actions(&dm_ctx, false, false),
            vec![
                SidebarMenuAction::MoveChannel,
                SidebarMenuAction::ToggleFavorite {
                    currently_favorited: false,
                },
                SidebarMenuAction::ToggleMute {
                    currently_muted: false,
                },
                SidebarMenuAction::ChannelNotifications,
                SidebarMenuAction::ChannelInfo,
                SidebarMenuAction::CloseConversation,
                SidebarMenuAction::BrowseChannels,
                SidebarMenuAction::CreateChannel,
                SidebarMenuAction::CreateCategory,
            ]
        );
    }

    #[test]
    fn available_sidebar_actions_for_group_message_respects_guest_flag() {
        let gm_ctx = SidebarRowContext::Channel {
            id: Uuid::from_u128(4),
            kind: ChannelType::Group,
            favorited: false,
            muted: false,
        };
        let member = available_sidebar_actions(&gm_ctx, false, false);
        let guest = available_sidebar_actions(&gm_ctx, false, true);

        let close_pos = member
            .iter()
            .position(|&a| a == SidebarMenuAction::CloseConversation);
        let convert_pos = member
            .iter()
            .position(|&a| a == SidebarMenuAction::ConvertGroupToPrivate);
        let browse_pos = member
            .iter()
            .position(|&a| a == SidebarMenuAction::BrowseChannels);
        assert!(close_pos.is_some() && convert_pos.is_some() && browse_pos.is_some());
        assert_eq!(convert_pos, close_pos.map(|i| i + 1));
        assert_eq!(browse_pos, convert_pos.map(|i| i + 1));

        assert!(!guest.contains(&SidebarMenuAction::ConvertGroupToPrivate));
        assert!(guest.contains(&SidebarMenuAction::CloseConversation));
        assert_eq!(member.len(), guest.len() + 1);
    }

    #[test]
    fn available_sidebar_actions_for_custom_category_respects_bounds() {
        let custom_middle = SidebarRowContext::CustomCategory {
            id: "cust-1".to_owned(),
            muted: true,
            can_move_up: true,
            can_move_down: true,
        };
        assert_eq!(
            available_sidebar_actions(&custom_middle, false, false),
            vec![
                SidebarMenuAction::RenameCategory,
                SidebarMenuAction::SortCategory,
                SidebarMenuAction::ToggleMute {
                    currently_muted: true,
                },
                SidebarMenuAction::MarkCategoryRead,
                SidebarMenuAction::ReorderCategoryUp,
                SidebarMenuAction::ReorderCategoryDown,
                SidebarMenuAction::DeleteCategory,
                SidebarMenuAction::BrowseChannels,
                SidebarMenuAction::CreateChannel,
                SidebarMenuAction::CreateCategory,
                SidebarMenuAction::ToggleUnreadsSection {
                    currently_enabled: false,
                },
            ]
        );

        let custom_pinned = SidebarRowContext::CustomCategory {
            id: "cust-2".to_owned(),
            muted: false,
            can_move_up: false,
            can_move_down: false,
        };
        let pinned_actions = available_sidebar_actions(&custom_pinned, true, false);
        assert!(!pinned_actions.contains(&SidebarMenuAction::ReorderCategoryUp));
        assert!(!pinned_actions.contains(&SidebarMenuAction::ReorderCategoryDown));
        assert!(
            pinned_actions.contains(&SidebarMenuAction::ToggleUnreadsSection {
                currently_enabled: true,
            })
        );
    }

    #[test]
    fn available_sidebar_actions_for_standard_category_respects_bounds() {
        let std_top = SidebarRowContext::StandardCategory {
            id: "fav-1".to_owned(),
            can_move_up: false,
            can_move_down: true,
        };
        assert_eq!(
            available_sidebar_actions(&std_top, true, false),
            vec![
                SidebarMenuAction::SortCategory,
                SidebarMenuAction::MarkCategoryRead,
                SidebarMenuAction::ReorderCategoryDown,
                SidebarMenuAction::BrowseChannels,
                SidebarMenuAction::CreateChannel,
                SidebarMenuAction::CreateCategory,
                SidebarMenuAction::ToggleUnreadsSection {
                    currently_enabled: true,
                },
            ]
        );

        let std_bottom = SidebarRowContext::StandardCategory {
            id: "dm-1".to_owned(),
            can_move_up: true,
            can_move_down: false,
        };
        assert_eq!(
            available_sidebar_actions(&std_bottom, false, false),
            vec![
                SidebarMenuAction::SortCategory,
                SidebarMenuAction::MarkCategoryRead,
                SidebarMenuAction::ReorderCategoryUp,
                SidebarMenuAction::BrowseChannels,
                SidebarMenuAction::CreateChannel,
                SidebarMenuAction::CreateCategory,
                SidebarMenuAction::ToggleUnreadsSection {
                    currently_enabled: false,
                },
            ]
        );
    }
}
