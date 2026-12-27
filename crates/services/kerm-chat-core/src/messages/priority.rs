//! Message priority composer state, `/priority` argument parsing, and acknowledgement rules.

use kerm_chat_api::models::post::{Post, PostAcknowledgement, PostPriority, PostPriorityLevel};
use thiserror::Error;
use uuid::Uuid;

/// Mattermost/kChat window (5 minutes) during which a user may undo their own acknowledgement.
pub const ACK_UNACK_WINDOW_MS: u64 = 5 * 60 * 1_000;

/// Returns `true` when an acknowledgement recorded at `acknowledged_at_ms` is still within the
/// 5-minute undo window at `now_ms`.
#[must_use]
pub const fn can_unacknowledge(acknowledged_at_ms: u64, now_ms: u64) -> bool {
    now_ms.saturating_sub(acknowledged_at_ms) < ACK_UNACK_WINDOW_MS
}

/// Available acknowledgement action for a given post and viewing user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AckActionState {
    /// Post does not request acknowledgements.
    NotRequested,
    /// Post was authored by the viewing user (authors cannot acknowledge their own posts).
    OwnPost,
    /// Viewing user has not acknowledged the post yet and may acknowledge it.
    CanAck,
    /// Viewing user acknowledged the post within the 5-minute undo window and may unacknowledge.
    CanUnack {
        /// Timestamp (Unix ms) when the acknowledgement was recorded.
        acknowledged_at: u64,
    },
    /// Viewing user acknowledged the post more than 5 minutes ago; undo is no longer permitted.
    LockedAfterWindow {
        /// Timestamp (Unix ms) when the acknowledgement was recorded.
        acknowledged_at: u64,
    },
}

/// Resolves the acknowledgement action available to `me_id` on `post` at `now_ms`.
#[must_use]
pub fn resolve_ack_action(post: &Post, me_id: Uuid, now_ms: u64) -> AckActionState {
    if !post.requests_acknowledgement() {
        return AckActionState::NotRequested;
    }
    if post.user_id == me_id {
        return AckActionState::OwnPost;
    }
    let Some(ack) = post.acknowledgements().iter().find(|a| a.user_id == me_id) else {
        return AckActionState::CanAck;
    };
    if can_unacknowledge(ack.acknowledged_at, now_ms) {
        AckActionState::CanUnack {
            acknowledged_at: ack.acknowledged_at,
        }
    } else {
        AckActionState::LockedAfterWindow {
            acknowledged_at: ack.acknowledged_at,
        }
    }
}

/// Sorts `acks` in-place in deterministic ascending order by `(acknowledged_at, user_id)`.
pub fn sort_acknowledgements(acks: &mut [PostAcknowledgement]) {
    acks.sort_by_key(|a| (a.acknowledged_at, a.user_id));
}

/// Normalizes an optional [`PostPriority`] scoped to a channel or thread target:
/// - Thread targets (`root_id.is_some()`) always return `None`.
/// - Channel targets (`root_id.is_none()`) apply [`PostPriority::normalized`].
#[must_use]
pub const fn normalize_scoped_priority(
    root_id: Option<Uuid>,
    priority: Option<PostPriority>,
) -> Option<PostPriority> {
    if root_id.is_some() {
        return None;
    }
    match priority {
        Some(priority) => priority.normalized(),
        None => None,
    }
}

/// Composer-side message priority and delivery option state enforcing Mattermost invariants.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ComposerPriority {
    /// Selected priority level (`Standard`, `Important`, or `Urgent`).
    pub level: PostPriorityLevel,
    /// Whether recipients are asked to acknowledge the message (`Important` or `Urgent` only).
    pub requested_ack: bool,
    /// Whether persistent notifications are enabled (`Urgent` only).
    pub persistent_notifications: bool,
}

impl ComposerPriority {
    /// Returns `true` when the priority level is [`PostPriorityLevel::Standard`].
    #[must_use]
    pub const fn is_standard(&self) -> bool {
        self.level.is_standard()
    }

    /// Sets the priority level, automatically clearing flags incompatible with `level`:
    /// - `Standard` clears both `requested_ack` and `persistent_notifications`.
    /// - `Important` clears `persistent_notifications`.
    pub const fn set_level(&mut self, level: PostPriorityLevel) {
        self.level = level;
        match level {
            PostPriorityLevel::Standard => {
                self.requested_ack = false;
                self.persistent_notifications = false;
            }
            PostPriorityLevel::Important => {
                self.persistent_notifications = false;
            }
            PostPriorityLevel::Urgent => {}
        }
    }

    /// Enables or disables acknowledgement requests (ignored when level is `Standard`).
    pub const fn set_requested_ack(&mut self, enabled: bool) {
        self.requested_ack = !self.level.is_standard() && enabled;
    }

    /// Enables or disables persistent notifications (ignored unless level is `Urgent`).
    pub const fn set_persistent_notifications(&mut self, enabled: bool) {
        self.persistent_notifications = matches!(self.level, PostPriorityLevel::Urgent) && enabled;
    }

    /// Builds a normalized [`ComposerPriority`] from an optional API [`PostPriority`].
    ///
    /// Incompatible wire flags are cleared to enforce Mattermost invariants (`Standard` clears
    /// both flags; `Important` clears `persistent_notifications`).
    #[must_use]
    pub const fn from_api_priority(priority: Option<&PostPriority>) -> Self {
        let mut state = Self {
            level: PostPriorityLevel::Standard,
            requested_ack: false,
            persistent_notifications: false,
        };
        let Some(priority) = priority else {
            return state;
        };
        state.set_level(priority.priority);
        state.set_requested_ack(priority.requested_ack);
        state.set_persistent_notifications(priority.persistent_notifications);
        state
    }

    /// Converts the composer state into a normalized API [`PostPriority`], returning `None` for
    /// standard messages.
    #[must_use]
    pub const fn to_api_priority(&self) -> Option<PostPriority> {
        PostPriority {
            priority: self.level,
            requested_ack: self.requested_ack,
            persistent_notifications: self.persistent_notifications,
        }
        .normalized()
    }

    /// Resets the composer priority back to `Standard` with all flags cleared.
    pub const fn reset(&mut self) {
        self.level = PostPriorityLevel::Standard;
        self.requested_ack = false;
        self.persistent_notifications = false;
    }
}

/// Validation errors returned by [`parse_priority_command_arg`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PriorityParseError {
    /// First token was missing or not a recognized priority level.
    #[error("unknown priority level: {0}")]
    UnknownLevel(String),
    /// Additional token was not a recognized priority flag.
    #[error("unknown priority flag: {0}")]
    UnknownFlag(String),
    /// `ack` flag was combined with `standard` priority.
    #[error("acknowledgement requires important or urgent priority")]
    AckRequiresElevatedPriority,
    /// `persistent` flag was combined with non-`urgent` priority.
    #[error("persistent notifications require urgent priority")]
    PersistentRequiresUrgent,
}

/// Parses `/priority <level> [flags...]` arguments (case-insensitive).
///
/// Supported levels: `standard` (`normal`, `off`, `clear`), `important`, `urgent`.
/// Supported flags: `ack` (`important`/`urgent`), `persistent` (`urgent` only).
///
/// # Errors
///
/// Returns [`PriorityParseError`] when the level or any flag is unknown or incompatible.
pub fn parse_priority_command_arg(raw: &str) -> Result<ComposerPriority, PriorityParseError> {
    let mut tokens = raw.split_whitespace();
    let Some(level_raw) = tokens.next() else {
        return Err(PriorityParseError::UnknownLevel(String::new()));
    };
    let level = match level_raw.to_ascii_lowercase().as_str() {
        "standard" | "normal" | "off" | "clear" => PostPriorityLevel::Standard,
        "important" => PostPriorityLevel::Important,
        "urgent" => PostPriorityLevel::Urgent,
        _ => return Err(PriorityParseError::UnknownLevel(level_raw.to_owned())),
    };

    let mut priority = ComposerPriority {
        level,
        requested_ack: false,
        persistent_notifications: false,
    };

    for flag in tokens {
        match flag.to_ascii_lowercase().as_str() {
            "ack" | "acknowledgement" | "acknowledgment" => {
                if priority.level.is_standard() {
                    return Err(PriorityParseError::AckRequiresElevatedPriority);
                }
                priority.requested_ack = true;
            }
            "persistent" | "persist" => {
                if !matches!(priority.level, PostPriorityLevel::Urgent) {
                    return Err(PriorityParseError::PersistentRequiresUrgent);
                }
                priority.persistent_notifications = true;
            }
            _ => return Err(PriorityParseError::UnknownFlag(flag.to_owned())),
        }
    }

    Ok(priority)
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::post::{Post, PostAcknowledgement, PostPriority, PostPriorityLevel};
    use serde_json::json;
    use uuid::Uuid;

    use super::{
        ACK_UNACK_WINDOW_MS, AckActionState, ComposerPriority, PriorityParseError,
        can_unacknowledge, normalize_scoped_priority, parse_priority_command_arg,
        resolve_ack_action, sort_acknowledgements,
    };

    fn make_post(
        author: Uuid,
        requested_ack: bool,
        acks: &[(Uuid, u64)],
    ) -> Result<Post, serde_json::Error> {
        let ack_json: Vec<serde_json::Value> = acks
            .iter()
            .map(|(uid, ts)| {
                json!({
                    "user_id": uid,
                    "post_id": Uuid::from_u128(1),
                    "acknowledged_at": ts
                })
            })
            .collect();
        serde_json::from_value(json!({
            "id": Uuid::from_u128(1),
            "channel_id": Uuid::from_u128(2),
            "user_id": author,
            "message": "please confirm",
            "create_at": 1_700_000_000_000_u64,
            "metadata": {
                "priority": {
                    "priority": "important",
                    "requested_ack": requested_ack
                },
                "acknowledgements": ack_json
            }
        }))
    }

    #[test]
    fn can_unacknowledge_enforces_strict_five_minute_boundary() {
        let ack_at = 1_000_000_u64;
        assert!(can_unacknowledge(ack_at, ack_at));
        assert!(can_unacknowledge(ack_at, ack_at - 1_000));
        assert!(can_unacknowledge(ack_at, ack_at + ACK_UNACK_WINDOW_MS - 1));
        assert!(!can_unacknowledge(ack_at, ack_at + ACK_UNACK_WINDOW_MS));
        assert!(!can_unacknowledge(ack_at, ack_at + ACK_UNACK_WINDOW_MS + 1));
    }

    #[test]
    fn resolve_ack_action_handles_all_states() -> Result<(), serde_json::Error> {
        let author = Uuid::from_u128(10);
        let me = Uuid::from_u128(20);
        let now = 2_000_000_u64;

        let no_req = make_post(author, false, &[])?;
        assert_eq!(
            resolve_ack_action(&no_req, me, now),
            AckActionState::NotRequested
        );

        let own = make_post(me, true, &[])?;
        assert_eq!(resolve_ack_action(&own, me, now), AckActionState::OwnPost);

        let unacked = make_post(author, true, &[])?;
        assert_eq!(
            resolve_ack_action(&unacked, me, now),
            AckActionState::CanAck
        );

        let recent_ack_at = now - 60_000;
        let can_unack = make_post(author, true, &[(me, recent_ack_at)])?;
        assert_eq!(
            resolve_ack_action(&can_unack, me, now),
            AckActionState::CanUnack {
                acknowledged_at: recent_ack_at
            }
        );

        let old_ack_at = now - ACK_UNACK_WINDOW_MS;
        let locked = make_post(author, true, &[(me, old_ack_at)])?;
        assert_eq!(
            resolve_ack_action(&locked, me, now),
            AckActionState::LockedAfterWindow {
                acknowledged_at: old_ack_at
            }
        );
        Ok(())
    }

    #[test]
    fn sort_acknowledgements_orders_by_timestamp_then_user_id() {
        let post_id = Uuid::from_u128(1);
        let ack = |user_id: u128, acknowledged_at: u64| PostAcknowledgement {
            user_id: Uuid::from_u128(user_id),
            post_id,
            acknowledged_at,
        };

        // Empty slice is a no-op.
        let mut empty: Vec<PostAcknowledgement> = Vec::new();
        sort_acknowledgements(&mut empty);
        assert_eq!(empty, []);

        // Single-item slice is preserved.
        let mut single = vec![ack(10, 1_000)];
        sort_acknowledgements(&mut single);
        assert_eq!(single, vec![ack(10, 1_000)]);

        // Multiple items sort ascending by timestamp, breaking ties by user_id ascending.
        let mut acks = vec![
            ack(30, 2_000),
            ack(50, 1_000),
            ack(10, 2_000),
            ack(20, 2_000),
            ack(40, 3_000),
        ];
        sort_acknowledgements(&mut acks);
        assert_eq!(
            acks,
            vec![
                ack(50, 1_000),
                ack(10, 2_000),
                ack(20, 2_000),
                ack(30, 2_000),
                ack(40, 3_000),
            ]
        );
    }

    #[test]
    fn composer_priority_enforces_invariants_and_resets() {
        let mut p = ComposerPriority::default();
        assert!(p.is_standard());
        assert_eq!(p.to_api_priority(), None);

        // Flags ignored on Standard.
        p.set_requested_ack(true);
        p.set_persistent_notifications(true);
        assert!(!p.requested_ack);
        assert!(!p.persistent_notifications);

        // Urgent allows both flags.
        p.set_level(PostPriorityLevel::Urgent);
        assert!(!p.is_standard());
        p.set_requested_ack(true);
        p.set_persistent_notifications(true);
        assert_eq!(
            p.to_api_priority(),
            Some(PostPriority {
                priority: PostPriorityLevel::Urgent,
                requested_ack: true,
                persistent_notifications: true,
            })
        );

        // Downgrading Urgent -> Important clears persistent_notifications, keeps requested_ack.
        p.set_level(PostPriorityLevel::Important);
        assert!(p.requested_ack);
        assert!(!p.persistent_notifications);
        p.set_persistent_notifications(true);
        assert!(!p.persistent_notifications);
        assert_eq!(
            p.to_api_priority(),
            Some(PostPriority {
                priority: PostPriorityLevel::Important,
                requested_ack: true,
                persistent_notifications: false,
            })
        );

        // Downgrading to Standard clears both flags.
        p.set_level(PostPriorityLevel::Standard);
        assert!(!p.requested_ack);
        assert!(!p.persistent_notifications);
        assert_eq!(p.to_api_priority(), None);

        // Reset restores Standard.
        p.set_level(PostPriorityLevel::Urgent);
        p.set_requested_ack(true);
        p.set_persistent_notifications(true);
        p.reset();
        assert_eq!(p, ComposerPriority::default());
    }

    #[test]
    fn composer_priority_from_api_priority_normalizes_and_round_trips() {
        assert_eq!(
            ComposerPriority::from_api_priority(None),
            ComposerPriority::default()
        );
        assert_eq!(
            ComposerPriority::from_api_priority(Some(&PostPriority {
                priority: PostPriorityLevel::Standard,
                requested_ack: true,
                persistent_notifications: true,
            })),
            ComposerPriority::default()
        );
        assert_eq!(
            ComposerPriority::from_api_priority(Some(&PostPriority {
                priority: PostPriorityLevel::Important,
                requested_ack: true,
                persistent_notifications: true,
            })),
            ComposerPriority {
                level: PostPriorityLevel::Important,
                requested_ack: true,
                persistent_notifications: false,
            }
        );

        let urgent = PostPriority {
            priority: PostPriorityLevel::Urgent,
            requested_ack: true,
            persistent_notifications: true,
        };
        let composer = ComposerPriority::from_api_priority(Some(&urgent));
        assert_eq!(composer.to_api_priority(), Some(urgent));
    }

    #[test]
    fn normalize_scoped_priority_normalizes_channel_and_strips_thread() {
        let root = Uuid::from_u128(99);
        assert_eq!(normalize_scoped_priority(None, None), None);
        assert_eq!(
            normalize_scoped_priority(
                None,
                Some(PostPriority {
                    priority: PostPriorityLevel::Standard,
                    requested_ack: true,
                    persistent_notifications: true,
                })
            ),
            None
        );
        assert_eq!(
            normalize_scoped_priority(
                None,
                Some(PostPriority {
                    priority: PostPriorityLevel::Important,
                    requested_ack: true,
                    persistent_notifications: true,
                })
            ),
            Some(PostPriority {
                priority: PostPriorityLevel::Important,
                requested_ack: true,
                persistent_notifications: false,
            })
        );
        assert_eq!(
            normalize_scoped_priority(
                Some(root),
                Some(PostPriority {
                    priority: PostPriorityLevel::Urgent,
                    requested_ack: true,
                    persistent_notifications: true,
                })
            ),
            None
        );
    }

    #[test]
    fn parse_priority_command_arg_parses_valid_inputs() {
        for raw in ["standard", "NORMAL", "off", "clear"] {
            assert_eq!(
                parse_priority_command_arg(raw),
                Ok(ComposerPriority::default()),
                "raw={raw}"
            );
        }

        assert_eq!(
            parse_priority_command_arg("important"),
            Ok(ComposerPriority {
                level: PostPriorityLevel::Important,
                requested_ack: false,
                persistent_notifications: false,
            })
        );
        assert_eq!(
            parse_priority_command_arg("  IMPORTANT  ACK "),
            Ok(ComposerPriority {
                level: PostPriorityLevel::Important,
                requested_ack: true,
                persistent_notifications: false,
            })
        );
        assert_eq!(
            parse_priority_command_arg("urgent persistent ack"),
            Ok(ComposerPriority {
                level: PostPriorityLevel::Urgent,
                requested_ack: true,
                persistent_notifications: true,
            })
        );
    }

    #[test]
    fn parse_priority_command_arg_rejects_invalid_combinations() {
        assert_eq!(
            parse_priority_command_arg(""),
            Err(PriorityParseError::UnknownLevel(String::new()))
        );
        assert_eq!(
            parse_priority_command_arg("critical"),
            Err(PriorityParseError::UnknownLevel("critical".to_owned()))
        );
        assert_eq!(
            parse_priority_command_arg("standard ack"),
            Err(PriorityParseError::AckRequiresElevatedPriority)
        );
        assert_eq!(
            parse_priority_command_arg("important persistent"),
            Err(PriorityParseError::PersistentRequiresUrgent)
        );
        assert_eq!(
            parse_priority_command_arg("urgent bogus"),
            Err(PriorityParseError::UnknownFlag("bogus".to_owned()))
        );
    }
}
