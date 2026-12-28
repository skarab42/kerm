//! Local ephemeral post construction from slash command execution responses.

use kerm_chat_api::models::{
    command::{CommandResponse, CommandResponseType},
    post::{EPHEMERAL_POST_TYPE, Post},
};
use serde_json::Value;
use uuid::Uuid;

use super::extras::attachment_is_renderable;

/// Builds an inline ephemeral [`Post`] from a slash-command [`CommandResponse`].
///
/// Returns `None` for non-ephemeral response types (such as [`CommandResponseType::InChannel`])
/// or when both `response.text` and structured attachments are empty.
#[must_use]
pub fn build_ephemeral_command_post(
    channel_id: Uuid,
    root_id: Option<Uuid>,
    response: &CommandResponse,
    now_ms: u64,
) -> Option<Post> {
    if !matches!(
        response.response_type,
        Some(CommandResponseType::Ephemeral) | None
    ) {
        return None;
    }

    let props = build_ephemeral_props(response);

    let post = Post {
        id: Uuid::new_v4(),
        channel_id,
        user_id: Uuid::nil(),
        root_id,
        original_id: None,
        message: response.text.clone(),
        kind: Some(EPHEMERAL_POST_TYPE.to_owned()),
        create_at: now_ms,
        update_at: None,
        edit_at: None,
        delete_at: None,
        is_pinned: false,
        reply_count: 0,
        last_reply_at: None,
        file_ids: Vec::new(),
        props,
        metadata: None,
    };

    let has_text = !kerm_app::sanitize_display_multiline_text(&response.text)
        .trim()
        .is_empty();
    let has_attachments = post
        .message_attachments()
        .iter()
        .any(attachment_is_renderable);
    if !has_text && !has_attachments {
        return None;
    }

    Some(post)
}

fn build_ephemeral_props(response: &CommandResponse) -> std::collections::BTreeMap<String, Value> {
    let mut props = response.props.clone();
    if !response.attachments.is_empty() {
        props.insert(
            "attachments".to_owned(),
            Value::Array(response.attachments.clone()),
        );
    }
    let trimmed_username = response.username.trim();
    if !trimmed_username.is_empty() {
        props.insert("from_bot".to_owned(), Value::String("true".to_owned()));
        props.insert(
            "override_username".to_owned(),
            Value::String(trimmed_username.to_owned()),
        );
    }
    props
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use kerm_chat_api::models::command::{CommandResponse, CommandResponseType};
    use serde_json::json;
    use uuid::Uuid;

    use super::build_ephemeral_command_post;
    use crate::messages::{AuthorKind, resolve_author};

    #[test]
    fn builds_ephemeral_post_for_ephemeral_and_none_response_types() {
        let ch = Uuid::from_u128(1);
        let root = Uuid::from_u128(2);
        let resp = CommandResponse {
            response_type: Some(CommandResponseType::Ephemeral),
            text: "Hello ephemeral".to_owned(),
            username: "  Helper Bot  ".to_owned(),
            ..CommandResponse::default()
        };

        let post = build_ephemeral_command_post(ch, Some(root), &resp, 1_700_000_000_000);
        assert!(post.is_some());
        if let Some(p) = post {
            assert!(!p.id.is_nil());
            assert_eq!(p.channel_id, ch);
            assert!(p.user_id.is_nil());
            assert_eq!(p.root_id, Some(root));
            assert_eq!(p.message, "Hello ephemeral");
            assert_eq!(p.create_at, 1_700_000_000_000);
            assert!(p.is_ephemeral());
            assert!(!p.is_system());
            assert!(p.is_from_bot());
            assert_eq!(p.author_override(), Some("Helper Bot"));
            let resolved = resolve_author(&p, None, &HashMap::new());
            assert_eq!(resolved.name.as_deref(), Some("Helper Bot"));
            assert_eq!(resolved.kind, AuthorKind::Bot);
        }

        let implicit = CommandResponse {
            response_type: None,
            text: "Implicit ephemeral".to_owned(),
            ..CommandResponse::default()
        };
        let implicit_post = build_ephemeral_command_post(ch, None, &implicit, 100);
        assert!(implicit_post.is_some());
        if let Some(p) = implicit_post {
            assert!(!p.is_from_bot());
            assert!(!p.is_from_integration());
            let resolved = resolve_author(&p, None, &HashMap::new());
            assert_eq!(resolved.name, None);
            assert_eq!(resolved.kind, AuthorKind::System);
        }
    }

    #[test]
    fn preserves_explicit_integration_props_without_username() {
        let ch = Uuid::from_u128(1);

        let mut bot_props = BTreeMap::new();
        bot_props.insert("from_bot".to_owned(), json!("true"));
        let bot_resp = CommandResponse {
            response_type: Some(CommandResponseType::Ephemeral),
            text: "Bot props preserved".to_owned(),
            props: bot_props,
            ..CommandResponse::default()
        };
        let bot_post = build_ephemeral_command_post(ch, None, &bot_resp, 100);
        assert!(bot_post.is_some());
        if let Some(p) = bot_post {
            assert!(p.is_from_bot());
            let resolved = resolve_author(&p, None, &HashMap::new());
            assert_eq!(resolved.kind, AuthorKind::Bot);
        }

        let mut webhook_props = BTreeMap::new();
        webhook_props.insert("from_webhook".to_owned(), json!("true"));
        let webhook_resp = CommandResponse {
            response_type: Some(CommandResponseType::Ephemeral),
            text: "Webhook props preserved".to_owned(),
            props: webhook_props,
            ..CommandResponse::default()
        };
        let webhook_post = build_ephemeral_command_post(ch, None, &webhook_resp, 200);
        assert!(webhook_post.is_some());
        if let Some(p) = webhook_post {
            assert!(p.is_from_integration());
            let resolved = resolve_author(&p, None, &HashMap::new());
            assert_eq!(resolved.kind, AuthorKind::Bot);
        }
    }

    #[test]
    fn skips_in_channel_unknown_and_empty_responses() {
        let ch = Uuid::from_u128(1);

        let in_channel = CommandResponse {
            response_type: Some(CommandResponseType::InChannel),
            text: "Public message".to_owned(),
            ..CommandResponse::default()
        };
        assert!(build_ephemeral_command_post(ch, None, &in_channel, 100).is_none());

        let unknown = CommandResponse {
            response_type: Some(CommandResponseType::Unknown("other".to_owned())),
            text: "Unknown".to_owned(),
            ..CommandResponse::default()
        };
        assert!(build_ephemeral_command_post(ch, None, &unknown, 100).is_none());

        let empty = CommandResponse {
            response_type: Some(CommandResponseType::Ephemeral),
            text: "   ".to_owned(),
            ..CommandResponse::default()
        };
        assert!(build_ephemeral_command_post(ch, None, &empty, 100).is_none());

        let ansi_only = CommandResponse {
            response_type: Some(CommandResponseType::Ephemeral),
            text: "\x1b[31m\x1b[0m".to_owned(),
            ..CommandResponse::default()
        };
        assert!(build_ephemeral_command_post(ch, None, &ansi_only, 100).is_none());

        let non_renderable_top_level = CommandResponse {
            response_type: Some(CommandResponseType::Ephemeral),
            attachments: vec![json!({})],
            ..CommandResponse::default()
        };
        assert!(build_ephemeral_command_post(ch, None, &non_renderable_top_level, 100).is_none());
    }

    #[test]
    fn supports_attachments_only_and_props_attachments_fallback() {
        let ch = Uuid::from_u128(1);

        let top_level_att = CommandResponse {
            response_type: Some(CommandResponseType::Ephemeral),
            attachments: vec![json!({ "title": "Poll Created", "text": "Vote now" })],
            ..CommandResponse::default()
        };
        let post = build_ephemeral_command_post(ch, None, &top_level_att, 200);
        assert!(post.is_some());
        if let Some(p) = post {
            assert_eq!(p.message, "");
            assert_eq!(p.message_attachments().len(), 1);
            assert_eq!(
                p.message_attachments()[0].title.as_deref(),
                Some("Poll Created")
            );
        }

        let mut props = BTreeMap::new();
        props.insert(
            "attachments".to_owned(),
            json!([{ "fallback": "From props" }]),
        );
        let props_att = CommandResponse {
            response_type: Some(CommandResponseType::Ephemeral),
            props,
            ..CommandResponse::default()
        };
        let props_post = build_ephemeral_command_post(ch, None, &props_att, 300);
        assert!(props_post.is_some());
        if let Some(p) = props_post {
            assert_eq!(p.message_attachments().len(), 1);
            assert_eq!(
                p.message_attachments()[0].fallback.as_deref(),
                Some("From props")
            );
        }

        let mut non_renderable_props = BTreeMap::new();
        non_renderable_props.insert("attachments".to_owned(), json!([{}]));
        let empty_props_att = CommandResponse {
            response_type: Some(CommandResponseType::Ephemeral),
            props: non_renderable_props,
            ..CommandResponse::default()
        };
        assert!(build_ephemeral_command_post(ch, None, &empty_props_att, 400).is_none());
    }
}
