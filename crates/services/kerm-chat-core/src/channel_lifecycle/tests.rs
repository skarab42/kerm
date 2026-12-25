use std::collections::HashSet;

use kerm_chat_api::models::channel::{Channel, ChannelType};
use uuid::Uuid;

use super::{
    BrowseChannelFilter, CHANNEL_DISPLAY_NAME_MAX_LEN, CHANNEL_HEADER_MAX_LEN,
    CHANNEL_NAME_MAX_LEN, CHANNEL_PURPOSE_MAX_LEN, ChannelEditField, ChannelValidationError,
    CreateChannelDraft, build_convert_gm_request, build_create_channel_request,
    build_patch_channel_request, filter_browsed_channels, filtered_unjoined_public_channels,
    is_lifecycle_manageable_channel, slugify_channel_name, toggled_channel_privacy,
    validate_channel_display_name, validate_channel_header, validate_channel_purpose,
    validate_channel_slug,
};

fn make_channel(id: u128, kind: ChannelType, name: &str, display_name: &str) -> Channel {
    Channel {
        id: Uuid::from_u128(id),
        team_id: Some(Uuid::from_u128(1)),
        kind,
        display_name: display_name.to_owned(),
        name: name.to_owned(),
        header: None,
        purpose: None,
        last_post_at: 0,
        last_root_post_at: 0,
        total_msg_count: 0,
        total_msg_count_root: 0,
        creator_id: None,
        delete_at: 0,
    }
}

#[test]
fn slugify_folds_diacritics_collapses_punctuation_and_truncates() {
    assert_eq!(slugify_channel_name("Town Square"), "town-square");
    assert_eq!(slugify_channel_name("Café & Équipe_1!"), "cafe-equipe_1");
    assert_eq!(slugify_channel_name("---Hello---World---"), "hello-world");
    assert_eq!(slugify_channel_name("   !!!   "), "");
    assert_eq!(slugify_channel_name("René / Héloïse"), "rene-heloise");

    let long = "a".repeat(CHANNEL_NAME_MAX_LEN + 20);
    assert_eq!(slugify_channel_name(&long).len(), CHANNEL_NAME_MAX_LEN);

    let boundary = format!("{} rest", "a".repeat(CHANNEL_NAME_MAX_LEN - 1));
    assert_eq!(
        slugify_channel_name(&boundary),
        "a".repeat(CHANNEL_NAME_MAX_LEN - 1)
    );
}

#[test]
fn validates_display_name_and_slug_bounds() {
    assert_eq!(
        validate_channel_display_name("  Platform  "),
        Ok("Platform".to_owned())
    );
    assert_eq!(
        validate_channel_display_name("   "),
        Err(ChannelValidationError::EmptyDisplayName)
    );
    assert_eq!(
        validate_channel_display_name(&"x".repeat(CHANNEL_DISPLAY_NAME_MAX_LEN + 1)),
        Err(ChannelValidationError::DisplayNameTooLong {
            max: CHANNEL_DISPLAY_NAME_MAX_LEN,
        })
    );

    assert_eq!(
        validate_channel_slug("  ops_team-01 "),
        Ok("ops_team-01".to_owned())
    );
    assert_eq!(
        validate_channel_slug("  "),
        Err(ChannelValidationError::EmptySlug)
    );
    assert_eq!(
        validate_channel_slug(&"a".repeat(CHANNEL_NAME_MAX_LEN + 1)),
        Err(ChannelValidationError::SlugTooLong {
            max: CHANNEL_NAME_MAX_LEN,
        })
    );
    for invalid in ["UpperCase", "has space", "café", "a/b", "ops!"] {
        assert_eq!(
            validate_channel_slug(invalid),
            Err(ChannelValidationError::InvalidSlugChars),
            "expected InvalidSlugChars for {invalid:?}"
        );
    }
}

#[test]
fn validates_purpose_and_header_bounds() {
    assert_eq!(validate_channel_purpose("   "), Ok(String::new()));
    assert_eq!(
        validate_channel_purpose(&"p".repeat(CHANNEL_PURPOSE_MAX_LEN)),
        Ok("p".repeat(CHANNEL_PURPOSE_MAX_LEN))
    );
    assert_eq!(
        validate_channel_purpose(&"p".repeat(CHANNEL_PURPOSE_MAX_LEN + 1)),
        Err(ChannelValidationError::PurposeTooLong {
            max: CHANNEL_PURPOSE_MAX_LEN,
        })
    );

    assert_eq!(validate_channel_header("  topic  "), Ok("topic".to_owned()));
    assert_eq!(
        validate_channel_header(&"h".repeat(CHANNEL_HEADER_MAX_LEN + 1)),
        Err(ChannelValidationError::HeaderTooLong {
            max: CHANNEL_HEADER_MAX_LEN,
        })
    );
}

#[test]
fn browse_filter_cycles_and_builds_search_requests() {
    assert_eq!(BrowseChannelFilter::ALL.len(), 4);
    assert_eq!(BrowseChannelFilter::All.next(), BrowseChannelFilter::Public);
    assert_eq!(
        BrowseChannelFilter::Public.next(),
        BrowseChannelFilter::Private
    );
    assert_eq!(
        BrowseChannelFilter::Private.next(),
        BrowseChannelFilter::Archived
    );
    assert_eq!(
        BrowseChannelFilter::Archived.next(),
        BrowseChannelFilter::All
    );
    assert_eq!(
        BrowseChannelFilter::All.prev(),
        BrowseChannelFilter::Archived
    );
    assert_eq!(BrowseChannelFilter::Public.prev(), BrowseChannelFilter::All);
    assert_eq!(
        BrowseChannelFilter::Private.prev(),
        BrowseChannelFilter::Public
    );
    assert_eq!(
        BrowseChannelFilter::Archived.prev(),
        BrowseChannelFilter::Private
    );

    let team_id = Uuid::from_u128(9);
    let pub_req = BrowseChannelFilter::Public.to_search_request(team_id, " ops ", 0, 50);
    assert_eq!(pub_req.term, "ops");
    assert_eq!(pub_req.team_ids, vec![team_id]);
    assert_eq!(pub_req.public, Some(true));
    assert_eq!(pub_req.private, None);
    assert_eq!(pub_req.deleted, None);
    assert_eq!(pub_req.page, Some(0));
    assert_eq!(pub_req.per_page, Some(50));

    let arch_req = BrowseChannelFilter::Archived.to_search_request(team_id, "", 1, 25);
    assert_eq!(arch_req.deleted, Some(true));
    assert_eq!(arch_req.public, None);
    assert_eq!(arch_req.private, None);
}

fn sample_browse_channels() -> (Vec<Channel>, HashSet<Uuid>) {
    let pub_joined = make_channel(1, ChannelType::Public, "general", "General");
    let mut pub_unjoined = make_channel(2, ChannelType::Public, "ops-alerts", "Ops Alerts");
    pub_unjoined.purpose = Some("PagerDuty escalation".to_owned());
    let priv_active = make_channel(3, ChannelType::Private, "security", "Security");
    let mut archived = make_channel(4, ChannelType::Public, "legacy", "Legacy Ops");
    archived.delete_at = 999;
    let dm = make_channel(5, ChannelType::Direct, "u1__u2", "Alice");
    let group = make_channel(6, ChannelType::Group, "g1", "Group");
    let dup = make_channel(2, ChannelType::Public, "ops-alerts", "Ops Alerts");
    let joined = HashSet::from([pub_joined.id]);
    (
        vec![
            pub_joined,
            pub_unjoined,
            priv_active,
            archived,
            dm,
            group,
            dup,
        ],
        joined,
    )
}

#[test]
fn filter_browsed_channels_dedups_filters_and_hides_joined() {
    let (channels, joined) = sample_browse_channels();

    let all = filter_browsed_channels(&channels, &joined, BrowseChannelFilter::All, false, "");
    let all_ids: Vec<Uuid> = all.iter().map(|r| r.channel.id).collect();
    assert_eq!(
        all_ids,
        vec![Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3)]
    );
    assert!(all[0].joined);
    assert!(!all[1].joined);

    let unjoined = filter_browsed_channels(&channels, &joined, BrowseChannelFilter::All, true, "");
    let unjoined_ids: Vec<Uuid> = unjoined.iter().map(|r| r.channel.id).collect();
    assert_eq!(unjoined_ids, vec![Uuid::from_u128(2), Uuid::from_u128(3)]);

    let priv_rows =
        filter_browsed_channels(&channels, &joined, BrowseChannelFilter::Private, false, "");
    assert_eq!(priv_rows.len(), 1);
    assert_eq!(priv_rows[0].channel.id, Uuid::from_u128(3));

    let arch_rows =
        filter_browsed_channels(&channels, &joined, BrowseChannelFilter::Archived, false, "");
    assert_eq!(arch_rows.len(), 1);
    assert_eq!(arch_rows[0].channel.id, Uuid::from_u128(4));
}

#[test]
fn filter_browsed_and_unjoined_public_channels_rank_by_fuzzy_query() {
    let (channels, joined) = sample_browse_channels();

    let by_purpose = filter_browsed_channels(
        &channels,
        &joined,
        BrowseChannelFilter::All,
        false,
        "pagerduty",
    );
    assert_eq!(by_purpose.len(), 1);
    assert_eq!(by_purpose[0].channel.id, Uuid::from_u128(2));

    let unjoined_pub = filtered_unjoined_public_channels(&channels, &joined, "ops");
    assert_eq!(unjoined_pub.len(), 1);
    assert_eq!(unjoined_pub[0].id, Uuid::from_u128(2));
}

#[test]
fn lifecycle_manageable_and_privacy_toggle_helpers() {
    assert!(is_lifecycle_manageable_channel(ChannelType::Public));
    assert!(is_lifecycle_manageable_channel(ChannelType::Private));
    assert!(!is_lifecycle_manageable_channel(ChannelType::Direct));
    assert!(!is_lifecycle_manageable_channel(ChannelType::Group));

    assert_eq!(
        toggled_channel_privacy(ChannelType::Public),
        Some(ChannelType::Private)
    );
    assert_eq!(
        toggled_channel_privacy(ChannelType::Private),
        Some(ChannelType::Public)
    );
    assert_eq!(toggled_channel_privacy(ChannelType::Direct), None);
    assert_eq!(toggled_channel_privacy(ChannelType::Group), None);
}

#[test]
fn build_patch_channel_request_validates_display_name_and_header() {
    let rename = build_patch_channel_request(ChannelEditField::DisplayName, "  Platform Ops  ");
    assert_eq!(
        rename.as_ref().map(|r| r.display_name.as_deref()),
        Ok(Some("Platform Ops"))
    );
    assert!(
        rename
            .as_ref()
            .is_ok_and(|r| r.header.is_none() && r.purpose.is_none())
    );
    assert_eq!(
        build_patch_channel_request(ChannelEditField::DisplayName, "   "),
        Err(ChannelValidationError::EmptyDisplayName)
    );
    assert_eq!(
        build_patch_channel_request(
            ChannelEditField::DisplayName,
            &"x".repeat(CHANNEL_DISPLAY_NAME_MAX_LEN + 1),
        ),
        Err(ChannelValidationError::DisplayNameTooLong {
            max: CHANNEL_DISPLAY_NAME_MAX_LEN,
        })
    );
    assert_eq!(
        build_patch_channel_request(ChannelEditField::Header, "   ")
            .as_ref()
            .map(|r| r.header.as_deref()),
        Ok(Some(""))
    );
    assert_eq!(
        build_patch_channel_request(
            ChannelEditField::Header,
            &"h".repeat(CHANNEL_HEADER_MAX_LEN + 1),
        ),
        Err(ChannelValidationError::HeaderTooLong {
            max: CHANNEL_HEADER_MAX_LEN,
        })
    );
}

#[test]
fn build_patch_channel_request_validates_purpose_and_header_values() {
    assert_eq!(
        build_patch_channel_request(ChannelEditField::Header, "  Deploy freeze  ")
            .as_ref()
            .map(|r| r.header.as_deref()),
        Ok(Some("Deploy freeze"))
    );
    assert_eq!(
        build_patch_channel_request(ChannelEditField::Purpose, "")
            .as_ref()
            .map(|r| r.purpose.as_deref()),
        Ok(Some(""))
    );
    assert_eq!(
        build_patch_channel_request(ChannelEditField::Purpose, "  Incident coordination  ")
            .as_ref()
            .map(|r| r.purpose.as_deref()),
        Ok(Some("Incident coordination"))
    );
    assert_eq!(
        build_patch_channel_request(
            ChannelEditField::Purpose,
            &"p".repeat(CHANNEL_PURPOSE_MAX_LEN + 1),
        ),
        Err(ChannelValidationError::PurposeTooLong {
            max: CHANNEL_PURPOSE_MAX_LEN,
        })
    );
}

#[test]
fn build_create_channel_request_derives_slug_and_omits_empty_optionals() {
    let team_id = Uuid::from_u128(42);
    let req = build_create_channel_request(CreateChannelDraft {
        team_id,
        kind: ChannelType::Public,
        display_name: "  Café & Ops  ",
        slug_override: None,
        purpose: "   ",
        header: "",
    });
    assert_eq!(
        req,
        Ok(kerm_chat_api::models::channel::CreateChannelRequest {
            team_id,
            name: "cafe-ops".to_owned(),
            display_name: "Café & Ops".to_owned(),
            purpose: None,
            header: None,
            kind: ChannelType::Public,
        })
    );

    let with_override = build_create_channel_request(CreateChannelDraft {
        team_id,
        kind: ChannelType::Private,
        display_name: "Security",
        slug_override: Some("  sec_team-1  "),
        purpose: "  AppSec  ",
        header: "  Runbooks  ",
    });
    assert_eq!(
        with_override,
        Ok(kerm_chat_api::models::channel::CreateChannelRequest {
            team_id,
            name: "sec_team-1".to_owned(),
            display_name: "Security".to_owned(),
            purpose: Some("AppSec".to_owned()),
            header: Some("Runbooks".to_owned()),
            kind: ChannelType::Private,
        })
    );
}

#[test]
fn build_create_channel_request_rejects_invalid_fields() {
    let team_id = Uuid::from_u128(42);
    let base = CreateChannelDraft {
        team_id,
        kind: ChannelType::Public,
        display_name: "Valid",
        slug_override: None,
        purpose: "",
        header: "",
    };
    assert_eq!(
        build_create_channel_request(CreateChannelDraft {
            display_name: "   ",
            ..base
        }),
        Err(ChannelValidationError::EmptyDisplayName)
    );
    assert_eq!(
        build_create_channel_request(CreateChannelDraft {
            display_name: "!!!",
            ..base
        }),
        Err(ChannelValidationError::EmptySlug)
    );
    assert_eq!(
        build_create_channel_request(CreateChannelDraft {
            slug_override: Some("Bad Slug!"),
            ..base
        }),
        Err(ChannelValidationError::InvalidSlugChars)
    );
    let long_purpose = "p".repeat(CHANNEL_PURPOSE_MAX_LEN + 1);
    assert_eq!(
        build_create_channel_request(CreateChannelDraft {
            purpose: &long_purpose,
            ..base
        }),
        Err(ChannelValidationError::PurposeTooLong {
            max: CHANNEL_PURPOSE_MAX_LEN,
        })
    );
    let long_header = "h".repeat(CHANNEL_HEADER_MAX_LEN + 1);
    assert_eq!(
        build_create_channel_request(CreateChannelDraft {
            header: &long_header,
            ..base
        }),
        Err(ChannelValidationError::HeaderTooLong {
            max: CHANNEL_HEADER_MAX_LEN,
        })
    );
}

#[test]
fn build_convert_gm_request_validates_and_slugifies_display_name() {
    let channel_id = Uuid::from_u128(10);
    let team_id = Uuid::from_u128(20);

    assert_eq!(
        build_convert_gm_request(channel_id, team_id, "  Café & Équipe 42  "),
        Ok(kerm_chat_api::models::channel::ConvertGroupMessageRequest {
            channel_id,
            team_id,
            display_name: "Café & Équipe 42".to_owned(),
            name: "cafe-equipe-42".to_owned(),
        })
    );
    assert_eq!(
        build_convert_gm_request(channel_id, team_id, "   "),
        Err(ChannelValidationError::EmptyDisplayName)
    );
    assert_eq!(
        build_convert_gm_request(
            channel_id,
            team_id,
            &"x".repeat(CHANNEL_DISPLAY_NAME_MAX_LEN + 1),
        ),
        Err(ChannelValidationError::DisplayNameTooLong {
            max: CHANNEL_DISPLAY_NAME_MAX_LEN,
        })
    );
    assert_eq!(
        build_convert_gm_request(channel_id, team_id, "!!!"),
        Err(ChannelValidationError::EmptySlug)
    );
}
