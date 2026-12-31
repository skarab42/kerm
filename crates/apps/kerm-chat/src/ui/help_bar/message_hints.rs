//! Contextual help-bar key hints for a selected message in the channel or thread stream.

use kerm_chat_api::models::post::Post;
use kerm_chat_core::{
    attachments as att,
    markdown::extract_fenced_code_blocks,
    messages::{AckActionState, post_has_truncatable_voice_transcript, resolve_ack_action},
};
use kerm_tui::CommonGlobalAction;
use rust_i18n::t;

use super::{pair_key, push_key};
use crate::{
    keymap::ChatMessagesAction,
    state::{AppState, FocusPane},
};

pub(super) fn message_drop_priority(km: &crate::keymap::ChatKeymap) -> Vec<String> {
    [
        ChatMessagesAction::EditHistory,
        ChatMessagesAction::MoveThread,
        ChatMessagesAction::ForwardPost,
        ChatMessagesAction::CopyPermalink,
        ChatMessagesAction::MarkUnread,
        ChatMessagesAction::Remind,
        ChatMessagesAction::PinPost,
        ChatMessagesAction::Bookmark,
        ChatMessagesAction::ViewInfoCard,
        ChatMessagesAction::CopyCode,
        ChatMessagesAction::Copy,
        ChatMessagesAction::Delete,
        ChatMessagesAction::Edit,
        ChatMessagesAction::React,
        ChatMessagesAction::OpenThread,
    ]
    .into_iter()
    .filter_map(|action| km.messages.primary_key(action))
    .collect()
}

pub(super) fn selected_post_for_help(state: &AppState) -> Option<&Post> {
    let in_thread = match state.focus {
        FocusPane::Messages => false,
        FocusPane::ThreadMessages => true,
        _ => return None,
    };
    state.selected_post(in_thread)
}

pub(super) fn selected_message_help_entries(
    state: &AppState,
    post: Option<&Post>,
    in_thread: bool,
) -> Vec<(String, String)> {
    let km = &state.keymap;
    let mut items = Vec::new();
    push_message_action_keys(&mut items, state, post, in_thread);
    append_media_help_keys(&mut items, state, post, in_thread);
    if let Some(post) = post
        && state
            .stream_ref(in_thread)
            .is_some_and(|s| s.post_has_horizontal_overflow(post.id))
    {
        push_key(
            &mut items,
            pair_key(
                km.messages.primary_key(ChatMessagesAction::ScrollLeft),
                km.messages.primary_key(ChatMessagesAction::ScrollRight),
            ),
            "help.pan",
        );
    }
    if in_thread {
        push_key(
            &mut items,
            km.common.global.primary_key(CommonGlobalAction::Dismiss),
            "help.close",
        );
    }
    items
}

fn push_copy_code_key_if_present(
    items: &mut Vec<(String, String)>,
    km: &crate::keymap::ChatKeymap,
    post: Option<&Post>,
) {
    if post.is_some_and(|p| !extract_fenced_code_blocks(&p.message).is_empty()) {
        push_key(
            items,
            km.messages.primary_key(ChatMessagesAction::CopyCode),
            "help.copy_code",
        );
    }
}

fn push_info_card_key_if_present(
    items: &mut Vec<(String, String)>,
    km: &crate::keymap::ChatKeymap,
    post: Option<&Post>,
) {
    if post.is_some_and(|p| p.info_card().is_some()) {
        push_key(
            items,
            km.messages.primary_key(ChatMessagesAction::ViewInfoCard),
            "help.info_card",
        );
    }
}

fn push_message_action_keys(
    items: &mut Vec<(String, String)>,
    state: &AppState,
    post: Option<&Post>,
    in_thread: bool,
) {
    let km = &state.keymap;
    if post.is_some_and(Post::is_ephemeral) {
        for (action, label) in [
            (ChatMessagesAction::Delete, "help.dismiss"),
            (ChatMessagesAction::Copy, "help.copy"),
        ] {
            push_key(items, km.messages.primary_key(action), label);
        }
        push_copy_code_key_if_present(items, km, post);
        push_info_card_key_if_present(items, km, post);
        return;
    }
    if !in_thread {
        push_key(
            items,
            km.messages.primary_key(ChatMessagesAction::OpenThread),
            "help.thread",
        );
    }
    for (action, label) in [
        (ChatMessagesAction::Edit, "help.edit"),
        (ChatMessagesAction::Delete, "help.delete"),
        (ChatMessagesAction::React, "help.react"),
        (ChatMessagesAction::Copy, "help.copy"),
        (ChatMessagesAction::Bookmark, "help.bookmark"),
        (ChatMessagesAction::PinPost, "help.pin"),
        (ChatMessagesAction::Remind, "help.remind"),
        (ChatMessagesAction::ForwardPost, "help.forward"),
        (ChatMessagesAction::MoveThread, "help.move_thread"),
        (ChatMessagesAction::MarkUnread, "help.unread"),
        (ChatMessagesAction::CopyPermalink, "help.copy_link"),
    ] {
        push_key(items, km.messages.primary_key(action), label);
    }
    push_copy_code_key_if_present(items, km, post);
    push_info_card_key_if_present(items, km, post);
    if let Some(post) = post {
        if matches!(
            kerm_chat_core::edit_history::check_edit_history_eligibility(post),
            kerm_chat_core::edit_history::EditHistoryEligibility::Allowed { .. }
        ) {
            push_key(
                items,
                km.messages.primary_key(ChatMessagesAction::EditHistory),
                "help.edit_history",
            );
        }
        append_ack_help_keys(items, state, post);
    }
}

fn append_ack_help_keys(items: &mut Vec<(String, String)>, state: &AppState, post: &Post) {
    let acks = post.acknowledgements();
    if !post.requests_acknowledgement() && acks.is_empty() {
        return;
    }
    let km = &state.keymap;
    if let Some(me) = state.me.as_ref() {
        let now_ms = crate::format::current_unix_ms();
        match resolve_ack_action(post, me.id, now_ms) {
            AckActionState::CanAck => {
                push_key(
                    items,
                    km.messages.primary_key(ChatMessagesAction::AcknowledgePost),
                    "help.acknowledge",
                );
            }
            AckActionState::CanUnack { .. } => {
                push_key(
                    items,
                    km.messages.primary_key(ChatMessagesAction::AcknowledgePost),
                    "help.unacknowledge",
                );
            }
            AckActionState::NotRequested
            | AckActionState::OwnPost
            | AckActionState::LockedAfterWindow { .. } => {}
        }
    }
    if let Some(key) = km
        .messages
        .primary_key(ChatMessagesAction::ViewAcknowledgements)
    {
        let count = acks.len();
        let label = if count > 0 {
            t!("help.acks_count", count = count).into_owned()
        } else {
            t!("help.acks").into_owned()
        };
        items.push((key, label));
    }
}

fn append_media_help_keys(
    items: &mut Vec<(String, String)>,
    state: &AppState,
    post: Option<&Post>,
    in_thread: bool,
) {
    let Some(post) = post else {
        return;
    };
    let sub = state.active_server().map_or("", |s| s.name.as_str());
    let open_label = if post.is_voice() {
        "help.play"
    } else {
        "help.open"
    };
    let checks = [
        (
            !att::extract_permalink_targets(post, sub).is_empty(),
            ChatMessagesAction::JumpPermalink,
            "help.goto",
        ),
        (
            att::post_has_previewable(post),
            ChatMessagesAction::PreviewMedia,
            "help.preview",
        ),
        (
            att::post_has_openable(post),
            ChatMessagesAction::OpenMedia,
            open_label,
        ),
        (
            att::first_post_file(post).is_some(),
            ChatMessagesAction::SaveMedia,
            "help.save",
        ),
    ];
    for (enabled, action, label) in checks {
        if enabled {
            push_key(items, state.keymap.messages.primary_key(action), label);
        }
    }
    append_space_toggle_help_key(items, state, post, in_thread);
}

fn append_space_toggle_help_key(
    items: &mut Vec<(String, String)>,
    state: &AppState,
    post: &Post,
    in_thread: bool,
) {
    let label = if post_has_truncatable_voice_transcript(post) {
        let expanded = state
            .stream_ref(in_thread)
            .is_some_and(|s| s.is_transcript_expanded(post.id));
        if expanded {
            "help.transcript_less"
        } else {
            "help.transcript_more"
        }
    } else {
        let items = att::collect_post_collapsible_items(post);
        if items.is_empty() {
            return;
        }
        let expanded_count = items
            .iter()
            .filter(|item| match item {
                att::CollapsiblePostItem::Embed { .. } => {
                    state.media_collapse.is_embed_expanded(post.id)
                }
                att::CollapsiblePostItem::Image(img) => {
                    state.media_collapse.is_image_expanded(post.id, &img.url)
                }
            })
            .count();
        if expanded_count == items.len() {
            "help.collapse_preview"
        } else if expanded_count == 0 {
            "help.expand_preview"
        } else {
            "help.toggle_preview"
        }
    };
    push_key(
        items,
        state
            .keymap
            .messages
            .primary_key(ChatMessagesAction::ToggleTranscript),
        label,
    );
}
