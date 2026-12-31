//! UI-agnostic message buffer, pagination, author grouping/resolution, and attachment helpers.

pub mod author;
pub mod buffer;
pub mod ephemeral;
pub mod extras;
pub mod media_visibility;
pub mod priority;
pub mod voice;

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
    media_visibility::{
        COLLAPSE_PREVIEWS_PREF, DISPLAY_SETTINGS_CATEGORY, MediaCollapseState,
        build_collapse_previews_pref, parse_collapse_previews_pref,
    },
    priority::{
        ACK_UNACK_WINDOW_MS, AckActionState, ComposerPriority, PriorityParseError,
        can_unacknowledge, normalize_scoped_priority, parse_priority_command_arg,
        resolve_ack_action, sort_acknowledgements,
    },
    voice::{
        VOICE_TRANSCRIPT_COLLAPSE_CHARS, VoiceTranscriptState, format_voice_duration,
        post_has_truncatable_voice_transcript, post_voice_transcript_text,
        resolve_voice_transcript, voice_duration_secs,
    },
};
