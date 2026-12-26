//! Partial edit payload merging helpers for [`super::PostBuffer`].

use kerm_chat_api::models::post::Post;

/// Replaces `existing` with `incoming` while preserving reply counts and metadata omitted by
/// partial edit events.
pub fn merge_edited_post(existing: &mut Post, mut incoming: Post) {
    if incoming.reply_count == 0 {
        incoming.reply_count = existing.reply_count;
    }
    if incoming.last_reply_at.is_none() {
        incoming.last_reply_at = existing.last_reply_at;
    }
    preserve_missing_metadata(existing, &mut incoming);
    *existing = incoming;
}

/// Preserves reactions and file attachments from `existing` when `incoming` omits them.
pub fn preserve_missing_metadata(existing: &mut Post, incoming: &mut Post) {
    match (&mut incoming.metadata, &mut existing.metadata) {
        (None, Some(_)) => incoming.metadata = existing.metadata.take(),
        (Some(in_meta), Some(ex_meta)) => {
            if in_meta.reactions.is_empty() && !ex_meta.reactions.is_empty() {
                in_meta.reactions = std::mem::take(&mut ex_meta.reactions);
            }
            if in_meta.files.is_empty() && !ex_meta.files.is_empty() {
                in_meta.files = std::mem::take(&mut ex_meta.files);
            }
            if in_meta.priority.is_none() && ex_meta.priority.is_some() {
                in_meta.priority = ex_meta.priority.take();
            }
            if in_meta.acknowledgements.is_empty() && !ex_meta.acknowledgements.is_empty() {
                in_meta.acknowledgements = std::mem::take(&mut ex_meta.acknowledgements);
            }
        }
        _ => {}
    }
}
