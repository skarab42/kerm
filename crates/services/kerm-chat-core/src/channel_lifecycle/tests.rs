use std::collections::HashSet;

use kerm_chat_api::models::channel::{Channel, ChannelType};
use uuid::Uuid;

use super::{
    BrowseChannelFilter, CHANNEL_DISPLAY_NAME_MAX_LEN, CHANNEL_HEADER_MAX_LEN,
    CHANNEL_NAME_MAX_LEN, CHANNEL_PURPOSE_MAX_LEN, ChannelValidationError, filter_browsed_channels,
    filtered_unjoined_public_channels, is_lifecycle_manageable_channel, slugify_channel_name,
    toggled_channel_privacy, validate_channel_display_name, validate_channel_header,
    validate_channel_purpose, validate_channel_slug,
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
