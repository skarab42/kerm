//! UI-agnostic message buffer, pagination, author grouping/resolution, and attachment helpers.

pub mod author;
pub mod buffer;
pub mod ephemeral;
pub mod extras;

pub use self::{
    author::{
        AUTHOR_GROUP_WINDOW_MS, AuthorGroupKey, AuthorKind, ResolvedAuthor, is_same_author_group,
        post_is_bot, resolve_author,
    },
    buffer::{
        PostBuffer, extract_channel_root_posts, is_deleted_post, merge_edited_post,
        next_pagination_state, next_selected_post_id, preserve_missing_metadata,
        rollback_read_receipt,
    },
    ephemeral::build_ephemeral_command_post,
    extras::{
        AttachmentColor, attachment_is_renderable, parse_attachment_color,
        post_has_renderable_extras,
    },
};
