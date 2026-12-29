//! Headless, UI-agnostic, and locale-agnostic chat domain core for `kerm-chat`.

pub mod attachments;
pub mod channel_info;
pub mod channel_lifecycle;
pub mod command;
pub mod composer_format;
pub mod config;
pub mod domain;
pub mod drafts;
pub mod edit_history;
pub mod endpoints;
pub mod forward;
pub mod loader;
pub mod lookup;
pub mod markdown;
pub mod messages;
pub mod model;
pub mod move_thread;
pub mod notify;
pub mod onboarding;
pub mod permalink;
pub mod reactions;
pub mod realtime;
pub mod reminders;
pub mod scheduled;
pub mod search;
pub mod sidebar;
pub mod sync;
pub mod thread;
pub mod threads_view;
pub mod typing;
pub mod validation;

pub use messages::{
    ACK_UNACK_WINDOW_MS, AckActionState, ComposerPriority, PriorityParseError, can_unacknowledge,
    normalize_scoped_priority, parse_priority_command_arg, resolve_ack_action,
    sort_acknowledgements,
};
pub use sidebar::{SIDEBAR_SECTION_EXPAND_STEP, SIDEBAR_SECTION_INITIAL_LIMIT};
pub use validation::{
    BroadcastMention, DEFAULT_MAX_POST_SIZE, NOTIFY_ALL_MEMBERS_THRESHOLD,
    POST_LENGTH_WARNING_REMAINING, PostLengthStatus, channel_requires_broadcast_confirm,
    check_post_length, detect_broadcast_mentions, format_broadcast_mentions,
};
