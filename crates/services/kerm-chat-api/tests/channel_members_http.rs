//! Deterministic loopback HTTP tests for `ChatClient` channel membership, group, and guest
//! endpoints.

#[path = "support/http.rs"]
mod http_harness;

use http_harness::{http_json_response, make_client, spawn_single_response_server};
use kerm_chat_api::{
    ApiError, ChannelGroup, PendingGuestInvite, Subdomain, UpdateSchemeRolesRequest,
};
use uuid::Uuid;

#[tokio::test]
async fn get_channel_members_sends_pagination_and_validates_per_page()
-> Result<(), Box<dyn std::error::Error>> {
    let ch_id = Uuid::from_u128(10);
    let user_id = Uuid::from_u128(11);
    let body = format!(
        r#"[{{"channel_id":"{ch_id}","user_id":"{user_id}","roles":"channel_user channel_admin","scheme_user":1,"scheme_admin":1,"scheme_guest":0,"notify_props":[]}}]"#
    );
    let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &body))?;
    let client = make_client(url)?;
    let sub = Subdomain::parse("acme")?;

    let err_zero = client.get_channel_members(&sub, ch_id, 0, 0).await;
    assert!(matches!(
        err_zero,
        Err(ApiError::InvalidInput {
            field: "per_page",
            ..
        })
    ));

    let err_over = client.get_channel_members(&sub, ch_id, 0, 201).await;
    assert!(matches!(
        err_over,
        Err(ApiError::InvalidInput {
            field: "per_page",
            ..
        })
    ));

    let members = client.get_channel_members(&sub, ch_id, 2, 60).await?;
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].user_id, user_id);
    assert!(members[0].is_channel_admin());
    assert!(!members[0].is_guest());

    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        format!("GET /api/v4/channels/{ch_id}/members?page=2&per_page=60 HTTP/1.1")
    );
    assert!(
        req.headers
            .contains("authorization: bearer ik_test_token_42")
    );
    Ok(())
}

#[tokio::test]
async fn remove_channel_member_sends_delete_and_discards_body()
-> Result<(), Box<dyn std::error::Error>> {
    let ch_id = Uuid::from_u128(20);
    let user_id = Uuid::from_u128(21);
    let (url, rx) =
        spawn_single_response_server(http_json_response("200 OK", r#"{"status":"OK"}"#))?;
    let client = make_client(url)?;
    let sub = Subdomain::parse("acme")?;

    client.remove_channel_member(&sub, ch_id, user_id).await?;
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        format!("DELETE /api/v4/channels/{ch_id}/members/{user_id} HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn update_channel_member_scheme_roles_sends_put_payload()
-> Result<(), Box<dyn std::error::Error>> {
    let ch_id = Uuid::from_u128(30);
    let user_id = Uuid::from_u128(31);
    let (url, rx) =
        spawn_single_response_server(http_json_response("200 OK", r#"{"status":"OK"}"#))?;
    let client = make_client(url)?;
    let sub = Subdomain::parse("acme")?;

    let payload = UpdateSchemeRolesRequest {
        scheme_user: true,
        scheme_admin: true,
    };
    client
        .update_channel_member_scheme_roles(&sub, ch_id, user_id, &payload)
        .await?;

    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        format!("PUT /api/v4/channels/{ch_id}/members/{user_id}/schemeRoles HTTP/1.1")
    );
    let sent: serde_json::Value = serde_json::from_str(&req.body)?;
    assert_eq!(
        sent,
        serde_json::json!({ "scheme_user": true, "scheme_admin": true })
    );
    Ok(())
}

#[tokio::test]
async fn list_channel_groups_decodes_bare_array_and_wrapped_object()
-> Result<(), Box<dyn std::error::Error>> {
    let ch_id = Uuid::from_u128(40);
    let sub = Subdomain::parse("acme")?;

    let bare_body = r#"[{"id":"g-1","name":"ops","display_name":"Ops","description":"Infra","member_count":5,"allow_reference":1}]"#;
    let (url, rx) = spawn_single_response_server(http_json_response("200 OK", bare_body))?;
    let client = make_client(url)?;
    let groups = client.list_channel_groups(&sub, ch_id).await?;
    assert_eq!(
        groups,
        vec![ChannelGroup {
            id: "g-1".to_owned(),
            name: "ops".to_owned(),
            display_name: "Ops".to_owned(),
            description: "Infra".to_owned(),
            member_count: 5,
            allow_reference: true,
        }]
    );
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/channels/{ch_id}/groups HTTP/1.1")
    );

    let wrapped_body = r#"{"groups":[{"id":"g-2","name":"dev","display_name":"Dev","member_count":8,"allow_reference":false}],"total_group_count":1}"#;
    let (url2, rx2) = spawn_single_response_server(http_json_response("200 OK", wrapped_body))?;
    let client2 = make_client(url2)?;
    let groups2 = client2.list_channel_groups(&sub, ch_id).await?;
    assert_eq!(groups2.len(), 1);
    assert_eq!(groups2[0].id, "g-2");
    assert!(!groups2[0].allow_reference);
    assert_eq!(
        rx2.recv()?.request_line,
        format!("GET /api/v4/channels/{ch_id}/groups HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn list_channel_guests_returns_users() -> Result<(), Box<dyn std::error::Error>> {
    let ch_id = Uuid::from_u128(50);
    let guest_id = Uuid::from_u128(51);
    let body = format!(
        r#"[{{"id":"{guest_id}","username":"ext.guest","first_name":"Ext","last_name":"Guest","email":"guest@example.com"}}]"#
    );
    let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &body))?;
    let client = make_client(url)?;
    let sub = Subdomain::parse("acme")?;

    let guests = client.list_channel_guests(&sub, ch_id).await?;
    assert_eq!(guests.len(), 1);
    assert_eq!(guests[0].id, guest_id);
    assert_eq!(guests[0].username, "ext.guest");
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/channels/{ch_id}/members/list_guest HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn list_channel_pending_guests_returns_invites() -> Result<(), Box<dyn std::error::Error>> {
    let ch_id = Uuid::from_u128(60);
    let body = format!(
        r#"[{{"id":"inv-42","email":"pending@example.com","first_name":"Sam","last_name":null,"channels":["{ch_id}"]}}]"#
    );
    let (url, rx) = spawn_single_response_server(http_json_response("200 OK", &body))?;
    let client = make_client(url)?;
    let sub = Subdomain::parse("acme")?;

    let invites = client.list_channel_pending_guests(&sub, ch_id).await?;
    assert_eq!(
        invites,
        vec![PendingGuestInvite {
            id: "inv-42".to_owned(),
            email: "pending@example.com".to_owned(),
            first_name: Some("Sam".to_owned()),
            last_name: None,
            created_at: None,
            create_at: 0,
            channels: vec![ch_id],
        }]
    );
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/channels/{ch_id}/members/pending_guest HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn cancel_pending_guest_invite_validates_id_and_sends_delete_body()
-> Result<(), Box<dyn std::error::Error>> {
    let (url, rx) =
        spawn_single_response_server(http_json_response("200 OK", r#"{"status":"OK"}"#))?;
    let client = make_client(url)?;
    let sub = Subdomain::parse("acme")?;

    let blank_err = client.cancel_pending_guest_invite(&sub, "   ").await;
    assert!(matches!(
        blank_err,
        Err(ApiError::InvalidInput {
            field: "invite_id",
            ..
        })
    ));

    client.cancel_pending_guest_invite(&sub, " inv-99 ").await?;
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        "DELETE /api/v4/teams/invites/email HTTP/1.1"
    );
    let sent: serde_json::Value = serde_json::from_str(&req.body)?;
    assert_eq!(sent, serde_json::json!({ "id": "inv-99" }));
    Ok(())
}
