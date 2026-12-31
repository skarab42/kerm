use std::collections::{BTreeMap, HashMap};

use kerm_chat_api::models::{
    channel::{Channel, ChannelType, ChannelUnreadSummary},
    post::{EPHEMERAL_POST_TYPE, Post, VOICE_POST_TYPE},
    user::User,
};
use serde_json::json;
use uuid::Uuid;

use super::{
    ForwardBlockReason, ForwardEligibility, ForwardPrivacy, ForwardTarget,
    build_forward_preview_summary, build_forwarded_message, check_forward_eligibility,
    check_forwarded_message_length, filtered_forward_targets,
};
use crate::{
    domain::ChannelEntry,
    validation::{POST_LENGTH_WARNING_REMAINING, PostLengthStatus},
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

fn make_entry(channel: Channel, label: &str) -> ChannelEntry {
    ChannelEntry {
        channel,
        unread: ChannelUnreadSummary::default(),
        label: label.to_owned(),
        peer_status: None,
        muted: false,
    }
}

fn make_post(id: u128, channel_id: u128, message: &str) -> Post {
    Post {
        id: Uuid::from_u128(id),
        channel_id: Uuid::from_u128(channel_id),
        user_id: Uuid::from_u128(99),
        root_id: None,
        original_id: None,
        message: message.to_owned(),
        kind: None,
        create_at: 1_700_000_000_000,
        update_at: None,
        edit_at: None,
        delete_at: None,
        is_pinned: false,
        reply_count: 0,
        last_reply_at: None,
        file_ids: Vec::new(),
        props: BTreeMap::new(),
        metadata: None,
    }
}

fn make_user(id: u128, username: &str, delete_at: u64) -> Result<User, serde_json::Error> {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(id),
        "username": username,
        "delete_at": delete_at,
    }))
}

#[test]
fn eligibility_blocks_ephemeral_system_deleted_missing_workspace_and_dm_gm() {
    let public_ch = make_channel(10, ChannelType::Public, "general", "General");
    let dm_ch = make_channel(11, ChannelType::Direct, "dm", "Alice");
    let gm_ch = make_channel(12, ChannelType::Group, "gm", "Alice, Bob");

    let mut ephemeral = make_post(1, 10, "only you can see this");
    ephemeral.kind = Some(EPHEMERAL_POST_TYPE.to_owned());
    assert_eq!(
        check_forward_eligibility(&ephemeral, Some(&public_ch), "acme"),
        ForwardEligibility::Blocked(ForwardBlockReason::EphemeralPost)
    );

    let mut system = make_post(2, 10, "joined the channel");
    system.kind = Some("system_join_channel".to_owned());
    assert_eq!(
        check_forward_eligibility(&system, Some(&public_ch), "acme"),
        ForwardEligibility::Blocked(ForwardBlockReason::SystemPost)
    );

    let mut deleted = make_post(3, 10, "gone");
    deleted.delete_at = Some(1_700_000_000_123);
    assert_eq!(
        check_forward_eligibility(&deleted, Some(&public_ch), "acme"),
        ForwardEligibility::Blocked(ForwardBlockReason::DeletedPost)
    );

    let normal = make_post(4, 10, "hello");
    assert_eq!(
        check_forward_eligibility(&normal, Some(&public_ch), "   "),
        ForwardEligibility::Blocked(ForwardBlockReason::MissingWorkspace)
    );
    assert_eq!(
        check_forward_eligibility(&normal, None, "acme"),
        ForwardEligibility::Blocked(ForwardBlockReason::ChannelUnavailable)
    );
    assert_eq!(
        check_forward_eligibility(&normal, Some(&dm_ch), "acme"),
        ForwardEligibility::Blocked(ForwardBlockReason::DirectOrGroupChannel)
    );
    assert_eq!(
        check_forward_eligibility(&normal, Some(&gm_ch), "acme"),
        ForwardEligibility::Blocked(ForwardBlockReason::DirectOrGroupChannel)
    );
}

#[test]
fn eligibility_allows_public_and_private_channels_with_expected_privacy_and_permalink() {
    let post = make_post(42, 10, "release notes");
    let public_ch = make_channel(10, ChannelType::Public, "general", "General");
    let expected_url = format!(
        "https://acme.{}/acme/pl/{}",
        kerm_chat_api::hosts::KCHAT_DOMAIN_SUFFIX,
        post.id
    );

    assert_eq!(
        check_forward_eligibility(&post, Some(&public_ch), "acme"),
        ForwardEligibility::Allowed {
            privacy: ForwardPrivacy::Public,
            permalink: expected_url.clone(),
        }
    );

    let private_ch = make_channel(20, ChannelType::Private, "secret-ops", "Secret Ops");
    assert_eq!(
        check_forward_eligibility(&post, Some(&private_ch), "acme"),
        ForwardEligibility::Allowed {
            privacy: ForwardPrivacy::PrivateChannel {
                channel_id: private_ch.id,
                channel_name: "Secret Ops".to_owned(),
            },
            permalink: expected_url.clone(),
        }
    );

    let blank_display = make_channel(21, ChannelType::Private, "fallback-slug", "   ");
    assert_eq!(
        check_forward_eligibility(&post, Some(&blank_display), "acme"),
        ForwardEligibility::Allowed {
            privacy: ForwardPrivacy::PrivateChannel {
                channel_id: blank_display.id,
                channel_name: "fallback-slug".to_owned(),
            },
            permalink: expected_url,
        }
    );
}

#[test]
fn eligibility_blocks_archived_private_but_allows_archived_public() {
    let post = make_post(43, 22, "historical note");
    let expected_url = format!(
        "https://acme.{}/acme/pl/{}",
        kerm_chat_api::hosts::KCHAT_DOMAIN_SUFFIX,
        post.id
    );

    let mut archived_private = make_channel(22, ChannelType::Private, "old-secret", "Old Secret");
    archived_private.delete_at = 1_700_000_000_000;
    assert_eq!(
        check_forward_eligibility(&post, Some(&archived_private), "acme"),
        ForwardEligibility::Blocked(ForwardBlockReason::ArchivedPrivateChannel)
    );

    let mut archived_public = make_channel(23, ChannelType::Public, "old-public", "Old Public");
    archived_public.delete_at = 1_700_000_000_000;
    assert_eq!(
        check_forward_eligibility(&post, Some(&archived_public), "acme"),
        ForwardEligibility::Allowed {
            privacy: ForwardPrivacy::Public,
            permalink: expected_url,
        }
    );
}

#[test]
fn private_channel_privacy_hard_locks_to_active_source_channel() -> Result<(), serde_json::Error> {
    let me_id = Uuid::from_u128(1);
    let priv_ch = make_channel(20, ChannelType::Private, "secret", "Secret");
    let pub_ch = make_channel(10, ChannelType::Public, "general", "General");
    let mut archived_priv = make_channel(21, ChannelType::Private, "old-secret", "Old Secret");
    archived_priv.delete_at = 1_700_000_000_000;

    let entries = vec![
        make_entry(pub_ch, "General"),
        make_entry(priv_ch.clone(), "Secret"),
        make_entry(archived_priv.clone(), "Old Secret"),
    ];
    let users = HashMap::from([(Uuid::from_u128(2), make_user(2, "alice", 0)?)]);

    let privacy = ForwardPrivacy::PrivateChannel {
        channel_id: priv_ch.id,
        channel_name: "Secret".to_owned(),
    };
    let targets = filtered_forward_targets(&privacy, &entries, &users, Some(me_id), "general");
    assert_eq!(targets.len(), 1);
    assert!(matches!(
        targets[0],
        ForwardTarget::ExistingChannel(entry) if entry.channel.id == priv_ch.id
    ));

    let archived_privacy = ForwardPrivacy::PrivateChannel {
        channel_id: archived_priv.id,
        channel_name: "Old Secret".to_owned(),
    };
    assert!(
        filtered_forward_targets(&archived_privacy, &entries, &users, Some(me_id), "").is_empty()
    );
    Ok(())
}

struct PublicTargetFixture {
    me_id: Uuid,
    general_id: Uuid,
    active_dm_id: Uuid,
    gm_id: Uuid,
    new_dm_user_id: Uuid,
    entries: Vec<ChannelEntry>,
    users: HashMap<Uuid, User>,
}

fn public_target_fixture() -> Result<PublicTargetFixture, serde_json::Error> {
    let me_id = Uuid::from_u128(1);
    let active_peer = make_user(2, "alice", 0)?;
    let deactivated_peer = make_user(3, "bob_inactive", 1_700_000_000_000)?;
    let new_dm_user = make_user(4, "charlie", 0)?;
    let deactivated_new_user = make_user(5, "dave_gone", 1_700_000_000_000)?;

    let general = make_channel(10, ChannelType::Public, "general", "General");
    let mut archived = make_channel(11, ChannelType::Public, "archived-room", "Archived Room");
    archived.delete_at = 1_700_000_000_000;
    let active_dm = make_channel(
        12,
        ChannelType::Direct,
        &format!("{me_id}__{}", active_peer.id),
        "",
    );
    let deactivated_dm = make_channel(
        13,
        ChannelType::Direct,
        &format!("{me_id}__{}", deactivated_peer.id),
        "",
    );
    let gm = make_channel(14, ChannelType::Group, "gm-hash", "alice, charlie");

    Ok(PublicTargetFixture {
        me_id,
        general_id: general.id,
        active_dm_id: active_dm.id,
        gm_id: gm.id,
        new_dm_user_id: new_dm_user.id,
        entries: vec![
            make_entry(general, "General"),
            make_entry(archived, "Archived Room"),
            make_entry(active_dm, "alice"),
            make_entry(deactivated_dm, "bob_inactive"),
            make_entry(gm, "alice, charlie"),
        ],
        users: HashMap::from([
            (active_peer.id, active_peer),
            (deactivated_peer.id, deactivated_peer),
            (new_dm_user.id, new_dm_user),
            (deactivated_new_user.id, deactivated_new_user),
        ]),
    })
}

#[test]
fn public_privacy_excludes_archived_and_deactivated_dms() -> Result<(), serde_json::Error> {
    let fx = public_target_fixture()?;
    let all = filtered_forward_targets(
        &ForwardPrivacy::Public,
        &fx.entries,
        &fx.users,
        Some(fx.me_id),
        "",
    );
    let ids: Vec<(bool, Uuid)> = all
        .iter()
        .map(|t| match t {
            ForwardTarget::ExistingChannel(entry) => (true, entry.channel.id),
            ForwardTarget::NewDm(user) => (false, user.id),
        })
        .collect();
    assert_eq!(
        ids,
        vec![
            (true, fx.general_id),
            (true, fx.active_dm_id),
            (true, fx.gm_id),
            (false, fx.new_dm_user_id),
        ]
    );
    Ok(())
}

#[test]
fn public_privacy_fuzzy_ranks_channels_before_new_dms() -> Result<(), serde_json::Error> {
    let fx = public_target_fixture()?;
    let by_query = filtered_forward_targets(
        &ForwardPrivacy::Public,
        &fx.entries,
        &fx.users,
        Some(fx.me_id),
        "@charlie",
    );
    assert_eq!(by_query.len(), 2);
    assert!(matches!(
        by_query[0],
        ForwardTarget::ExistingChannel(entry) if entry.channel.id == fx.gm_id
    ));
    assert!(matches!(
        by_query[1],
        ForwardTarget::NewDm(user) if user.id == fx.new_dm_user_id
    ));

    let only_channel = filtered_forward_targets(
        &ForwardPrivacy::Public,
        &fx.entries,
        &fx.users,
        Some(fx.me_id),
        "#general",
    );
    assert_eq!(only_channel.len(), 1);
    assert!(matches!(
        only_channel[0],
        ForwardTarget::ExistingChannel(entry) if entry.channel.id == fx.general_id
    ));
    Ok(())
}

#[test]
fn public_privacy_keeps_self_dm_forwardable() -> Result<(), serde_json::Error> {
    let me_id = Uuid::from_u128(1);
    let me_user = make_user(1, "me", 1_700_000_000_000)?;
    let self_dm = make_channel(15, ChannelType::Direct, &format!("{me_id}__{me_id}"), "");
    let entries = vec![make_entry(self_dm.clone(), "me (you)")];
    let users = HashMap::from([(me_id, me_user)]);

    let targets =
        filtered_forward_targets(&ForwardPrivacy::Public, &entries, &users, Some(me_id), "");
    assert_eq!(targets.len(), 1);
    assert!(matches!(
        targets[0],
        ForwardTarget::ExistingChannel(entry) if entry.channel.id == self_dm.id
    ));
    Ok(())
}

#[test]
fn message_assembly_and_length_validation_account_for_permalink_and_separator() {
    let permalink =
        "https://acme.kchat.infomaniak.com/acme/pl/00000000-0000-0000-0000-000000000001";
    assert_eq!(build_forwarded_message("", permalink), permalink);
    assert_eq!(build_forwarded_message("  \n\t ", permalink), permalink);
    assert_eq!(
        build_forwarded_message("  FYI check this\nline 2  ", permalink),
        format!("FYI check this\nline 2\n\n{permalink}")
    );

    let short_link = "https://k/pl/1"; // 14 chars
    let max_size = 1000;
    assert_eq!(
        check_forwarded_message_length("short", short_link, max_size),
        PostLengthStatus::Ok
    );

    // "é€" (2 chars) + "\n\n" (2 chars) + short_link (14 chars) = 18 chars.
    assert_eq!(
        check_forwarded_message_length("é€", short_link, 18),
        PostLengthStatus::Warning {
            current: 18,
            max: 18,
            remaining: 0,
        }
    );
    assert_eq!(
        check_forwarded_message_length("é€", short_link, 17),
        PostLengthStatus::Exceeded {
            current: 18,
            max: 17,
            over_by: 1,
        }
    );

    let warn_comment = "a".repeat(max_size - POST_LENGTH_WARNING_REMAINING - 2 - short_link.len());
    assert_eq!(
        check_forwarded_message_length(&warn_comment, short_link, max_size),
        PostLengthStatus::Warning {
            current: max_size - POST_LENGTH_WARNING_REMAINING,
            max: max_size,
            remaining: POST_LENGTH_WARNING_REMAINING,
        }
    );
}

#[test]
fn preview_summary_falls_back_from_message_to_voice_transcript_to_attachment()
-> Result<(), serde_json::Error> {
    let normal = make_post(1, 10, "  Important update  ");
    assert_eq!(build_forward_preview_summary(&normal), "Important update");

    let voice_post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(2),
        "channel_id": Uuid::from_u128(10),
        "user_id": Uuid::from_u128(99),
        "message": "   ",
        "type": VOICE_POST_TYPE,
        "create_at": 1_700_000_000_000_u64,
        "metadata": {
            "files": [{
                "id": "f1",
                "name": "voice.ogg",
                "transcript": {
                    "text": "  Spoken summary  "
                }
            }]
        }
    }))?;
    assert_eq!(build_forward_preview_summary(&voice_post), "Spoken summary");

    let webhook_post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(3),
        "channel_id": Uuid::from_u128(10),
        "user_id": Uuid::from_u128(99),
        "message": "",
        "create_at": 1_700_000_000_000_u64,
        "props": {
            "attachments": [{
                "title": "Build #42 failed"
            }]
        }
    }))?;
    assert_eq!(
        build_forward_preview_summary(&webhook_post),
        "Build #42 failed"
    );

    let empty = make_post(4, 10, "   ");
    assert_eq!(build_forward_preview_summary(&empty), "");
    Ok(())
}

#[test]
fn preview_summary_resolves_message_less_mail_attachment() -> Result<(), serde_json::Error> {
    let mail_post: Post = serde_json::from_value(json!({
        "id": Uuid::from_u128(5),
        "channel_id": Uuid::from_u128(10),
        "user_id": Uuid::from_u128(99),
        "message": "   ",
        "type": kerm_chat_api::models::post::MAIL_ATTACHMENT_POST_TYPE,
        "create_at": 1_700_000_000_000_u64,
        "props": {
            "mail_attachment": {
                "from": "Alice <alice@example.com>",
                "subject": "Q4 Release"
            }
        }
    }))?;
    assert_eq!(
        build_forward_preview_summary(&mail_post),
        "Q4 Release — Alice <alice@example.com>"
    );
    Ok(())
}
