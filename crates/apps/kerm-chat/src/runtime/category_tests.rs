//! Runtime regression tests for FIFO serialization of sidebar category HTTP mutations.

use std::time::Duration;

use kerm_chat_api::{
    Subdomain,
    models::channel::{
        CategorySorting, CreateChannelCategoryRequest, UpdateChannelCategoryRequest,
    },
};
use serde_json::json;
use tokio::time::timeout;
use uuid::Uuid;

use super::{
    RuntimeContext,
    bookmark_tests::Harness,
    category_tasks::{CategoryTask, spawn_category_task},
    draft_tests::{assert_no_next_request, request as next_request},
};
use crate::action::{
    Action, WorkspaceAction,
    params::{
        CategoriesUpdateOrigin, CategoriesUpdateParams, CategoryOrderUpdateParams,
        CategoryUpdateOrigin, CategoryUpdateParams, CreateCategoryParams, DeleteCategoryParams,
        MarkChannelsReadParams, SetShowUnreadSectionParams,
    },
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const WAIT: Duration = Duration::from_secs(3);

fn enqueue_reorder(
    ctx: &mut RuntimeContext,
    subdomain: Subdomain,
    team_id: Uuid,
    order: &[String],
    rollback: &[String],
) {
    spawn_category_task(
        ctx,
        CategoryTask::Reorder(CategoryOrderUpdateParams {
            generation: 1,
            subdomain,
            team_id,
            order: order.to_vec(),
            rollback_order: rollback.to_vec(),
        }),
    );
}

#[tokio::test]
async fn overlapping_category_mutations_execute_strictly_fifo() -> TestResult {
    let mut h = Harness::new().await?;
    let team_id = Uuid::from_u128(701);
    let sub = Subdomain::parse("acme")?;
    let order_path = format!("PUT /api/v4/users/me/teams/{team_id}/channels/categories/order ");
    let first_order = vec!["cat_a".to_owned(), "cat_b".to_owned()];
    let second_order = vec!["cat_b".to_owned(), "cat_a".to_owned()];

    enqueue_reorder(
        &mut h.ctx,
        sub.clone(),
        team_id,
        &first_order,
        &second_order,
    );
    let first_req = next_request(&h.listener).await?;
    assert!(first_req.line.starts_with(&order_path));
    assert_eq!(
        serde_json::from_slice::<Vec<String>>(&first_req.body)?,
        first_order
    );

    enqueue_reorder(&mut h.ctx, sub, team_id, &second_order, &first_order);
    assert_no_next_request(&h.listener, "second category mutation overtook first").await;

    first_req.respond("200 OK", json!(first_order)).await?;
    let second_req = next_request(&h.listener).await?;
    assert!(second_req.line.starts_with(&order_path));
    assert_eq!(
        serde_json::from_slice::<Vec<String>>(&second_req.body)?,
        second_order
    );
    second_req.respond("200 OK", json!(second_order)).await?;

    for expected in [first_order, second_order] {
        let action = timeout(WAIT, h.rx.recv())
            .await?
            .ok_or("missing CategoryOrderUpdated")?;
        assert!(matches!(
            action,
            Action::Workspace(WorkspaceAction::CategoryOrderUpdated { order, .. }) if order == expected
        ));
    }
    Ok(())
}

fn sample_update_req(id: &str, team_id: Uuid) -> UpdateChannelCategoryRequest {
    UpdateChannelCategoryRequest {
        id: id.to_owned(),
        user_id: Uuid::from_u128(703),
        team_id,
        kind: "custom".to_owned(),
        display_name: "Ops".to_owned(),
        sorting: CategorySorting::Default,
        muted: false,
        collapsed: true,
        channel_ids: Vec::new(),
    }
}

fn sample_single_task(sub: Subdomain, team_id: Uuid) -> CategoryTask {
    CategoryTask::UpdateOne(CategoryUpdateParams {
        generation: 1,
        subdomain: sub,
        team_id,
        category: sample_update_req("cat_ops", team_id),
        rollback_collapsed: Some(false),
        rollback_display_name: None,
        rollback_sorting: None,
        origin: CategoryUpdateOrigin::Collapse,
    })
}

fn sample_batch_task(sub: Subdomain, team_id: Uuid) -> CategoryTask {
    CategoryTask::UpdateMany(CategoriesUpdateParams {
        generation: 1,
        subdomain: sub,
        team_id,
        categories: vec![sample_update_req("cat_ops", team_id)],
        rollback_categories: Vec::new(),
        origin: CategoriesUpdateOrigin::FavoriteToggle {
            channel_id: Uuid::from_u128(702),
            favorited: true,
        },
    })
}

#[tokio::test]
async fn update_one_category_blocks_subsequent_batch_update_fifo() -> TestResult {
    let mut h = Harness::new().await?;
    let team_id = Uuid::from_u128(701);
    let sub = Subdomain::parse("acme")?;
    let single_path = format!("PUT /api/v4/users/me/teams/{team_id}/channels/categories/cat_ops ");
    let batch_path = format!("PUT /api/v4/users/me/teams/{team_id}/channels/categories ");

    spawn_category_task(&mut h.ctx, sample_single_task(sub.clone(), team_id));
    let first_req = next_request(&h.listener).await?;
    assert!(first_req.line.starts_with(&single_path));

    spawn_category_task(&mut h.ctx, sample_batch_task(sub, team_id));
    assert_no_next_request(&h.listener, "batch update overtook in-flight single update").await;

    let cat_json =
        json!({"id": "cat_ops", "type": "custom", "display_name": "Ops", "collapsed": true});
    first_req.respond("200 OK", cat_json).await?;
    let second_req = next_request(&h.listener).await?;
    assert!(second_req.line.starts_with(&batch_path));
    // Real kChat batch PUT returns partial `{id, sorting, channel_ids}` records.
    let ch_id = Uuid::from_u128(702);
    let batch_resp = json!([{"id": "cat_ops", "sorting": null, "channel_ids": [ch_id]}]);
    second_req.respond("200 OK", batch_resp).await?;

    let first_act = timeout(WAIT, h.rx.recv())
        .await?
        .ok_or("missing CategoryUpdated")?;
    let second_act = timeout(WAIT, h.rx.recv())
        .await?
        .ok_or("missing CategoriesUpdated")?;
    assert!(matches!(
        first_act,
        Action::Workspace(WorkspaceAction::CategoryUpdated { .. })
    ));
    assert!(matches!(
        second_act,
        Action::Workspace(WorkspaceAction::CategoriesUpdated { ref categories, .. })
            if categories.len() == 1
                && categories[0].id == "cat_ops"
                && categories[0].sorting.is_none()
                && categories[0].channel_ids == vec![ch_id]
    ));
    Ok(())
}

fn sample_create_task(sub: Subdomain, team_id: Uuid) -> CategoryTask {
    let user_id = Uuid::from_u128(703);
    CategoryTask::Create(CreateCategoryParams {
        generation: 1,
        subdomain: sub,
        team_id,
        request: CreateChannelCategoryRequest::custom(user_id, team_id, "Infra", Vec::new()),
        from_modal: true,
        quota_limit: Some(2),
    })
}

fn sample_delete_task(sub: Subdomain, team_id: Uuid) -> CategoryTask {
    CategoryTask::Delete(DeleteCategoryParams {
        generation: 1,
        subdomain: sub,
        team_id,
        category_id: "cat_1".to_owned(),
        display_name: "Ops".to_owned(),
        rollback_categories: Vec::new(),
        rollback_order: Vec::new(),
    })
}

#[tokio::test]
async fn create_and_delete_category_share_fifo_queue_and_map_quota_errors() -> TestResult {
    let mut h = Harness::new().await?;
    let team_id = Uuid::from_u128(701);
    let sub = Subdomain::parse("acme")?;
    let create_path = format!("POST /api/v4/users/me/teams/{team_id}/channels/categories ");
    let delete_path = format!("DELETE /api/v4/users/me/teams/{team_id}/channels/categories/cat_1 ");

    spawn_category_task(&mut h.ctx, sample_create_task(sub.clone(), team_id));
    let first_req = next_request(&h.listener).await?;
    assert!(first_req.line.starts_with(&create_path));

    spawn_category_task(&mut h.ctx, sample_delete_task(sub, team_id));
    assert_no_next_request(&h.listener, "delete overtook in-flight create").await;

    first_req
        .respond("409 Conflict", json!({"message": "limit exceeded"}))
        .await?;
    let second_req = next_request(&h.listener).await?;
    assert!(second_req.line.starts_with(&delete_path));
    second_req
        .respond("200 OK", json!({"status": "OK"}))
        .await?;

    let first_act = timeout(WAIT, h.rx.recv())
        .await?
        .ok_or("missing CategoryCreateFailed")?;
    let second_act = timeout(WAIT, h.rx.recv())
        .await?
        .ok_or("missing CategoryDeleted")?;
    assert!(matches!(
        first_act,
        Action::Workspace(WorkspaceAction::CategoryCreateFailed {
            from_modal: true,
            message,
            ..
        }) if message.contains('2')
    ));
    assert!(matches!(
        second_act,
        Action::Workspace(WorkspaceAction::CategoryDeleted { category_id, .. })
            if category_id == "cat_1"
    ));
    Ok(())
}

#[tokio::test]
async fn show_unread_section_shares_fifo_queue_with_category_mutations() -> TestResult {
    let mut h = Harness::new().await?;
    let team_id = Uuid::from_u128(701);
    let sub = Subdomain::parse("acme")?;
    let single_path = format!("PUT /api/v4/users/me/teams/{team_id}/channels/categories/cat_ops ");

    spawn_category_task(&mut h.ctx, sample_single_task(sub.clone(), team_id));
    let first_req = next_request(&h.listener).await?;
    assert!(first_req.line.starts_with(&single_path));

    spawn_category_task(
        &mut h.ctx,
        CategoryTask::SetShowUnreadSection(SetShowUnreadSectionParams {
            generation: 1,
            subdomain: sub,
            team_id,
            user_id: Uuid::from_u128(703),
            enabled: true,
            previous: false,
        }),
    );
    assert_no_next_request(
        &h.listener,
        "show_unread_section update overtook in-flight category mutation",
    )
    .await;

    let cat_json =
        json!({"id": "cat_ops", "type": "custom", "display_name": "Ops", "collapsed": true});
    first_req.respond("200 OK", cat_json).await?;
    let pref_req = next_request(&h.listener).await?;
    assert!(
        pref_req
            .line
            .starts_with("PUT /api/v4/users/me/preferences ")
    );
    pref_req.respond("200 OK", json!({"status": "OK"})).await?;

    let first_act = timeout(WAIT, h.rx.recv())
        .await?
        .ok_or("missing CategoryUpdated")?;
    let second_act = timeout(WAIT, h.rx.recv())
        .await?
        .ok_or("missing ShowUnreadSectionUpdated")?;
    assert!(matches!(
        first_act,
        Action::Workspace(WorkspaceAction::CategoryUpdated { .. })
    ));
    assert!(matches!(
        second_act,
        Action::Workspace(WorkspaceAction::ShowUnreadSectionUpdated { enabled: true, .. })
    ));
    Ok(())
}

#[tokio::test]
async fn mark_channels_read_hits_batch_endpoint_and_emits_action() -> TestResult {
    let mut h = Harness::new().await?;
    let ch1 = Uuid::from_u128(801);
    super::mark_all_read_task::spawn_mark_channels_read(
        &h.ctx,
        MarkChannelsReadParams {
            generation: 1,
            subdomain: Subdomain::parse("acme")?,
            category_title: "Channels".to_owned(),
            channel_ids: vec![ch1],
        },
    );
    let mark_req = next_request(&h.listener).await?;
    assert!(
        mark_req
            .line
            .starts_with("POST /api/v4/channels/members/me/mark_read ")
    );
    mark_req
        .respond(
            "200 OK",
            json!({"status": "OK", "last_viewed_at_times": {}}),
        )
        .await?;
    let mark_act = timeout(WAIT, h.rx.recv())
        .await?
        .ok_or("missing ChannelsMarkedRead")?;
    assert!(matches!(
        mark_act,
        Action::Workspace(WorkspaceAction::ChannelsMarkedRead { channel_ids, .. })
            if channel_ids == vec![ch1]
    ));
    Ok(())
}
