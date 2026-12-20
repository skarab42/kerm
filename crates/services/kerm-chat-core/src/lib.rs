//! Headless, UI-agnostic, and locale-agnostic chat domain core for `kerm-chat`.

pub mod attachments;
pub mod command;
pub mod config;
pub mod domain;
pub mod drafts;
pub mod loader;
pub mod lookup;
pub mod markdown;
pub mod messages;
pub mod model;
pub mod notify;
pub mod onboarding;
pub mod permalink;
pub mod reactions;
pub mod realtime;
pub mod reminders;
pub mod scheduled;
pub mod sidebar;
pub mod sync;
pub mod thread;
pub mod threads_view;
pub mod typing;
pub mod validation;

pub use validation::{
    DEFAULT_MAX_POST_SIZE, POST_LENGTH_WARNING_REMAINING, PostLengthStatus, check_post_length,
};
