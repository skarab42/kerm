//! Deterministic loopback HTTP tests for `ChatClient` request encoding and error decoding.

#[path = "support/http.rs"]
mod http_harness;

use http_harness::{http_json_response, make_client, spawn_single_response_server};
use kerm_chat_api::{
    ApiError, ChannelPostsQuery, PostPageCursor, Subdomain, models::post::CreatePostRequest,
};
use url::Url;
use uuid::Uuid;

fn json_ok_response(body: &str) -> String {
    http_json_response("200 OK", body)
}

#[tokio::test]
async fn sends_bearer_header_and_query_params_on_list_servers()
-> Result<(), Box<dyn std::error::Error>> {
    let response =
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n[]";
    let (url, rx) = spawn_single_response_server(response)?;
    let client = make_client(url)?;

    let servers = client.list_servers().await?;
    assert!(servers.is_empty());

    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        "GET /api/v4/users/me/servers?user=true&status=true HTTP/1.1"
    );
    assert!(
        req.headers
            .contains("authorization: bearer ik_test_token_42")
    );
    Ok(())
}

#[tokio::test]
async fn encodes_broadcasting_auth_as_form_urlencoded() -> Result<(), Box<dyn std::error::Error>> {
    let body = r#"{"auth":"key:sig"}"#;
    let response = Box::leak(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_boxed_str(),
    );
    let (url, rx) = spawn_single_response_server(response)?;
    let client = make_client(url)?;
    let sub = Subdomain::parse("acme")?;

    let auth = client
        .authorize_broadcasting_channel(&sub, "123.456", "private-team.abc")
        .await?;
    assert_eq!(auth.auth, "key:sig");

    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /broadcasting/auth HTTP/1.1");
    assert!(
        req.headers
            .contains("content-type: application/x-www-form-urlencoded")
    );
    assert!(req.body.contains("socket_id=123.456"));
    assert!(req.body.contains("channel_name=private-team.abc"));
    Ok(())
}

#[tokio::test]
async fn parses_infomaniak_and_mattermost_unauthorized_bodies()
-> Result<(), Box<dyn std::error::Error>> {
    let ik_body =
        r#"{"result":"error","error":{"code":"not_authorized","description":"Token expired"}}"#;
    let ik_resp = Box::leak(
        format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{ik_body}",
            ik_body.len()
        )
        .into_boxed_str(),
    );
    let (url, _) = spawn_single_response_server(ik_resp)?;
    let err = make_client(url)?.list_servers().await.err();
    assert!(matches!(
        err,
        Some(ApiError::Unauthorized {
            code: Some(ref c),
            reason: Some(ref r),
        }) if c == "not_authorized" && r == "Token expired"
    ));

    let mm_body = r#"{"id":"api.context.permissions.app_error","message":"Missing scope"}"#;
    let mm_resp = Box::leak(
        format!(
            "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{mm_body}",
            mm_body.len()
        )
        .into_boxed_str(),
    );
    let (url, _) = spawn_single_response_server(mm_resp)?;
    let err = make_client(url)?.list_servers().await.err();
    assert!(matches!(
        err,
        Some(ApiError::Forbidden {
            code: Some(ref c),
            reason: Some(ref r),
        }) if c == "api.context.permissions.app_error" && r == "Missing scope"
    ));
    Ok(())
}

#[tokio::test]
async fn parses_rate_limit_retry_after_and_rejects_redirects()
-> Result<(), Box<dyn std::error::Error>> {
    let rate_resp =
        "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 17\r\nContent-Length: 0\r\n\r\n";
    let (url, _) = spawn_single_response_server(rate_resp)?;
    let err = make_client(url)?.list_servers().await.err();
    assert!(matches!(
        err,
        Some(ApiError::RateLimited {
            retry_after_secs: Some(17)
        })
    ));

    let redirect_resp = "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://example.invalid/steal\r\nContent-Length: 0\r\n\r\n";
    let (url, _) = spawn_single_response_server(redirect_resp)?;
    let err = make_client(url)?.list_servers().await.err();
    assert!(matches!(
        err,
        Some(ApiError::HttpStatus { status: 307, .. })
    ));
    Ok(())
}

#[tokio::test]
async fn validates_inputs_and_short_circuits_empty_batch_queries()
-> Result<(), Box<dyn std::error::Error>> {
    let url = Url::parse("http://127.0.0.1:1")?;
    let client = make_client(url)?;
    let sub = Subdomain::parse("acme")?;

    assert!(client.get_users_by_ids(&sub, &[]).await?.is_empty());
    assert_eq!(
        client.get_user_statuses_by_ids(&sub, &[]).await?,
        Vec::new()
    );

    let empty_post = CreatePostRequest {
        channel_id: Uuid::nil(),
        message: "   ".to_owned(),
        root_id: None,
        file_ids: Vec::new(),
        metadata: None,
    };
    assert!(matches!(
        client.create_post(&sub, &empty_post).await,
        Err(ApiError::InvalidInput {
            field: "message",
            ..
        })
    ));

    let bad_query = ChannelPostsQuery {
        cursor: PostPageCursor::Latest,
        per_page: Some(0),
    };
    assert!(matches!(
        client
            .list_channel_posts(&sub, Uuid::nil(), &bad_query)
            .await,
        Err(ApiError::InvalidInput {
            field: "per_page",
            ..
        })
    ));
    Ok(())
}

#[tokio::test]
async fn workspace_get_endpoints_encode_expected_paths() -> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(0x1111_2222_3333_4444_5555_6666_7777_8888);

    let me_body =
        format!(r#"{{"id":"{team_id}","user_id":42,"username":"alice","email":"a@b.c"}}"#);
    let (url, rx) = spawn_single_response_server(json_ok_response(&me_body))?;
    let me = make_client(url)?.get_me(&sub).await?;
    assert_eq!(me.username, "alice");
    assert_eq!(rx.recv()?.request_line, "GET /api/v4/users/me HTTP/1.1");

    let (url, rx) = spawn_single_response_server(json_ok_response("[]"))?;
    assert_eq!(make_client(url)?.list_team_unreads(&sub).await?, Vec::new());
    assert_eq!(
        rx.recv()?.request_line,
        "GET /api/v4/users/me/teams/unread HTTP/1.1"
    );

    let (url, rx) = spawn_single_response_server(json_ok_response("[]"))?;
    assert_eq!(
        make_client(url)?.list_team_channels(&sub, team_id).await?,
        []
    );
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/users/me/teams/{team_id}/channels HTTP/1.1")
    );

    let (url, rx) = spawn_single_response_server(json_ok_response("[]"))?;
    assert!(
        make_client(url)?
            .list_channel_members(&sub, team_id)
            .await?
            .is_empty()
    );
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/users/me/teams/{team_id}/channels/members HTTP/1.1")
    );

    let (url, rx) =
        spawn_single_response_server(json_ok_response(r#"{"order":[],"categories":[]}"#))?;
    let cats = make_client(url)?
        .list_channel_categories(&sub, team_id)
        .await?;
    assert_eq!(cats.categories, Vec::new());
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/users/me/teams/{team_id}/channels/categories HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn list_channel_posts_and_batch_user_endpoints_encode_queries_and_bodies()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let channel_id = Uuid::from_u128(1);
    let before_id = Uuid::from_u128(2);
    let user_id = Uuid::from_u128(3);

    let (url, rx) = spawn_single_response_server(json_ok_response(
        r#"{"order":[],"posts":{},"next_post_id":"","prev_post_id":"","has_next":false}"#,
    ))?;
    let query = ChannelPostsQuery {
        cursor: PostPageCursor::Before(before_id),
        per_page: Some(50),
    };
    let list = make_client(url)?
        .list_channel_posts(&sub, channel_id, &query)
        .await?;
    assert_eq!(list.order, Vec::<Uuid>::new());
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/channels/{channel_id}/posts?before={before_id}&per_page=50 HTTP/1.1")
    );

    let (url, rx) = spawn_single_response_server(json_ok_response("[]"))?;
    assert!(
        make_client(url)?
            .get_users_by_ids(&sub, &[user_id])
            .await?
            .is_empty()
    );
    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /api/v4/users/ids HTTP/1.1");
    assert_eq!(req.body, format!(r#"["{user_id}"]"#));

    let (url, rx) = spawn_single_response_server(json_ok_response("[]"))?;
    assert_eq!(
        make_client(url)?
            .get_user_statuses_by_ids(&sub, &[user_id])
            .await?,
        Vec::new()
    );
    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /api/v4/users/status/ids HTTP/1.1");
    assert_eq!(req.body, format!(r#"["{user_id}"]"#));
    Ok(())
}

#[tokio::test]
async fn list_channel_posts_encodes_all_post_page_cursor_variants()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let channel_id = Uuid::from_u128(1);
    let before_id = Uuid::from_u128(2);
    let after_id = Uuid::from_u128(4);
    let around_id = Uuid::from_u128(5);

    for (cursor, expected_query) in [
        (PostPageCursor::Latest, "per_page=50".to_owned()),
        (
            PostPageCursor::Before(before_id),
            format!("before={before_id}&per_page=50"),
        ),
        (
            PostPageCursor::After(after_id),
            format!("after={after_id}&per_page=50"),
        ),
        (
            PostPageCursor::Around(around_id),
            format!("around={around_id}&per_page=50"),
        ),
    ] {
        let (url, rx) = spawn_single_response_server(json_ok_response(
            r#"{"order":[],"posts":{},"next_post_id":"","prev_post_id":"","has_next":false}"#,
        ))?;
        let query = ChannelPostsQuery {
            cursor,
            per_page: Some(50),
        };
        let _ = make_client(url)?
            .list_channel_posts(&sub, channel_id, &query)
            .await?;
        assert_eq!(
            rx.recv()?.request_line,
            format!("GET /api/v4/channels/{channel_id}/posts?{expected_query} HTTP/1.1")
        );
    }
    Ok(())
}

#[tokio::test]
async fn create_post_and_view_channel_omit_none_optional_fields()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let channel_id = Uuid::from_u128(10);
    let post_id = Uuid::from_u128(11);
    let user_id = Uuid::from_u128(12);

    let post_resp = format!(
        r#"{{"id":"{post_id}","channel_id":"{channel_id}","user_id":"{user_id}","message":"hello","create_at":1700000000000}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&post_resp))?;
    let created = make_client(url)?
        .create_post(
            &sub,
            &CreatePostRequest {
                channel_id,
                message: "hello".to_owned(),
                root_id: None,
                file_ids: Vec::new(),
                metadata: None,
            },
        )
        .await?;
    assert_eq!(created.id, post_id);
    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /api/v4/posts HTTP/1.1");
    assert!(!req.body.contains("root_id"));

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    let viewed = make_client(url)?
        .view_channel(&sub, channel_id, None)
        .await?;
    assert_eq!(viewed.status, "OK");
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        "POST /api/v4/channels/members/me/view HTTP/1.1"
    );
    assert!(!req.body.contains("prev_channel_id"));
    assert!(req.body.contains(&channel_id.to_string()));
    Ok(())
}

#[tokio::test]
async fn decodes_json_errors_and_truncates_long_http_500_bodies()
-> Result<(), Box<dyn std::error::Error>> {
    let (url, _) = spawn_single_response_server(json_ok_response("not-json"))?;
    let err = make_client(url)?.list_servers().await.err();
    assert!(matches!(err, Some(ApiError::Decode(_))));

    let long_body = "x".repeat(400);
    let resp = format!(
        "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\r\n{long_body}",
        long_body.len()
    );
    let (url, _) = spawn_single_response_server(resp)?;
    let err = make_client(url)?.list_servers().await.err();
    assert!(matches!(
        err,
        Some(ApiError::HttpStatus { status: 500, ref message }) if message.len() == 256
    ));
    Ok(())
}

#[tokio::test]
async fn patch_and_delete_post_encode_expected_requests() -> Result<(), Box<dyn std::error::Error>>
{
    use kerm_chat_api::models::post::PatchPostRequest;

    let sub = Subdomain::parse("acme")?;
    let channel_id = Uuid::from_u128(10);
    let post_id = Uuid::from_u128(11);
    let user_id = Uuid::from_u128(12);

    let patched_resp = format!(
        r#"{{"id":"{post_id}","channel_id":"{channel_id}","user_id":"{user_id}","message":"updated","create_at":1700000000000,"edit_at":1700000005000}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&patched_resp))?;
    let patched = make_client(url)?
        .patch_post(
            &sub,
            post_id,
            &PatchPostRequest {
                message: "updated".to_owned(),
            },
        )
        .await?;
    assert_eq!(patched.message, "updated");
    assert_eq!(patched.edit_at, Some(1_700_000_005_000));
    assert_eq!(
        rx.recv()?.request_line,
        format!("PUT /api/v4/posts/{post_id}/patch HTTP/1.1")
    );

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    assert_eq!(
        make_client(url)?.delete_post(&sub, post_id).await?.status,
        "OK"
    );
    assert_eq!(
        rx.recv()?.request_line,
        format!("DELETE /api/v4/posts/{post_id} HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn add_and_remove_reaction_encode_expected_requests() -> Result<(), Box<dyn std::error::Error>>
{
    use kerm_chat_api::models::post::AddReactionRequest;

    let sub = Subdomain::parse("acme")?;
    let post_id = Uuid::from_u128(11);
    let user_id = Uuid::from_u128(12);

    let react_resp = format!(
        r#"{{"user_id":"{user_id}","post_id":"{post_id}","emoji_name":"+1","create_at":1700000009000}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&react_resp))?;
    let added = make_client(url)?
        .add_reaction(
            &sub,
            &AddReactionRequest {
                user_id,
                post_id,
                emoji_name: "+1".to_owned(),
            },
        )
        .await?;
    assert_eq!(added.emoji_name, "+1");
    assert_eq!(rx.recv()?.request_line, "POST /api/v4/reactions HTTP/1.1");

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    assert_eq!(
        make_client(url)?
            .remove_reaction(&sub, post_id, "+1")
            .await?
            .status,
        "OK"
    );
    assert_eq!(
        rx.recv()?.request_line,
        format!("DELETE /api/v4/users/me/posts/{post_id}/reactions/+1 HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn get_post_thread_and_mark_thread_read_encode_expected_requests()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::ThreadPostsQuery;

    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(20);
    let post_id = Uuid::from_u128(21);
    let from_id = Uuid::from_u128(22);

    let (url, rx) = spawn_single_response_server(json_ok_response(
        r#"{"order":[],"posts":{},"next_post_id":"","prev_post_id":"","has_next":false}"#,
    ))?;
    let thread = make_client(url)?
        .get_post_thread(
            &sub,
            post_id,
            &ThreadPostsQuery {
                from_post: Some(from_id),
                per_page: Some(50),
                direction: Some("up"),
            },
        )
        .await?;
    assert_eq!(thread.order, Vec::<Uuid>::new());
    assert_eq!(
        rx.recv()?.request_line,
        format!(
            "GET /api/v4/posts/{post_id}/thread?perPage=50&fromPost={from_id}&direction=up HTTP/1.1"
        )
    );

    // Simulates Infomaniak's PHP empty-string placeholders inside `post.metadata`.
    let read_resp = format!(
        r#"{{"id":"{post_id}","reply_count":1,"post":{{"id":"{post_id}","metadata":{{"embeds":"","files":"","reactions":""}}}}}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&read_resp))?;
    make_client(url)?
        .mark_thread_read(&sub, team_id, post_id, 1_700_000_010_000)
        .await?;
    assert_eq!(
        rx.recv()?.request_line,
        format!(
            "PUT /api/v4/users/me/teams/{team_id}/threads/{post_id}/read/1700000010000 HTTP/1.1"
        )
    );
    Ok(())
}

#[tokio::test]
async fn list_unread_threads_encodes_query_and_tolerates_php_metadata()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(20);
    let post_id = Uuid::from_u128(21);
    let user_id = Uuid::from_u128(22);

    let unread_resp = format!(
        r#"{{"total":1,"total_unread_threads":1,"total_unread_mentions":0,"threads":[{{"id":"{post_id}","reply_count":2,"last_reply_at":2000,"last_viewed_at":1000,"unread_replies":1,"unread_mentions":0,"post":{{"id":"{post_id}","channel_id":"{team_id}","user_id":"{user_id}","message":"hello thread","create_at":1000,"metadata":{{"embeds":""}}}}}}]}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&unread_resp))?;
    let unread = make_client(url)?
        .list_unread_threads(&sub, team_id, Some(25))
        .await?;
    assert_eq!(unread.threads.len(), 1);
    assert_eq!(unread.threads[0].unread_replies, 1);
    assert_eq!(
        rx.recv()?.request_line,
        format!(
            "GET /api/v4/users/me/teams/{team_id}/threads?extended=true&unread=true&per_page=25 HTTP/1.1"
        )
    );
    Ok(())
}

#[tokio::test]
async fn list_threads_encodes_all_unread_per_page_and_before_cursor()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::ThreadListQuery;

    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(20);
    let before_id = Uuid::from_u128(99);
    let empty_resp =
        r#"{"total":0,"total_unread_threads":0,"total_unread_mentions":0,"threads":[]}"#;

    let (url, rx) = spawn_single_response_server(json_ok_response(empty_resp))?;
    let query = ThreadListQuery::all().per_page(30).before(before_id);
    let res = make_client(url)?
        .list_threads(&sub, team_id, &query)
        .await?;
    assert_eq!(res.threads, Vec::new());
    assert_eq!(
        rx.recv()?.request_line,
        format!(
            "GET /api/v4/users/me/teams/{team_id}/threads?extended=true&per_page=30&before={before_id} HTTP/1.1"
        )
    );

    let (url, rx) = spawn_single_response_server(json_ok_response(empty_resp))?;
    let query = ThreadListQuery::unread().per_page(15);
    make_client(url)?
        .list_threads(&sub, team_id, &query)
        .await?;
    assert_eq!(
        rx.recv()?.request_line,
        format!(
            "GET /api/v4/users/me/teams/{team_id}/threads?extended=true&unread=true&per_page=15 HTTP/1.1"
        )
    );
    Ok(())
}

#[tokio::test]
async fn thread_mutations_encode_expected_requests_and_tolerate_php_quirks()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(20);
    let thread_id = Uuid::from_u128(21);
    let post_id = Uuid::from_u128(22);

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?
        .mark_all_threads_read(&sub, team_id)
        .await?;
    assert_eq!(
        rx.recv()?.request_line,
        format!("PUT /api/v4/users/me/teams/{team_id}/threads/read HTTP/1.1")
    );

    let php_quirk_body =
        format!(r#"{{"id":"{thread_id}","post":{{"id":"{post_id}","metadata":{{"embeds":""}}}}}}"#);
    let (url, rx) = spawn_single_response_server(json_ok_response(&php_quirk_body))?;
    make_client(url)?
        .mark_thread_unread(&sub, team_id, thread_id, post_id)
        .await?;
    assert_eq!(
        rx.recv()?.request_line,
        format!(
            "POST /api/v4/users/me/teams/{team_id}/threads/{thread_id}/set_unread/{post_id} HTTP/1.1"
        )
    );

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?
        .set_thread_following(&sub, team_id, thread_id, true)
        .await?;
    assert_eq!(
        rx.recv()?.request_line,
        format!("PUT /api/v4/users/me/teams/{team_id}/threads/{thread_id}/following HTTP/1.1")
    );

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?
        .set_thread_following(&sub, team_id, thread_id, false)
        .await?;
    assert_eq!(
        rx.recv()?.request_line,
        format!("DELETE /api/v4/users/me/teams/{team_id}/threads/{thread_id}/following HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn set_and_clear_custom_status_encode_expected_requests()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::models::user::CustomStatus;

    let sub = Subdomain::parse("acme")?;
    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    let status = CustomStatus {
        emoji: "rocket".to_owned(),
        text: "Deep work".to_owned(),
    };
    assert_eq!(
        make_client(url)?
            .set_custom_status(&sub, &status)
            .await?
            .status,
        "OK"
    );
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        "PUT /api/v4/users/me/status/custom HTTP/1.1"
    );
    assert!(req.body.contains("rocket"));
    assert!(req.body.contains("Deep work"));

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    assert_eq!(
        make_client(url)?.clear_custom_status(&sub).await?.status,
        "OK"
    );
    assert_eq!(
        rx.recv()?.request_line,
        "DELETE /api/v4/users/me/status/custom HTTP/1.1"
    );
    Ok(())
}

#[tokio::test]
async fn upload_file_and_create_post_with_file_ids_encode_expected_requests()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let channel_id = Uuid::from_u128(10);
    let post_id = Uuid::from_u128(11);
    let user_id = Uuid::from_u128(12);

    let upload_resp = r#"{"file_infos":[{"id":"file-1","name":"hello.txt","size":5,"mime_type":"text/plain"}],"client_ids":[]}"#;
    let (url, rx) = spawn_single_response_server(json_ok_response(upload_resp))?;
    let uploaded = make_client(url)?
        .upload_file(&sub, channel_id, "hello.txt", b"hello".to_vec())
        .await?;
    assert_eq!(uploaded.file_infos.len(), 1);
    assert_eq!(uploaded.file_infos[0].id, "file-1");
    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /api/v4/files HTTP/1.1");
    assert!(req.body.contains("hello.txt"));
    assert!(req.body.contains(&channel_id.to_string()));

    let post_resp = format!(
        r#"{{"id":"{post_id}","channel_id":"{channel_id}","user_id":"{user_id}","message":"","create_at":1,"file_ids":["file-1"]}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&post_resp))?;
    let post = make_client(url)?
        .create_post(
            &sub,
            &CreatePostRequest {
                channel_id,
                message: String::new(),
                root_id: None,
                file_ids: vec!["file-1".to_owned()],
                metadata: None,
            },
        )
        .await?;
    assert_eq!(post.file_ids, vec!["file-1"]);
    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /api/v4/posts HTTP/1.1");
    assert!(req.body.contains(r#""file_ids":["file-1"]"#));
    Ok(())
}

#[tokio::test]
async fn download_file_fetches_raw_bytes_and_rejects_traversal()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let body = "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: 5\r\nConnection: close\r\n\r\nPNG42";
    let (url, rx) = spawn_single_response_server(body.to_owned())?;
    let client = make_client(url)?;

    let bytes = client.download_file(&sub, "file-123").await?;
    assert_eq!(bytes, b"PNG42");
    assert_eq!(
        rx.recv()?.request_line,
        "GET /api/v4/files/file-123 HTTP/1.1"
    );

    assert!(matches!(
        client.download_file(&sub, "../secret").await,
        Err(ApiError::InvalidInput {
            field: "file_id",
            ..
        })
    ));

    let emoji_resp = r#"[{"id":"em-1","name":"partyparrot"}]"#;
    let (url, rx) = spawn_single_response_server(json_ok_response(emoji_resp))?;
    let emojis = make_client(url)?.list_custom_emojis(&sub, 0, 200).await?;
    assert_eq!(emojis.len(), 1);
    assert_eq!(emojis[0].name, "partyparrot");
    assert_eq!(
        rx.recv()?.request_line,
        "GET /api/v4/emoji?page=0&per_page=200 HTTP/1.1"
    );
    Ok(())
}

#[tokio::test]
async fn download_file_prefix_and_size_limit_enforce_bounds()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;

    let prefix_resp = "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: 10\r\nConnection: close\r\n\r\n0123456789";
    let (url, rx) = spawn_single_response_server(prefix_resp)?;
    let prefix = make_client(url)?
        .download_file_prefix(&sub, "f1", 4)
        .await?;
    assert_eq!(prefix, b"0123");
    assert_eq!(rx.recv()?.request_line, "GET /api/v4/files/f1 HTTP/1.1");

    let oversized_resp = "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: 104857601\r\nConnection: close\r\n\r\n";
    let (url, _) = spawn_single_response_server(oversized_resp)?;
    assert!(matches!(
        make_client(url)?.download_file(&sub, "huge").await,
        Err(ApiError::InvalidInput {
            field: "response",
            ..
        })
    ));
    Ok(())
}

#[tokio::test]
async fn get_and_update_my_status_encode_expected_requests()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::models::user::{PresenceState, UpdateUserStatusRequest};

    let sub = Subdomain::parse("acme")?;
    let user_id = Uuid::from_u128(33);

    let get_resp = format!(
        r#"{{"user_id":"{user_id}","status":"online","manual":false,"last_activity_at":1700000000000}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&get_resp))?;
    let status = make_client(url)?.get_my_status(&sub).await?;
    assert_eq!(status.user_id, user_id);
    assert_eq!(status.status, PresenceState::Online);
    assert_eq!(
        rx.recv()?.request_line,
        "GET /api/v4/users/me/status HTTP/1.1"
    );

    let put_resp = format!(
        r#"{{"user_id":"{user_id}","status":"dnd","manual":true,"last_activity_at":1700000001000}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&put_resp))?;
    let updated = make_client(url)?
        .update_my_status(
            &sub,
            &UpdateUserStatusRequest {
                user_id,
                status: PresenceState::Dnd,
            },
        )
        .await?;
    assert_eq!(updated.status, PresenceState::Dnd);
    assert!(updated.manual);
    let req = rx.recv()?;
    assert_eq!(req.request_line, "PUT /api/v4/users/me/status HTTP/1.1");
    assert!(req.body.contains(&user_id.to_string()));
    assert!(req.body.contains(r#""status":"dnd""#));
    Ok(())
}

#[tokio::test]
async fn update_channel_notify_props_for_mute_omits_unset_fields()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::UpdateChannelNotifyPropsRequest;

    let sub = Subdomain::parse("acme")?;
    let (ch_id, user_id) = (Uuid::from_u128(101), Uuid::from_u128(202));

    for (muted, expected) in [
        (true, r#""mark_unread":"mention""#),
        (false, r#""mark_unread":"all""#),
    ] {
        let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
        make_client(url)?
            .update_channel_notify_props(
                &sub,
                &UpdateChannelNotifyPropsRequest::for_mute(ch_id, user_id, muted),
            )
            .await?;

        let req = rx.recv()?;
        assert_eq!(
            req.request_line,
            format!("PUT /api/v4/channels/{ch_id}/members/{user_id}/notify_props HTTP/1.1")
        );
        assert!(req.body.contains(expected));
        assert!(!req.body.contains(r#""desktop""#));
        assert!(!req.body.contains(r#""push""#));
    }
    Ok(())
}

#[tokio::test]
async fn update_channel_notify_props_from_props_serializes_all_seven_fields()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::{
        ChannelAutoFollowThreads, ChannelIgnoreMentions, ChannelMarkUnread, ChannelNotifyLevel,
        ChannelNotifyProps, ChannelThreadNotify, UpdateChannelNotifyPropsRequest,
    };

    let sub = Subdomain::parse("acme")?;
    let (ch_id, user_id) = (Uuid::from_u128(101), Uuid::from_u128(202));
    let props = ChannelNotifyProps {
        mark_unread: ChannelMarkUnread::Mention,
        desktop: ChannelNotifyLevel::None,
        desktop_threads: ChannelThreadNotify::None,
        push: ChannelNotifyLevel::Mention,
        push_threads: ChannelThreadNotify::None,
        ignore_channel_mentions: ChannelIgnoreMentions::On,
        channel_auto_follow_threads: ChannelAutoFollowThreads::On,
    };
    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?
        .update_channel_notify_props(
            &sub,
            &UpdateChannelNotifyPropsRequest::from_props(ch_id, user_id, props),
        )
        .await?;
    let req = rx.recv()?;
    assert!(req.body.contains(r#""mark_unread":"mention""#));
    assert!(req.body.contains(r#""desktop":"none""#));
    assert!(req.body.contains(r#""desktop_threads":"none""#));
    assert!(req.body.contains(r#""push":"mention""#));
    assert!(req.body.contains(r#""push_threads":"none""#));
    assert!(req.body.contains(r#""ignore_channel_mentions":"on""#));
    assert!(req.body.contains(r#""channel_auto_follow_threads":"on""#));
    Ok(())
}

#[tokio::test]
async fn update_channel_category_sends_put_with_collapsed_and_muted_and_validates_id()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::models::channel::UpdateChannelCategoryRequest;

    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(301);
    let user_id = Uuid::from_u128(302);
    let ch_id = Uuid::from_u128(303);

    let resp_body = format!(
        r#"{{"id":"custom_42","user_id":"{user_id}","team_id":"{team_id}","type":"custom","display_name":"Projects","collapsed":false,"muted":true,"channel_ids":["{ch_id}"]}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&resp_body))?;
    let body = UpdateChannelCategoryRequest {
        id: "custom_42".to_owned(),
        user_id,
        team_id,
        kind: "custom".to_owned(),
        display_name: "Projects".to_owned(),
        collapsed: false,
        muted: true,
        sorting: kerm_chat_api::CategorySorting::Default,
        channel_ids: vec![ch_id],
    };
    let updated = make_client(url)?
        .update_channel_category(&sub, team_id, &body)
        .await?;
    assert_eq!(updated.id, "custom_42");
    assert_eq!(updated.user_id, Some(user_id));
    assert_eq!(updated.team_id, Some(team_id));
    assert!(updated.muted);
    assert!(!updated.collapsed);

    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        format!("PUT /api/v4/users/me/teams/{team_id}/channels/categories/custom_42 HTTP/1.1")
    );
    assert!(req.body.contains(r#""type":"custom""#));
    assert!(req.body.contains(r#""collapsed":false"#));
    assert!(req.body.contains(r#""muted":true"#));
    assert!(req.body.contains(&ch_id.to_string()));
    Ok(())
}

#[tokio::test]
async fn list_drafts_decodes_php_quirks_and_filters_scheduled()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(100);
    let user_id = Uuid::from_u128(101);
    let channel_id = Uuid::from_u128(102);
    let root_id = Uuid::from_u128(103);
    let draft_id = Uuid::from_u128(104);

    let list_resp = format!(
        r#"[
            {{"id":"{draft_id}","create_at":1797002962000,"update_at":1797002962000,"delete_at":0,"user_id":"{user_id}","channel_id":"{channel_id}","post_id":null,"root_id":"","message":"probe channel draft","props":[],"metadata":[],"file_ids":null,"scheduled_at":null}},
            {{"id":"{draft_id}","create_at":1797002962000,"update_at":1797002962000,"delete_at":0,"user_id":"{user_id}","channel_id":"{channel_id}","root_id":"{root_id}","message":"scheduled msg","props":[],"file_ids":[],"scheduled_at":1797009999000}}
        ]"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&list_resp))?;
    let drafts = make_client(url)?.list_drafts(&sub, team_id).await?;
    assert_eq!(drafts.len(), 2);
    assert!(drafts[0].is_active_draft());
    assert_eq!(drafts[0].root_id, None);
    assert!(drafts[0].props.is_empty());
    assert_eq!(drafts[0].file_ids, Vec::<String>::new());
    assert!(!drafts[1].is_active_draft());
    assert_eq!(drafts[1].root_id, Some(root_id));
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/users/me/teams/{team_id}/drafts HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn update_channel_category_rejects_unsafe_category_ids()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::models::channel::UpdateChannelCategoryRequest;

    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(301);
    let client = make_client(Url::parse("http://127.0.0.1:9")?)?;
    let template = UpdateChannelCategoryRequest {
        id: String::new(),
        user_id: Uuid::from_u128(302),
        team_id,
        kind: "custom".to_owned(),
        display_name: "Projects".to_owned(),
        collapsed: false,
        muted: true,
        sorting: kerm_chat_api::CategorySorting::Default,
        channel_ids: Vec::new(),
    };
    for bad_id in ["", "   ", "..", "a/b", "a\\b", "a?x=1", "a#frag"] {
        let mut invalid = template.clone();
        invalid.id = bad_id.to_owned();
        let err = client
            .update_channel_category(&sub, team_id, &invalid)
            .await;
        assert!(
            matches!(
                err,
                Err(ApiError::InvalidInput {
                    field: "category_id",
                    ..
                })
            ),
            "expected InvalidInput for category id {bad_id:?}, got {err:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn upsert_and_delete_drafts_encode_expected_requests()
-> Result<(), Box<dyn std::error::Error>> {
    use std::collections::BTreeMap;

    use kerm_chat_api::UpsertDraftRequest;

    let sub = Subdomain::parse("acme")?;
    let user_id = Uuid::from_u128(101);
    let channel_id = Uuid::from_u128(102);
    let root_id = Uuid::from_u128(103);
    let draft_id = Uuid::from_u128(104);

    let upsert_resp = format!(
        r#"{{"id":"{draft_id}","create_at":1797002962000,"update_at":1797002963000,"delete_at":0,"user_id":"{user_id}","channel_id":"{channel_id}","root_id":"{root_id}","message":"thread draft","props":[],"file_ids":[]}}"#
    );
    let created_resp = format!(
        "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{upsert_resp}",
        upsert_resp.len()
    );
    let (url, rx) = spawn_single_response_server(created_resp)?;
    let body = UpsertDraftRequest {
        user_id,
        channel_id,
        root_id: root_id.to_string(),
        message: "thread draft".to_owned(),
        file_ids: Vec::new(),
        props: BTreeMap::new(),
        priority: None,
    };
    let saved = make_client(url)?.upsert_draft(&sub, &body).await?;
    assert_eq!(saved.message, "thread draft");
    assert_eq!(saved.root_id, Some(root_id));
    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /api/v4/drafts HTTP/1.1");
    assert!(req.body.contains(&format!(r#""user_id":"{user_id}""#)));
    assert!(req.body.contains(&format!(r#""root_id":"{root_id}""#)));

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?
        .delete_draft(&sub, channel_id, None)
        .await?;
    assert_eq!(
        rx.recv()?.request_line,
        format!("DELETE /api/v4/users/me/channels/{channel_id}/drafts HTTP/1.1")
    );

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?
        .delete_draft(&sub, channel_id, Some(root_id))
        .await?;
    assert_eq!(
        rx.recv()?.request_line,
        format!("DELETE /api/v4/users/me/channels/{channel_id}/drafts?root_id={root_id} HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn search_posts_encodes_request_and_validates_inputs()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::SearchOptions;

    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(400);
    let empty_php = r#"{"order":[],"posts":[],"matches":[],"has_limitation":true}"#;
    let (url, rx) = spawn_single_response_server(json_ok_response(empty_php))?;
    let opts = SearchOptions {
        page: 1,
        per_page: 50,
        is_or_search: true,
        time_zone_offset: Some(3600),
    };
    let res = make_client(url)?
        .search_posts(&sub, team_id, "deploy", opts)
        .await?;
    assert_eq!(res.order, Vec::<Uuid>::new());
    assert!(res.posts.is_empty() && res.matches.is_empty() && res.has_limitation);
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        format!("POST /api/v4/teams/{team_id}/posts/search HTTP/1.1")
    );
    let body: serde_json::Value = serde_json::from_str(&req.body)?;
    assert_eq!(
        body,
        serde_json::json!({
            "terms": "deploy", "is_or_search": true, "time_zone_offset": 3600, "page": 1, "per_page": 50
        })
    );

    let offline = make_client(Url::parse("http://127.0.0.1:9")?)?;
    let default_opts = SearchOptions::new(0, 50);
    assert!(matches!(
        offline
            .search_posts(&sub, team_id, "   ", default_opts)
            .await,
        Err(ApiError::InvalidInput { field: "terms", .. })
    ));
    Ok(())
}

#[tokio::test]
async fn search_files_encodes_request_and_validates_inputs()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::SearchOptions;

    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(401);
    let body_json = r#"{"order":["f1"],"file_infos":{"f1":{"id":"f1","name":"spec.pdf","extension":"pdf","create_at":1700000000000}},"has_limitation":0}"#;
    let (url, rx) = spawn_single_response_server(json_ok_response(body_json))?;
    let mut page20 = SearchOptions::new(0, 20);
    page20.time_zone_offset = Some(3600);
    let results = make_client(url)?
        .search_files(&sub, team_id, "ext:pdf spec", page20)
        .await?;
    assert_eq!(results.order, vec!["f1"]);
    assert_eq!(results.file_infos.len(), 1);
    assert!(!results.has_limitation);
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        format!("POST /api/v4/teams/{team_id}/files/search HTTP/1.1")
    );
    let body: serde_json::Value = serde_json::from_str(&req.body)?;
    assert_eq!(
        body,
        serde_json::json!({ "terms": "ext:pdf spec", "is_or_search": false, "time_zone_offset": 3600, "page": 0, "per_page": 20 })
    );

    let offline = make_client(Url::parse("http://127.0.0.1:9")?)?;
    assert!(matches!(
        offline.search_files(&sub, team_id, "", page20).await,
        Err(ApiError::InvalidInput { field: "terms", .. })
    ));
    let invalid_page = SearchOptions::new(0, 201);
    assert!(matches!(
        offline
            .search_files(&sub, team_id, "spec", invalid_page)
            .await,
        Err(ApiError::InvalidInput {
            field: "per_page",
            ..
        })
    ));
    Ok(())
}

#[tokio::test]
async fn list_flagged_posts_encodes_query_and_validates_per_page()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(400);

    let offline = make_client(Url::parse("http://127.0.0.1:9")?)?;
    assert!(matches!(
        offline.list_flagged_posts(&sub, team_id, 0, 0).await,
        Err(ApiError::InvalidInput {
            field: "per_page",
            ..
        })
    ));

    let empty_php_list = r#"{"order":[],"posts":[],"has_limitation":false}"#;
    let (url, rx) = spawn_single_response_server(json_ok_response(empty_php_list))?;
    let flagged = make_client(url)?
        .list_flagged_posts(&sub, team_id, 0, 60)
        .await?;
    assert!(flagged.posts.is_empty());
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/users/me/posts/flagged?team_id={team_id}&page=0&per_page=60 HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn flag_and_unflag_post_encode_preference_requests() -> Result<(), Box<dyn std::error::Error>>
{
    let sub = Subdomain::parse("acme")?;
    let user_id = Uuid::from_u128(401);
    let post_id = Uuid::from_u128(402);
    let expected_pref = serde_json::json!([{
        "user_id": user_id,
        "category": "flagged_post",
        "name": post_id.to_string(),
        "value": "true"
    }]);

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?.flag_post(&sub, user_id, post_id).await?;
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        "PUT /api/v4/users/me/preferences HTTP/1.1"
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&req.body)?,
        expected_pref
    );

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?
        .unflag_post(&sub, user_id, post_id)
        .await?;
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        "POST /api/v4/users/me/preferences/delete HTTP/1.1"
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&req.body)?,
        expected_pref
    );
    Ok(())
}

#[tokio::test]
async fn list_team_users_encodes_query_and_decodes_delete_at()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(501);
    let body = serde_json::json!([
        {
            "id": Uuid::from_u128(502),
            "username": "alice",
            "nickname": "Alice",
            "delete_at": 0
        },
        {
            "id": Uuid::from_u128(503),
            "username": "former",
            "delete_at": 1_700_000_000_000_u64
        }
    ])
    .to_string();

    let (url, rx) = spawn_single_response_server(json_ok_response(&body))?;
    let users = make_client(url)?
        .list_team_users(&sub, team_id, 0, 100)
        .await?;
    assert_eq!(users.len(), 2);
    assert_eq!(users[0].username, "alice");
    assert_eq!(users[0].delete_at, 0);
    assert_eq!(users[1].delete_at, 1_700_000_000_000);
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/users?in_team={team_id}&page=0&per_page=100 HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn search_users_short_circuits_empty_term_and_sends_trimmed_body()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(601);

    // Blank term must short-circuit locally without making a network request.
    let unreachable = Url::parse("http://127.0.0.1:9")?;
    let empty = make_client(unreachable)?
        .search_users(&sub, team_id, "   \t ")
        .await?;
    assert!(empty.is_empty());

    let response_body = serde_json::json!([{
        "id": Uuid::from_u128(602),
        "username": "bob",
        "nickname": "Bob"
    }])
    .to_string();
    let (url, rx) = spawn_single_response_server(json_ok_response(&response_body))?;
    let found = make_client(url)?
        .search_users(&sub, team_id, "  bob  ")
        .await?;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].username, "bob");
    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /api/v4/users/search HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&req.body)?,
        serde_json::json!({
            "term": "bob",
            "team_id": team_id,
            "allow_inactive": false
        })
    );

    let err_resp =
        "HTTP/1.1 422 Unprocessable Entity\r\nContent-Length: 16\r\n\r\n{\"message\":\"no\"}";
    let (url, _rx) = spawn_single_response_server(err_resp)?;
    let err = make_client(url)?.search_users(&sub, team_id, "x").await;
    assert!(matches!(err, Err(ApiError::HttpStatus { status: 422, .. })));
    Ok(())
}

#[tokio::test]
async fn create_direct_channel_posts_uuid_pair_and_decodes_channel()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let user_a = Uuid::from_u128(701);
    let user_b = Uuid::from_u128(702);
    let dm_id = Uuid::from_u128(703);
    let response_body = serde_json::json!({
        "id": dm_id,
        "team_id": "",
        "type": "D",
        "display_name": "",
        "name": format!("{user_a}__{user_b}")
    })
    .to_string();

    let (url, rx) = spawn_single_response_server(json_ok_response(&response_body))?;
    let channel = make_client(url)?
        .create_direct_channel(&sub, user_a, user_b)
        .await?;
    assert_eq!(channel.id, dm_id);
    assert_eq!(
        channel.kind,
        kerm_chat_api::models::channel::ChannelType::Direct
    );
    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /api/v4/channels/direct HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&req.body)?,
        serde_json::json!([user_a, user_b])
    );
    Ok(())
}

#[tokio::test]
async fn conference_endpoints_encode_paths_and_bodies() -> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let list_body = serde_json::json!([{
        "id": "call-42", "channel_id": "chan-7", "url": "https://kmeet.infomaniak.com/room-42",
        "user_id": "user-1", "create_at": 1_700_000_000_000_i64, "participants": ["user-1"]
    }])
    .to_string();
    let (url, rx) = spawn_single_response_server(json_ok_response(&list_body))?;
    let list = make_client(url)?.list_conferences(&sub).await?;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "call-42");
    assert_eq!(rx.recv()?.request_line, "GET /api/v4/conferences HTTP/1.1");

    let join_body = serde_json::json!({
        "id": "call-42", "channel_id": "chan-7", "url": "https://kmeet.infomaniak.com/room-42",
        "jwt": "jwt-token-value", "name": "General"
    })
    .to_string();
    let (url, rx) = spawn_single_response_server(json_ok_response(&join_body))?;
    let started = make_client(url)?.start_conference(&sub, "chan-7").await?;
    assert_eq!(started.jwt.expose_secret(), "jwt-token-value");
    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /api/v4/conferences HTTP/1.1");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&req.body)?,
        serde_json::json!({ "channel_id": "chan-7" })
    );

    let (url, rx) = spawn_single_response_server(json_ok_response(&join_body))?;
    let ans = make_client(url)?.answer_conference(&sub, "call-42").await?;
    assert_eq!(ans.id, "call-42");
    assert_eq!(
        rx.recv()?.request_line,
        "POST /api/v4/conferences/call-42/answer HTTP/1.1"
    );

    for action in ["cancel", "decline"] {
        let (url, rx) = spawn_single_response_server(json_ok_response("{}"))?;
        let client = make_client(url)?;
        if action == "cancel" {
            client.cancel_conference(&sub, "call-42").await?;
        } else {
            client.decline_conference(&sub, "call-42").await?;
        }
        assert_eq!(
            rx.recv()?.request_line,
            format!("POST /api/v4/conferences/call-42/{action} HTTP/1.1")
        );
    }
    Ok(())
}

#[tokio::test]
async fn conference_endpoints_reject_invalid_path_segments()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let client = make_client(Url::parse("http://127.0.0.1:9")?)?;
    assert!(matches!(
        client.start_conference(&sub, "../escape").await,
        Err(ApiError::InvalidInput {
            field: "channel_id",
            ..
        })
    ));
    assert!(matches!(
        client.answer_conference(&sub, "bad/id").await,
        Err(ApiError::InvalidInput {
            field: "call_id",
            ..
        })
    ));
    assert!(matches!(
        client.cancel_conference(&sub, "   ").await,
        Err(ApiError::InvalidInput {
            field: "call_id",
            ..
        })
    ));
    assert!(matches!(
        client.decline_conference(&sub, "bad?x=1").await,
        Err(ApiError::InvalidInput {
            field: "call_id",
            ..
        })
    ));
    Ok(())
}

#[tokio::test]
async fn get_post_fetches_single_post_by_uuid() -> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let post_id = Uuid::from_u128(901);
    let channel_id = Uuid::from_u128(902);
    let response_body = serde_json::json!({
        "id": post_id,
        "channel_id": channel_id,
        "user_id": Uuid::from_u128(903),
        "message": "Fetched target post",
        "create_at": 1_700_000_000_000_u64
    })
    .to_string();

    let (url, rx) = spawn_single_response_server(json_ok_response(&response_body))?;
    let post = make_client(url)?.get_post(&sub, post_id).await?;
    assert_eq!(post.id, post_id);
    assert_eq!(post.channel_id, channel_id);
    assert_eq!(post.message, "Fetched target post");
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        format!("GET /api/v4/posts/{post_id} HTTP/1.1")
    );
    Ok(())
}

fn scheduled_list_fixture_json(team_id: Uuid, post_a: Uuid, post_b: Uuid, root_id: Uuid) -> String {
    let (user_id, ch_id, dm_id) = (
        Uuid::from_u128(1004),
        Uuid::from_u128(1005),
        Uuid::from_u128(1006),
    );
    serde_json::json!({
        team_id.to_string(): [{
            "id": post_a, "user_id": user_id, "channel_id": ch_id, "root_id": "",
            "message": "Morning standup", "file_ids": null, "props": [],
            "create_at": 1_700_000_000_000_u64, "update_at": 1_700_000_000_100_u64,
            "delete_at": 0, "scheduled_at": 1_700_010_000_000_u64,
            "processed_at": null, "error_code": null
        }],
        "directChannels": [
            { "id": post_a, "user_id": user_id, "channel_id": ch_id, "root_id": "", "message": "Dup", "scheduled_at": 1_700_010_000_000_u64 },
            { "id": post_b, "user_id": user_id, "channel_id": dm_id, "root_id": root_id, "message": "DM", "file_ids": ["f1"], "props": {"p": 1}, "scheduled_at": 1_700_020_000_000_u64, "error_code": "unable_to_send" }
        ],
        "emptyBucket": null
    })
    .to_string()
}

#[tokio::test]
async fn list_scheduled_posts_flattens_deduplicates_and_handles_php_quirks()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let (team_id, post_a, post_b, root_id) = (
        Uuid::from_u128(1001),
        Uuid::from_u128(1002),
        Uuid::from_u128(1003),
        Uuid::from_u128(1007),
    );
    let body = scheduled_list_fixture_json(team_id, post_a, post_b, root_id);
    let (url, rx) = spawn_single_response_server(json_ok_response(&body))?;
    let posts = make_client(url)?
        .list_scheduled_posts(&sub, team_id)
        .await?;
    assert_eq!(posts.len(), 2);
    assert!(
        posts
            .iter()
            .any(|p| p.id == post_a && p.root_id.is_none() && p.file_ids.is_empty())
    );
    assert!(
        posts.iter().any(|p| p.id == post_b
            && p.root_id == Some(root_id)
            && p.error_code == "unable_to_send")
    );
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/posts/scheduled/team/{team_id}?includeDirectChannels=true HTTP/1.1")
    );

    let (empty_url, _) = spawn_single_response_server(json_ok_response("[]"))?;
    assert_eq!(
        make_client(empty_url)?
            .list_scheduled_posts(&sub, team_id)
            .await?,
        vec![]
    );
    Ok(())
}

#[tokio::test]
async fn create_scheduled_post_encodes_and_maps_403_forbidden()
-> Result<(), Box<dyn std::error::Error>> {
    use std::collections::BTreeMap;

    use kerm_chat_api::CreateScheduledPostRequest;

    let sub = Subdomain::parse("acme")?;
    let (post_id, user_id, ch_id) = (
        Uuid::from_u128(1101),
        Uuid::from_u128(1102),
        Uuid::from_u128(1103),
    );
    let create_req = CreateScheduledPostRequest {
        user_id,
        channel_id: ch_id,
        root_id: String::new(),
        message: "Ship it".to_owned(),
        file_ids: Vec::new(),
        props: BTreeMap::new(),
        scheduled_at: 1_700_050_000_000,
        priority: None,
    };
    let created_json = serde_json::json!({
        "id": post_id, "user_id": user_id, "channel_id": ch_id, "root_id": "",
        "message": "Ship it", "file_ids": [], "props": [], "scheduled_at": 1_700_050_000_000_u64
    })
    .to_string();
    let (url, rx) = spawn_single_response_server(json_ok_response(&created_json))?;
    let created = make_client(url)?
        .create_scheduled_post(&sub, &create_req)
        .await?;
    assert_eq!(created.id, post_id);
    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /api/v4/posts/schedule HTTP/1.1");
    assert!(req.body.contains("\"scheduled_at\":1700050000000"));

    let forbidden_body = r#"{"id":"api.scheduled_post.forbidden","message":"Forbidden"}"#;
    let forbidden_resp = format!(
        "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{forbidden_body}",
        forbidden_body.len()
    );
    let (forbidden_url, _) = spawn_single_response_server(forbidden_resp)?;
    let err = make_client(forbidden_url)?
        .create_scheduled_post(&sub, &create_req)
        .await;
    assert!(matches!(err, Err(ApiError::Forbidden { .. })));
    Ok(())
}

#[tokio::test]
async fn update_and_delete_scheduled_posts_handle_200_and_204()
-> Result<(), Box<dyn std::error::Error>> {
    use std::collections::BTreeMap;

    use kerm_chat_api::UpdateScheduledPostRequest;

    let sub = Subdomain::parse("acme")?;
    let (post_id, user_id, ch_id) = (
        Uuid::from_u128(1101),
        Uuid::from_u128(1102),
        Uuid::from_u128(1103),
    );
    let update_req = UpdateScheduledPostRequest {
        id: post_id,
        user_id,
        channel_id: ch_id,
        root_id: String::new(),
        message: "Ship it later".to_owned(),
        file_ids: Vec::new(),
        props: BTreeMap::new(),
        scheduled_at: 1_700_060_000_000,
        priority: None,
    };
    let updated_json = serde_json::json!({
        "id": post_id, "user_id": user_id, "channel_id": ch_id,
        "message": "Ship it later", "scheduled_at": 1_700_060_000_000_u64
    })
    .to_string();
    let (upd_url, upd_rx) = spawn_single_response_server(json_ok_response(&updated_json))?;
    let updated = make_client(upd_url)?
        .update_scheduled_post(&sub, post_id, &update_req)
        .await?;
    assert_eq!(updated.message, "Ship it later");
    assert_eq!(
        upd_rx.recv()?.request_line,
        format!("PUT /api/v4/posts/schedule/{post_id} HTTP/1.1")
    );

    let (del_ok_url, del_ok_rx) =
        spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(del_ok_url)?
        .delete_scheduled_post(&sub, post_id)
        .await?;
    assert_eq!(
        del_ok_rx.recv()?.request_line,
        format!("DELETE /api/v4/posts/schedule/{post_id} HTTP/1.1")
    );

    let (del_204_url, _) =
        spawn_single_response_server("HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n")?;
    make_client(del_204_url)?
        .delete_scheduled_post(&sub, post_id)
        .await?;
    Ok(())
}

#[tokio::test]
async fn list_command_suggestions_sends_dual_team_id_and_decodes_pascal_case()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let (team_id, ch_id) = (Uuid::from_u128(1201), Uuid::from_u128(1202));
    let body = serde_json::json!([
        {
            "Complete": "online",
            "Suggestion": "/online",
            "Hint": null,
            "Description": "Set status online",
            "IconData": "https://example.invalid/icon.png"
        },
        {
            "Complete": "poll",
            "Suggestion": "/poll"
        }
    ])
    .to_string();

    let (url, rx) = spawn_single_response_server(json_ok_response(&body))?;
    let suggestions = make_client(url)?
        .list_command_suggestions(&sub, team_id, ch_id, "/on")
        .await?;
    assert_eq!(suggestions.len(), 2);
    assert_eq!(suggestions[0].complete, "online");
    assert_eq!(suggestions[0].suggestion, "/online");
    assert_eq!(suggestions[0].hint, "");
    assert_eq!(suggestions[0].description, "Set status online");
    assert_eq!(suggestions[0].icon_data, "https://example.invalid/icon.png");
    assert_eq!(suggestions[1].complete, "poll");
    assert_eq!(suggestions[1].description, "");
    assert_eq!(
        rx.recv()?.request_line,
        format!(
            "GET /api/v4/teams/{team_id}/commands/autocomplete_suggestions?team_id={team_id}&channel_id={ch_id}&user_input=%2Fon HTTP/1.1"
        )
    );

    let dummy = Url::parse("http://127.0.0.1:9")?;
    let err = make_client(dummy)?
        .list_command_suggestions(&sub, team_id, ch_id, "   ")
        .await;
    assert!(matches!(
        err,
        Err(ApiError::InvalidInput {
            field: "user_input",
            ..
        })
    ));
    Ok(())
}

#[tokio::test]
async fn execute_command_encodes_root_id_and_handles_empty_array_and_ephemeral()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::{CommandResponse, CommandResponseType, ExecuteCommandRequest};

    let sub = Subdomain::parse("acme")?;
    let (team_id, ch_id, root_id) = (
        Uuid::from_u128(1211),
        Uuid::from_u128(1212),
        Uuid::from_u128(1213),
    );
    let base_req = ExecuteCommandRequest {
        channel_id: ch_id,
        team_id,
        command: "  /online  ".to_owned(),
        root_id: None,
    };

    let (empty_url, empty_rx) = spawn_single_response_server(json_ok_response("[]"))?;
    let silent = make_client(empty_url)?
        .execute_command(&sub, &base_req)
        .await?;
    assert_eq!(silent, CommandResponse::default());
    let captured = empty_rx.recv()?;
    assert_eq!(
        captured.request_line,
        "POST /api/v4/commands/execute HTTP/1.1"
    );
    assert!(captured.body.contains("\"command\":\"/online\""));
    assert!(!captured.body.contains("root_id"));

    let thread_req = ExecuteCommandRequest {
        root_id: Some(root_id),
        ..base_req
    };
    let eph_body = r#"{"response_type":"ephemeral","text":"Status updated","goto_location":"","trigger_id":""}"#;
    let (eph_url, eph_rx) = spawn_single_response_server(json_ok_response(eph_body))?;
    let eph = make_client(eph_url)?
        .execute_command(&sub, &thread_req)
        .await?;
    assert_eq!(eph.response_type, Some(CommandResponseType::Ephemeral));
    assert_eq!(eph.text, "Status updated");
    assert!(
        eph_rx
            .recv()?
            .body
            .contains(&format!("\"root_id\":\"{root_id}\""))
    );
    Ok(())
}

#[tokio::test]
async fn execute_command_decodes_in_channel_trigger_id_and_goto_location()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::{CommandResponseType, ExecuteCommandRequest};

    let sub = Subdomain::parse("acme")?;
    let req = ExecuteCommandRequest {
        channel_id: Uuid::from_u128(1214),
        team_id: Uuid::from_u128(1215),
        command: "/poll".to_owned(),
        root_id: None,
    };

    let chan_body = r#"{"response_type":"in_channel","text":"Hello channel"}"#;
    let (chan_url, _) = spawn_single_response_server(json_ok_response(chan_body))?;
    let in_chan = make_client(chan_url)?.execute_command(&sub, &req).await?;
    assert_eq!(in_chan.response_type, Some(CommandResponseType::InChannel));
    assert_eq!(in_chan.text, "Hello channel");

    let poll_body = r#"{"response_type":"","text":"","goto_location":"","trigger_id":"trig_123"}"#;
    let (poll_url, _) = spawn_single_response_server(json_ok_response(poll_body))?;
    let poll = make_client(poll_url)?.execute_command(&sub, &req).await?;
    assert_eq!(poll.response_type, None);
    assert_eq!(poll.trigger_id, "trig_123");

    let goto_body = r#"{"goto_location":"https://example.invalid/redirect"}"#;
    let (goto_url, _) = spawn_single_response_server(json_ok_response(goto_body))?;
    let goto = make_client(goto_url)?.execute_command(&sub, &req).await?;
    assert_eq!(goto.goto_location, "https://example.invalid/redirect");
    Ok(())
}

#[tokio::test]
async fn execute_command_handles_errors_and_rejects_invalid_inputs()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::ExecuteCommandRequest;

    let sub = Subdomain::parse("acme")?;
    let (team_id, ch_id) = (Uuid::from_u128(1221), Uuid::from_u128(1222));
    let req = ExecuteCommandRequest {
        channel_id: ch_id,
        team_id,
        command: "/unknown".to_owned(),
        root_id: None,
    };

    let (arr_url, _) = spawn_single_response_server(json_ok_response("[1]"))?;
    let decode_err = make_client(arr_url)?.execute_command(&sub, &req).await;
    assert!(matches!(decode_err, Err(ApiError::Decode(_))));

    let not_found_body =
        r#"{"id":"api.command.execute_command.not_found","message":"Command not found"}"#;
    let not_found_resp = format!(
        "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{not_found_body}",
        not_found_body.len()
    );
    let (nf_url, _) = spawn_single_response_server(not_found_resp)?;
    let nf_err = make_client(nf_url)?.execute_command(&sub, &req).await;
    assert!(matches!(
        nf_err,
        Err(ApiError::HttpStatus { status: 404, .. })
    ));

    let dummy = Url::parse("http://127.0.0.1:9")?;
    let client = make_client(dummy)?;
    for bad_cmd in ["", "   ", "online", "  shrug"] {
        let bad_req = ExecuteCommandRequest {
            command: bad_cmd.to_owned(),
            ..req.clone()
        };
        assert!(matches!(
            client.execute_command(&sub, &bad_req).await,
            Err(ApiError::InvalidInput {
                field: "command",
                ..
            })
        ));
    }
    Ok(())
}

#[test]
fn reminder_target_serializes_all_presets_and_custom_unix_secs()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::{ReminderPreset, ReminderTarget, SetPostReminderRequest};

    let expected = [
        (ReminderPreset::Minutes30, "30 minutes"),
        (ReminderPreset::Hours1, "1 hour"),
        (ReminderPreset::Hours2, "2 hours"),
        (ReminderPreset::Tomorrow, "tomorrow"),
        (ReminderPreset::Monday, "monday"),
    ];
    assert_eq!(ReminderPreset::ALL.len(), expected.len());
    for (preset, wire) in ReminderPreset::ALL.into_iter().zip(expected) {
        assert_eq!(preset, wire.0);
        assert_eq!(preset.as_wire_str(), wire.1);
        let req = SetPostReminderRequest {
            target_time: ReminderTarget::Preset(preset),
        };
        assert_eq!(
            serde_json::to_string(&req)?,
            format!(r#"{{"target_time":"{}"}}"#, wire.1)
        );
    }

    let custom = SetPostReminderRequest {
        target_time: ReminderTarget::CustomUnixSecs(1_776_521_845),
    };
    assert_eq!(
        serde_json::to_string(&custom)?,
        r#"{"target_time":1776521845}"#
    );
    Ok(())
}

fn json_status_response(status_line: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn set_post_reminder_handles_201_422_and_403() -> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::{ReminderPreset, ReminderTarget};

    let sub = Subdomain::parse("acme")?;
    let post_id = Uuid::from_u128(1301);
    let created = json_status_response("201 Created", r#"{"status":"pending"}"#);

    let (ok_url, ok_rx) = spawn_single_response_server(created.clone())?;
    make_client(ok_url)?
        .set_post_reminder(
            &sub,
            post_id,
            ReminderTarget::Preset(ReminderPreset::Hours1),
        )
        .await?;
    let req = ok_rx.recv()?;
    assert_eq!(
        req.request_line,
        format!("POST /api/v4/users/me/posts/{post_id}/reminder HTTP/1.1")
    );
    assert_eq!(req.body, r#"{"target_time":"1 hour"}"#);

    let (custom_url, custom_rx) = spawn_single_response_server(created)?;
    make_client(custom_url)?
        .set_post_reminder(&sub, post_id, ReminderTarget::CustomUnixSecs(1_776_521_845))
        .await?;
    assert_eq!(custom_rx.recv()?.body, r#"{"target_time":1776521845}"#);

    let (unproc_url, _) = spawn_single_response_server(json_status_response(
        "422 Unprocessable Entity",
        r#"{"message":"target_time must be in the future"}"#,
    ))?;
    let err_422 = make_client(unproc_url)?
        .set_post_reminder(&sub, post_id, ReminderTarget::CustomUnixSecs(100))
        .await;
    assert!(matches!(
        err_422,
        Err(ApiError::HttpStatus { status: 422, .. })
    ));

    let (forbidden_url, _) = spawn_single_response_server(json_status_response(
        "403 Forbidden",
        r#"{"id":"api.reminder.forbidden","message":"Plan limit"}"#,
    ))?;
    let err_403 = make_client(forbidden_url)?
        .set_post_reminder(&sub, post_id, ReminderTarget::CustomUnixSecs(1_776_521_845))
        .await;
    assert!(matches!(err_403, Err(ApiError::Forbidden { .. })));
    Ok(())
}

#[tokio::test]
async fn list_and_delete_reminders_handle_empty_populated_200_and_204()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let (rem_id, post_id, user_id) = (
        Uuid::from_u128(1311),
        Uuid::from_u128(1312),
        Uuid::from_u128(1313),
    );

    let (empty_url, empty_rx) = spawn_single_response_server(json_ok_response("[]"))?;
    let empty = make_client(empty_url)?.list_reminders(&sub).await?;
    assert_eq!(empty, vec![]);
    assert_eq!(
        empty_rx.recv()?.request_line,
        "GET /api/v4/users/me/reminders HTTP/1.1"
    );

    let body = serde_json::json!([
        {
            "id": rem_id,
            "post_id": post_id,
            "team_user_id": user_id,
            "planned_at": "2026-12-20T09:00:00+01:00"
        }
    ])
    .to_string();
    let (list_url, _) = spawn_single_response_server(json_ok_response(&body))?;
    let reminders = make_client(list_url)?.list_reminders(&sub).await?;
    assert_eq!(reminders.len(), 1);
    assert_eq!(reminders[0].id, rem_id);
    assert_eq!(reminders[0].post_id, post_id);
    assert_eq!(reminders[0].team_user_id, user_id);
    assert_eq!(reminders[0].planned_at, "2026-12-20T09:00:00+01:00");

    let (del_ok_url, del_ok_rx) =
        spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(del_ok_url)?
        .delete_reminder(&sub, rem_id)
        .await?;
    assert_eq!(
        del_ok_rx.recv()?.request_line,
        format!("DELETE /api/v4/users/me/reminders/{rem_id} HTTP/1.1")
    );

    let (del_204_url, _) =
        spawn_single_response_server("HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n")?;
    make_client(del_204_url)?
        .delete_reminder(&sub, rem_id)
        .await?;
    Ok(())
}

#[tokio::test]
async fn get_cloud_limits_handles_bool_php_int_omitted_and_extra_fields()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;

    let cases = [
        (
            r#"{"reminder_custom_date":true,"extra_flag":123}"#,
            Some(true),
        ),
        (
            r#"{"reminder_custom_date":false,"other":"ignored"}"#,
            Some(false),
        ),
        (r#"{"reminder_custom_date":1}"#, Some(true)),
        (r#"{"reminder_custom_date":0}"#, Some(false)),
        (r#"{"reminder_custom_date":null}"#, None),
        (r#"{"messages":{"history":10000}}"#, None),
    ];

    for (json, expected) in cases {
        let (url, rx) = spawn_single_response_server(json_ok_response(json))?;
        let limits = make_client(url)?.get_cloud_limits(&sub).await?;
        assert_eq!(limits.reminder_custom_date, expected, "payload: {json}");
        assert_eq!(rx.recv()?.request_line, "GET /api/v4/cloud/limits HTTP/1.1");
    }
    Ok(())
}

#[tokio::test]
async fn set_socket_id_propagates_x_socket_id_header_across_clones_and_clears()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;

    let (url, rx) = spawn_single_response_server(json_ok_response("{}"))?;
    let client = make_client(url)?;
    let cloned = client.clone();

    client.set_socket_id(Some("4219.8831"));
    assert_eq!(cloned.socket_id().as_deref(), Some("4219.8831"));

    let _ = cloned.get_cloud_limits(&sub).await?;
    let req = rx.recv()?;
    assert!(
        req.headers
            .to_ascii_lowercase()
            .contains("x-socket-id: 4219.8831"),
        "expected x-socket-id header, got {:?}",
        req.headers
    );

    let (url2, rx2) = spawn_single_response_server(json_ok_response("{}"))?;
    let client2 = make_client(url2)?;
    client2.set_socket_id(Some("1.2"));
    client2.set_socket_id(None);
    assert_eq!(client2.socket_id(), None);

    let _ = client2.get_cloud_limits(&sub).await?;
    let req2 = rx2.recv()?;
    assert!(
        !req2.headers.to_ascii_lowercase().contains("x-socket-id:"),
        "expected no x-socket-id header after clear, got {:?}",
        req2.headers
    );
    Ok(())
}

#[tokio::test]
async fn clear_socket_id_if_only_clears_when_matching_current_socket_id()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let (url, rx) = spawn_single_response_server(json_ok_response("{}"))?;
    let client = make_client(url)?;
    let cloned = client.clone();

    client.set_socket_id(Some("100.1"));
    cloned.set_socket_id(Some("200.2"));

    // Stale session teardown must not clear the newer session's socket_id.
    client.clear_socket_id_if("100.1");
    assert_eq!(client.socket_id().as_deref(), Some("200.2"));

    let _ = client.get_cloud_limits(&sub).await?;
    let req = rx.recv()?;
    assert!(
        req.headers
            .to_ascii_lowercase()
            .contains("x-socket-id: 200.2"),
        "expected newer x-socket-id header to remain, got {:?}",
        req.headers
    );

    // Matching teardown (including whitespace trimming) clears the socket_id across clones.
    client.clear_socket_id_if("  200.2  ");
    assert_eq!(cloned.socket_id(), None);
    Ok(())
}

#[tokio::test]
async fn list_deleted_posts_encodes_since_query_and_decodes_uuid_arrays()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let channel_id = Uuid::from_u128(101);
    let since_ms = 1_750_000_000_000_u64;

    let (url, rx) = spawn_single_response_server(json_ok_response("[]"))?;
    let empty = make_client(url)?
        .list_deleted_posts(&sub, channel_id, since_ms)
        .await?;
    assert_eq!(empty, Vec::<Uuid>::new());
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/channels/{channel_id}/deleted_posts?since={since_ms} HTTP/1.1")
    );

    let deleted_a = Uuid::from_u128(201);
    let deleted_b = Uuid::from_u128(202);
    let body = format!(r#"["{deleted_a}","{deleted_b}"]"#);
    let (url, rx) = spawn_single_response_server(json_ok_response(&body))?;
    let ids = make_client(url)?
        .list_deleted_posts(&sub, channel_id, 0)
        .await?;
    assert_eq!(ids, vec![deleted_a, deleted_b]);
    assert_eq!(
        rx.recv()?.request_line,
        format!("GET /api/v4/channels/{channel_id}/deleted_posts?since=0 HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn mark_post_unread_sends_expected_path_and_body_and_accepts_200_and_204()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let user_id = Uuid::from_u128(11);
    let post_id = Uuid::from_u128(22);
    let expected_request_line =
        format!("POST /api/v4/users/{user_id}/posts/{post_id}/set_unread HTTP/1.1");
    let expected_body = r#"{"collapsed_threads_supported":true}"#;

    let unread_at_body = format!(
        r#"{{"team_id":"{}","channel_id":"{}","msg_count":10,"mention_count":1,"last_viewed_at":1700000000000}}"#,
        Uuid::from_u128(33),
        Uuid::from_u128(44),
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&unread_at_body))?;
    make_client(url)?
        .mark_post_unread(&sub, user_id, post_id)
        .await?;
    let req = rx.recv()?;
    assert_eq!(req.request_line, expected_request_line);
    assert_eq!(req.body, expected_body);

    let (url, rx) =
        spawn_single_response_server("HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n")?;
    make_client(url)?
        .mark_post_unread(&sub, user_id, post_id)
        .await?;
    let req = rx.recv()?;
    assert_eq!(req.request_line, expected_request_line);
    assert_eq!(req.body, expected_body);
    Ok(())
}

#[tokio::test]
async fn mark_post_unread_propagates_http_errors() -> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let user_id = Uuid::from_u128(11);
    let post_id = Uuid::from_u128(22);

    let forbidden_body = r#"{"id":"api.context.permissions.app_error","message":"forbidden"}"#;
    let forbidden_resp = format!(
        "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{forbidden_body}",
        forbidden_body.len()
    );
    let (url, rx) = spawn_single_response_server(forbidden_resp)?;
    let err = make_client(url)?
        .mark_post_unread(&sub, user_id, post_id)
        .await;
    let _ = rx.recv()?;
    assert!(matches!(err, Err(ApiError::Forbidden { .. })));

    let not_found_body = r#"{"message":"post not found"}"#;
    let not_found_resp = format!(
        "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{not_found_body}",
        not_found_body.len()
    );
    let (url, rx) = spawn_single_response_server(not_found_resp)?;
    let err = make_client(url)?
        .mark_post_unread(&sub, user_id, post_id)
        .await;
    let _ = rx.recv()?;
    assert!(matches!(err, Err(ApiError::HttpStatus { status: 404, .. })));
    Ok(())
}

#[tokio::test]
async fn get_channel_stats_fetches_expected_endpoint_and_decodes_stats()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let channel_id = Uuid::from_u128(77);
    let body = format!(r#"{{"channel_id":"{channel_id}","member_count":42,"guest_count":1}}"#);
    let (url, rx) = spawn_single_response_server(json_ok_response(&body))?;
    let stats = make_client(url)?
        .get_channel_stats(&sub, channel_id)
        .await?;
    assert_eq!(stats.channel_id, channel_id);
    assert_eq!(stats.member_count, 42);
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        format!("GET /api/v4/channels/{channel_id}/stats HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn pin_and_unpin_post_encode_expected_requests_and_accept_200_and_204()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let post_id = Uuid::from_u128(301);
    let pin_line = format!("POST /api/v4/posts/{post_id}/pin HTTP/1.1");
    let unpin_line = format!("POST /api/v4/posts/{post_id}/unpin HTTP/1.1");

    // 200 {"status":"OK"}
    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?.pin_post(&sub, post_id).await?;
    let req = rx.recv()?;
    assert_eq!(req.request_line, pin_line);
    assert_eq!(req.body, "");

    // 204 No Content
    let (url, rx) =
        spawn_single_response_server("HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n")?;
    make_client(url)?.pin_post(&sub, post_id).await?;
    let req = rx.recv()?;
    assert_eq!(req.request_line, pin_line);
    assert_eq!(req.body, "");

    // unpin 200 {"status":"OK"}
    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?.unpin_post(&sub, post_id).await?;
    let req = rx.recv()?;
    assert_eq!(req.request_line, unpin_line);
    assert_eq!(req.body, "");

    // unpin 204 No Content
    let (url, rx) =
        spawn_single_response_server("HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n")?;
    make_client(url)?.unpin_post(&sub, post_id).await?;
    let req = rx.recv()?;
    assert_eq!(req.request_line, unpin_line);
    assert_eq!(req.body, "");
    Ok(())
}

#[tokio::test]
async fn pin_and_unpin_post_propagate_http_errors() -> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let post_id = Uuid::from_u128(302);

    let forbidden_body = r#"{"id":"api.context.permissions.app_error","message":"forbidden"}"#;
    let forbidden_resp = format!(
        "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{forbidden_body}",
        forbidden_body.len()
    );
    let (url, rx) = spawn_single_response_server(forbidden_resp)?;
    let err = make_client(url)?.pin_post(&sub, post_id).await;
    let _ = rx.recv()?;
    assert!(matches!(err, Err(ApiError::Forbidden { .. })));

    let not_found_body = r#"{"message":"post not found"}"#;
    let not_found_resp = format!(
        "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{not_found_body}",
        not_found_body.len()
    );
    let (url, rx) = spawn_single_response_server(not_found_resp)?;
    let err = make_client(url)?.unpin_post(&sub, post_id).await;
    let _ = rx.recv()?;
    assert!(matches!(err, Err(ApiError::HttpStatus { status: 404, .. })));
    Ok(())
}

#[tokio::test]
async fn list_pinned_posts_decodes_posts_empty_php_array_and_propagates_errors()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let channel_id = Uuid::from_u128(310);
    let post_id = Uuid::from_u128(311);
    let user_id = Uuid::from_u128(312);
    let expected_line = format!("GET /api/v4/channels/{channel_id}/pinned HTTP/1.1");

    // Populated PostList with is_pinned: true
    let populated = format!(
        r#"{{"order":["{post_id}"],"posts":{{"{post_id}":{{"id":"{post_id}","channel_id":"{channel_id}","user_id":"{user_id}","message":"pinned notice","create_at":1700000000000,"is_pinned":true}}}},"next_post_id":"","prev_post_id":"","has_next":false}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&populated))?;
    let list = make_client(url)?
        .list_pinned_posts(&sub, channel_id)
        .await?;
    assert_eq!(list.order, vec![post_id]);
    assert!(list.posts.get(&post_id).is_some_and(|p| p.is_pinned));
    assert_eq!(rx.recv()?.request_line, expected_line);

    // PHP empty array coercion ("posts": [])
    let empty_php =
        r#"{"order":[],"posts":[],"next_post_id":"","prev_post_id":"","has_next":false}"#;
    let (url, rx) = spawn_single_response_server(json_ok_response(empty_php))?;
    let empty_list = make_client(url)?
        .list_pinned_posts(&sub, channel_id)
        .await?;
    assert_eq!(empty_list.order, Vec::<Uuid>::new());
    assert!(empty_list.posts.is_empty());
    assert_eq!(rx.recv()?.request_line, expected_line);

    // HTTP error propagation
    let forbidden_body = r#"{"id":"api.context.permissions.app_error","message":"forbidden"}"#;
    let forbidden_resp = format!(
        "HTTP/1.1 403 Forbidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{forbidden_body}",
        forbidden_body.len()
    );
    let (url, rx) = spawn_single_response_server(forbidden_resp)?;
    let err = make_client(url)?.list_pinned_posts(&sub, channel_id).await;
    let _ = rx.recv()?;
    assert!(matches!(err, Err(ApiError::Forbidden { .. })));
    Ok(())
}

#[tokio::test]
async fn create_channel_category_posts_payload_and_validates_display_name()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::CreateChannelCategoryRequest;

    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(401);
    let user_id = Uuid::from_u128(402);
    let ch_id = Uuid::from_u128(403);

    // Blank display_name rejected before network.
    let dead_client = make_client(Url::parse("http://127.0.0.1:9")?)?;
    let blank = CreateChannelCategoryRequest::custom(user_id, team_id, "   ", Vec::new());
    let err = dead_client
        .create_channel_category(&sub, team_id, &blank)
        .await;
    assert!(matches!(
        err,
        Err(ApiError::InvalidInput {
            field: "display_name",
            ..
        })
    ));

    let resp_body = format!(
        r#"{{"id":"custom_99","user_id":"{user_id}","team_id":"{team_id}","type":"custom","display_name":"Infra","sorting":"alpha","collapsed":false,"muted":false,"channel_ids":["{ch_id}"]}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&resp_body))?;
    let req_body = CreateChannelCategoryRequest::custom(user_id, team_id, "Infra", vec![ch_id]);
    let created = make_client(url)?
        .create_channel_category(&sub, team_id, &req_body)
        .await?;
    assert_eq!(created.id, "custom_99");
    assert_eq!(
        created.sorting,
        kerm_chat_api::CategorySorting::Alphabetical
    );
    assert_eq!(created.channel_ids, vec![ch_id]);

    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        format!("POST /api/v4/users/me/teams/{team_id}/channels/categories HTTP/1.1")
    );
    assert!(req.body.contains(r#""display_name":"Infra""#));
    assert!(req.body.contains(r#""type":"custom""#));
    Ok(())
}

#[tokio::test]
async fn update_channel_categories_validates_and_short_circuits_empty()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::{CategorySorting, models::channel::UpdateChannelCategoryRequest};

    let sub = Subdomain::parse("acme")?;
    let (team_id, user_id) = (Uuid::from_u128(410), Uuid::from_u128(411));
    let dead_client = make_client(Url::parse("http://127.0.0.1:9")?)?;
    let empty = dead_client
        .update_channel_categories(&sub, team_id, &[])
        .await?;
    assert_eq!(empty, Vec::new());

    let bad = UpdateChannelCategoryRequest {
        id: "bad/id".to_owned(),
        user_id,
        team_id,
        kind: "custom".to_owned(),
        display_name: "Ops".to_owned(),
        collapsed: false,
        muted: false,
        sorting: CategorySorting::Manual,
        channel_ids: Vec::new(),
    };
    let bad_res = dead_client
        .update_channel_categories(&sub, team_id, &[bad])
        .await;
    assert!(matches!(
        bad_res,
        Err(ApiError::InvalidInput {
            field: "category_id",
            ..
        })
    ));
    Ok(())
}

#[tokio::test]
async fn update_channel_categories_sends_batch_put_payload()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::{CategorySorting, models::channel::UpdateChannelCategoryRequest};

    let sub = Subdomain::parse("acme")?;
    let (team_id, user_id, ch_id) = (
        Uuid::from_u128(410),
        Uuid::from_u128(411),
        Uuid::from_u128(412),
    );
    let valid = UpdateChannelCategoryRequest {
        id: "cat_1".to_owned(),
        user_id,
        team_id,
        kind: "custom".to_owned(),
        display_name: "Ops".to_owned(),
        collapsed: false,
        muted: false,
        sorting: CategorySorting::Recent,
        channel_ids: vec![ch_id],
    };
    let resp = format!(
        r#"[{{"id":"cat_1","user_id":"{user_id}","team_id":"{team_id}","type":"custom","display_name":"Ops","sorting":"recent","collapsed":false,"muted":false,"channel_ids":["{ch_id}"]}}]"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&resp))?;
    let updated = make_client(url)?
        .update_channel_categories(&sub, team_id, &[valid])
        .await?;
    assert_eq!(updated.len(), 1);
    assert_eq!(updated[0].sorting, Some(CategorySorting::Recent));
    let req = rx.recv()?;
    assert!(req.request_line.contains(&format!(
        "PUT /api/v4/users/me/teams/{team_id}/channels/categories "
    )));
    assert!(req.body.contains(r#""sorting":"recent""#));
    Ok(())
}

#[tokio::test]
async fn update_channel_categories_decodes_real_kchat_partial_response()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::{CategorySorting, models::channel::UpdateChannelCategoryRequest};

    let sub = Subdomain::parse("acme")?;
    let (team_id, user_id) = (Uuid::from_u128(415), Uuid::from_u128(416));
    let ch_a = Uuid::parse_str("01a26543-986b-708f-8043-9a6a29663c16")?;
    let ch_b = Uuid::parse_str("01a26542-387d-72df-ab68-5d35d812ed4e")?;
    let ch_c = Uuid::parse_str("01a0cca8-3a41-70c9-9c68-a1e6b3f5a939")?;
    let reqs = vec![UpdateChannelCategoryRequest {
        id: "01a24be2-e2c1-7269-b49b-3ae17d37aedf".to_owned(),
        user_id,
        team_id,
        kind: "channels".to_owned(),
        display_name: "Channels".to_owned(),
        collapsed: false,
        muted: false,
        sorting: CategorySorting::Default,
        channel_ids: vec![ch_a, ch_b],
    }];
    // Real kChat batch PUT response omits `type`, `display_name`, `collapsed`, `muted`, `user_id`, `team_id`.
    let resp = r#"[
      {"id":"01a24be2-e2c1-7269-b49b-3ae17d37aedf","sorting":null,"channel_ids":["01a26543-986b-708f-8043-9a6a29663c16","01a26542-387d-72df-ab68-5d35d812ed4e"]},
      {"id":"01a26591-2d6c-708e-9e02-b4f850faa184","sorting":"alpha","channel_ids":["01a0cca8-3a41-70c9-9c68-a1e6b3f5a939"]}
    ]"#;
    let (url, rx) = spawn_single_response_server(json_ok_response(resp))?;
    let updated = make_client(url)?
        .update_channel_categories(&sub, team_id, &reqs)
        .await?;
    assert_eq!(updated.len(), 2);
    assert_eq!(updated[0].id, "01a24be2-e2c1-7269-b49b-3ae17d37aedf");
    assert_eq!(updated[0].channel_ids, vec![ch_a, ch_b]);
    assert_eq!(updated[0].sorting, None);
    assert_eq!(updated[1].id, "01a26591-2d6c-708e-9e02-b4f850faa184");
    assert_eq!(updated[1].channel_ids, vec![ch_c]);
    assert_eq!(updated[1].sorting, Some(CategorySorting::Alphabetical));
    let req = rx.recv()?;
    assert!(req.request_line.contains(&format!(
        "PUT /api/v4/users/me/teams/{team_id}/channels/categories "
    )));
    Ok(())
}

#[tokio::test]
async fn delete_channel_category_and_update_order_validate_and_send_requests()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let team_id = Uuid::from_u128(420);

    let dead_client = make_client(Url::parse("http://127.0.0.1:9")?)?;
    assert!(matches!(
        dead_client
            .delete_channel_category(&sub, team_id, "../escape")
            .await,
        Err(ApiError::InvalidInput {
            field: "category_id",
            ..
        })
    ));
    assert!(matches!(
        dead_client
            .update_channel_category_order(&sub, team_id, &["ok".to_owned(), "bad/id".to_owned()])
            .await,
        Err(ApiError::InvalidInput {
            field: "category_id",
            ..
        })
    ));

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?
        .delete_channel_category(&sub, team_id, "custom_7")
        .await?;
    assert_eq!(
        rx.recv()?.request_line,
        format!("DELETE /api/v4/users/me/teams/{team_id}/channels/categories/custom_7 HTTP/1.1")
    );

    let order = vec!["fav_1".to_owned(), "custom_7".to_owned()];
    let (url, rx) = spawn_single_response_server(json_ok_response(r#"["fav_1","custom_7"]"#))?;
    let confirmed = make_client(url)?
        .update_channel_category_order(&sub, team_id, &order)
        .await?;
    assert_eq!(confirmed, order);
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        format!("PUT /api/v4/users/me/teams/{team_id}/channels/categories/order HTTP/1.1")
    );
    assert_eq!(req.body, r#"["fav_1","custom_7"]"#);
    Ok(())
}

#[tokio::test]
async fn mark_channels_read_and_user_preferences_endpoints_work_and_short_circuit_empty()
-> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::UserPreference;

    let sub = Subdomain::parse("acme")?;
    let user_id = Uuid::from_u128(430);
    let ch_a = Uuid::from_u128(431);
    let ch_b = Uuid::from_u128(432);

    let dead_client = make_client(Url::parse("http://127.0.0.1:9")?)?;
    let empty_mark = dead_client.mark_channels_read(&sub, &[]).await?;
    assert_eq!(empty_mark.status, "OK");
    assert!(empty_mark.last_viewed_at_times.is_empty());
    dead_client.save_my_preferences(&sub, &[]).await?;

    let mark_resp = format!(
        r#"{{"status":"OK","last_viewed_at_times":{{"{ch_a}":1700000001000,"{ch_b}":1700000002000}}}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&mark_resp))?;
    let resp = make_client(url)?
        .mark_channels_read(&sub, &[ch_a, ch_b])
        .await?;
    assert_eq!(resp.status, "OK");
    assert_eq!(resp.last_viewed_at_times.len(), 2);
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        "POST /api/v4/channels/members/me/mark_read HTTP/1.1"
    );
    assert!(req.body.contains(&ch_a.to_string()));
    assert!(req.body.contains(&ch_b.to_string()));

    let pref = UserPreference {
        user_id,
        category: "sidebar_settings".to_owned(),
        name: "show_unread_section".to_owned(),
        value: "true".to_owned(),
    };
    let list_resp = serde_json::to_string(std::slice::from_ref(&pref))?;
    let (url, rx) = spawn_single_response_server(json_ok_response(&list_resp))?;
    let prefs = make_client(url)?.list_my_preferences(&sub).await?;
    assert_eq!(prefs, vec![pref.clone()]);
    assert_eq!(
        rx.recv()?.request_line,
        "GET /api/v4/users/me/preferences HTTP/1.1"
    );

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?.save_my_preferences(&sub, &[pref]).await?;
    let req = rx.recv()?;
    assert_eq!(
        req.request_line,
        "PUT /api/v4/users/me/preferences HTTP/1.1"
    );
    assert!(req.body.contains(r#""show_unread_section""#));
    Ok(())
}

#[tokio::test]
async fn create_post_serializes_priority_metadata() -> Result<(), Box<dyn std::error::Error>> {
    use kerm_chat_api::{CreatePostMetadata, PostPriority, PostPriorityLevel};

    let sub = Subdomain::parse("acme")?;
    let channel_id = Uuid::from_u128(510);
    let user_id = Uuid::from_u128(511);
    let post_id = Uuid::from_u128(512);

    let post_resp = format!(
        r#"{{"id":"{post_id}","channel_id":"{channel_id}","user_id":"{user_id}","message":"incident","create_at":1700000000000,"metadata":{{"priority":{{"priority":"urgent","requested_ack":true,"persistent_notifications":true}}}}}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&post_resp))?;
    let created = make_client(url)?
        .create_post(
            &sub,
            &CreatePostRequest {
                channel_id,
                message: "incident".to_owned(),
                root_id: None,
                file_ids: Vec::new(),
                metadata: Some(CreatePostMetadata {
                    priority: PostPriority {
                        priority: PostPriorityLevel::Urgent,
                        requested_ack: true,
                        persistent_notifications: true,
                    },
                }),
            },
        )
        .await?;
    assert_eq!(created.priority_level(), PostPriorityLevel::Urgent);
    let req = rx.recv()?;
    assert_eq!(req.request_line, "POST /api/v4/posts HTTP/1.1");
    assert!(req.body.contains(r#""priority":"urgent""#));
    assert!(req.body.contains(r#""requested_ack":true"#));
    assert!(req.body.contains(r#""persistent_notifications":true"#));
    Ok(())
}

#[tokio::test]
async fn acknowledge_and_unacknowledge_post_endpoints() -> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let user_id = Uuid::from_u128(511);
    let post_id = Uuid::from_u128(512);

    let ack_resp = format!(
        r#"{{"user_id":"{user_id}","post_id":"{post_id}","acknowledged_at":1700000005000}}"#
    );
    let (url, rx) = spawn_single_response_server(json_ok_response(&ack_resp))?;
    let ack = make_client(url)?
        .acknowledge_post(&sub, user_id, post_id)
        .await?;
    assert_eq!(ack.user_id, user_id);
    assert_eq!(ack.post_id, post_id);
    assert_eq!(ack.acknowledged_at, 1_700_000_005_000);
    assert_eq!(
        rx.recv()?.request_line,
        format!("POST /api/v4/users/{user_id}/posts/{post_id}/ack HTTP/1.1")
    );

    let (url, rx) = spawn_single_response_server(json_ok_response(r#"{"status":"OK"}"#))?;
    make_client(url)?
        .unacknowledge_post(&sub, user_id, post_id)
        .await?;
    assert_eq!(
        rx.recv()?.request_line,
        format!("DELETE /api/v4/users/{user_id}/posts/{post_id}/ack HTTP/1.1")
    );

    let no_content = "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (url, rx) = spawn_single_response_server(no_content.to_owned())?;
    make_client(url)?
        .unacknowledge_post(&sub, user_id, post_id)
        .await?;
    assert_eq!(
        rx.recv()?.request_line,
        format!("DELETE /api/v4/users/{user_id}/posts/{post_id}/ack HTTP/1.1")
    );
    Ok(())
}

#[tokio::test]
async fn move_thread_encodes_request_and_accepts_200_and_204()
-> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let post_id = Uuid::from_u128(520);
    let target_channel_id = Uuid::from_u128(521);
    let expected_line = format!("POST /api/v4/posts/{post_id}/move HTTP/1.1");
    let expected_body = serde_json::json!({ "channel_id": target_channel_id });

    for resp in [
        json_ok_response(r#"{"status":"OK"}"#),
        "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
    ] {
        let (url, rx) = spawn_single_response_server(resp)?;
        make_client(url)?
            .move_thread(&sub, post_id, target_channel_id)
            .await?;
        let req = rx.recv()?;
        assert_eq!(req.request_line, expected_line);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&req.body)?,
            expected_body
        );
    }
    Ok(())
}

#[tokio::test]
async fn move_thread_propagates_403_and_501_errors() -> Result<(), Box<dyn std::error::Error>> {
    let sub = Subdomain::parse("acme")?;
    let post_id = Uuid::from_u128(520);
    let target_channel_id = Uuid::from_u128(521);

    let forbidden = http_json_response(
        "403 Forbidden",
        r#"{"id":"api.post.move.forbidden","message":"Insufficient permissions"}"#,
    );
    let (url, _rx) = spawn_single_response_server(forbidden)?;
    assert!(matches!(
        make_client(url)?
            .move_thread(&sub, post_id, target_channel_id)
            .await,
        Err(ApiError::Forbidden { .. })
    ));

    let not_implemented = http_json_response(
        "501 Not Implemented",
        r#"{"id":"api.post.move.not_implemented","message":"Wrangler unavailable"}"#,
    );
    let (url, _rx) = spawn_single_response_server(not_implemented)?;
    assert!(matches!(
        make_client(url)?
            .move_thread(&sub, post_id, target_channel_id)
            .await,
        Err(ApiError::HttpStatus { status: 501, .. })
    ));
    Ok(())
}
