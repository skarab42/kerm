use kerm_chat_api::models::channel::{
    CategorySorting, Channel, ChannelCategory, ChannelType, ChannelUnreadSummary,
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
    let fav = sample_entry(1, "FavChan", false)?;
    let muted = sample_entry(2, "MutedChan", true)?;
    let (cats, order) = sample_categories(fav.channel.id, muted.channel.id);

    assert_eq!(resolve_sidebar_row_context(&[], 0, &cats, &order), None);
    let rows = vec![
        sample_header(SECTION_FAVORITES, SidebarSectionTitle::Favorites),
        SidebarRow::Channel(Box::new(fav.clone())),
        sample_header(
            &custom_section_id("cust-1"),
            SidebarSectionTitle::Custom("OPS".to_owned()),
        ),
        SidebarRow::Channel(Box::new(muted.clone())),
        SidebarRow::ThreadsView,
        SidebarRow::DraftsView,
        SidebarRow::ShowMore {
            section_id: SECTION_CHANNELS.to_owned(),
            remaining: 5,
        },
    ];
    assert!(matches!(
        resolve_sidebar_row_context(&rows, 1, &cats, &order),
        Some(SidebarRowContext::Channel { id, kind: ChannelType::Public, favorited: true, muted: false, can_move_reorder: true })
            if id == fav.channel.id
    ));
    assert!(matches!(
        resolve_sidebar_row_context(&rows, 3, &cats, &order),
        Some(SidebarRowContext::Channel { id, kind: ChannelType::Public, favorited: false, muted: true, can_move_reorder: true })
            if id == muted.channel.id
    ));
    assert_eq!(
        resolve_sidebar_row_context(&rows, 4, &cats, &order),
        Some(SidebarRowContext::ThreadsView)
    );
    assert_eq!(
        resolve_sidebar_row_context(&rows, 5, &cats, &order),
        Some(SidebarRowContext::DraftsView)
    );
    assert_eq!(
        resolve_sidebar_row_context(&rows, 6, &cats, &order),
        Some(SidebarRowContext::ShowMore {
            section_id: SECTION_CHANNELS.to_owned(),
        })
    );
    Ok(())
}

#[test]
fn resolve_category_and_virtual_header_contexts() {
    let (cats, order) = sample_categories(Uuid::from_u128(1), Uuid::from_u128(2));

    let rows = vec![
        sample_header(SECTION_FAVORITES, SidebarSectionTitle::Favorites),
        sample_header(
            &custom_section_id("cust-1"),
            SidebarSectionTitle::Custom("OPS".to_owned()),
        ),
        sample_header(SECTION_CHANNELS, SidebarSectionTitle::Channels),
        sample_header(SECTION_UNREADS, SidebarSectionTitle::Unreads),
        sample_header(SECTION_MUTED, SidebarSectionTitle::Muted),
        sample_header(SECTION_DIRECT_MESSAGES, SidebarSectionTitle::DirectMessages),
    ];

    assert_eq!(
        resolve_sidebar_row_context(&rows, 0, &cats, &order),
        Some(SidebarRowContext::StandardCategory {
            id: "fav-1".to_owned(),
            can_reorder: true,
        })
    );

    assert_eq!(
        resolve_sidebar_row_context(&rows, 1, &cats, &order),
        Some(SidebarRowContext::CustomCategory {
            id: "cust-1".to_owned(),
            muted: true,
            can_reorder: true,
        })
    );

    assert_eq!(
        resolve_sidebar_row_context(&rows, 2, &cats, &order),
        Some(SidebarRowContext::StandardCategory {
            id: "ch-1".to_owned(),
            can_reorder: true,
        })
    );

    for (idx, sec_id) in [
        (3, SECTION_UNREADS),
        (4, SECTION_MUTED),
        (5, SECTION_DIRECT_MESSAGES),
    ] {
        assert_eq!(
            resolve_sidebar_row_context(&rows, idx, &cats, &order),
            Some(SidebarRowContext::VirtualSection {
                section_id: sec_id.to_owned(),
            })
        );
    }
}

#[test]
fn resolve_single_category_cannot_move_up_or_down() {
    let cats = vec![sample_cat("only", "custom", "Solo", false, vec![])];
    let rows = vec![sample_header(
        &custom_section_id("only"),
        SidebarSectionTitle::Custom("SOLO".to_owned()),
    )];
    assert_eq!(
        resolve_sidebar_row_context(&rows, 0, &cats, &[]),
        Some(SidebarRowContext::CustomCategory {
            id: "only".to_owned(),
            muted: false,
            can_reorder: false,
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
        can_move_reorder: true,
    };
    assert_eq!(
        available_sidebar_actions(&public_ctx, false, false),
        vec![
            SidebarMenuAction::MoveChannel,
            SidebarMenuAction::MoveReorder,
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
        can_move_reorder: false,
    };
    let private_actions = available_sidebar_actions(&private_ctx, false, false);
    assert!(!private_actions.contains(&SidebarMenuAction::MoveReorder));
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
        can_move_reorder: false,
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
        can_move_reorder: true,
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
        can_reorder: true,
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
            SidebarMenuAction::MoveReorder,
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
        can_reorder: false,
    };
    let pinned_actions = available_sidebar_actions(&custom_pinned, true, false);
    assert!(!pinned_actions.contains(&SidebarMenuAction::MoveReorder));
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
        can_reorder: true,
    };
    assert_eq!(
        available_sidebar_actions(&std_top, true, false),
        vec![
            SidebarMenuAction::SortCategory,
            SidebarMenuAction::MarkCategoryRead,
            SidebarMenuAction::MoveReorder,
            SidebarMenuAction::BrowseChannels,
            SidebarMenuAction::CreateChannel,
            SidebarMenuAction::CreateCategory,
            SidebarMenuAction::ToggleUnreadsSection {
                currently_enabled: true,
            },
        ]
    );

    let std_solo = SidebarRowContext::StandardCategory {
        id: "dm-1".to_owned(),
        can_reorder: false,
    };
    assert_eq!(
        available_sidebar_actions(&std_solo, false, false),
        vec![
            SidebarMenuAction::SortCategory,
            SidebarMenuAction::MarkCategoryRead,
            SidebarMenuAction::BrowseChannels,
            SidebarMenuAction::CreateChannel,
            SidebarMenuAction::CreateCategory,
            SidebarMenuAction::ToggleUnreadsSection {
                currently_enabled: false,
            },
        ]
    );
}
