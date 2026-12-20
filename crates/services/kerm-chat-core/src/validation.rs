//! Pure, UI-agnostic post length validation helpers.

/// Default Mattermost / Infomaniak kChat maximum post length in Unicode characters (`MaxPostSize`).
pub const DEFAULT_MAX_POST_SIZE: usize = 16_383;

/// Remaining-character threshold (inclusive) at which the composer displays a live length warning.
pub const POST_LENGTH_WARNING_REMAINING: usize = 500;

/// Validation status for a post body against the active workspace's `MaxPostSize` limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostLengthStatus {
    /// Post length is well within the maximum limit.
    Ok,
    /// Post length is within [`POST_LENGTH_WARNING_REMAINING`] characters of `max` (inclusive).
    Warning {
        /// Current character count (Unicode scalar values).
        current: usize,
        /// Workspace maximum allowed character count.
        max: usize,
        /// Remaining characters before exceeding `max`.
        remaining: usize,
    },
    /// Post length strictly exceeds `max`.
    Exceeded {
        /// Current character count (Unicode scalar values).
        current: usize,
        /// Workspace maximum allowed character count.
        max: usize,
        /// Number of characters over `max`.
        over_by: usize,
    },
}

/// Checks `text`'s Unicode scalar value count (`text.chars().count()`) against `max_post_size`.
#[must_use]
pub fn check_post_length(text: &str, max_post_size: usize) -> PostLengthStatus {
    let current = text.chars().count();
    if current > max_post_size {
        return PostLengthStatus::Exceeded {
            current,
            max: max_post_size,
            over_by: current.saturating_sub(max_post_size),
        };
    }
    let remaining = max_post_size.saturating_sub(current);
    if current > 0 && remaining <= POST_LENGTH_WARNING_REMAINING {
        return PostLengthStatus::Warning {
            current,
            max: max_post_size,
            remaining,
        };
    }
    PostLengthStatus::Ok
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_MAX_POST_SIZE, POST_LENGTH_WARNING_REMAINING, PostLengthStatus, check_post_length,
    };

    #[test]
    fn empty_and_well_below_limit_are_ok() {
        assert_eq!(
            check_post_length("", DEFAULT_MAX_POST_SIZE),
            PostLengthStatus::Ok
        );
        assert_eq!(check_post_length("", 100), PostLengthStatus::Ok);
        assert_eq!(
            check_post_length("hello world", DEFAULT_MAX_POST_SIZE),
            PostLengthStatus::Ok
        );
        let just_before_warning =
            "a".repeat(DEFAULT_MAX_POST_SIZE - POST_LENGTH_WARNING_REMAINING - 1);
        assert_eq!(
            check_post_length(&just_before_warning, DEFAULT_MAX_POST_SIZE),
            PostLengthStatus::Ok
        );
    }

    #[test]
    fn warning_boundary_and_exact_max() {
        let at_warning = "a".repeat(DEFAULT_MAX_POST_SIZE - POST_LENGTH_WARNING_REMAINING);
        assert_eq!(
            check_post_length(&at_warning, DEFAULT_MAX_POST_SIZE),
            PostLengthStatus::Warning {
                current: DEFAULT_MAX_POST_SIZE - POST_LENGTH_WARNING_REMAINING,
                max: DEFAULT_MAX_POST_SIZE,
                remaining: POST_LENGTH_WARNING_REMAINING,
            }
        );

        let at_max = "a".repeat(DEFAULT_MAX_POST_SIZE);
        assert_eq!(
            check_post_length(&at_max, DEFAULT_MAX_POST_SIZE),
            PostLengthStatus::Warning {
                current: DEFAULT_MAX_POST_SIZE,
                max: DEFAULT_MAX_POST_SIZE,
                remaining: 0,
            }
        );
    }

    #[test]
    fn exceeded_by_one_and_more() {
        let over_one = "a".repeat(DEFAULT_MAX_POST_SIZE + 1);
        assert_eq!(
            check_post_length(&over_one, DEFAULT_MAX_POST_SIZE),
            PostLengthStatus::Exceeded {
                current: DEFAULT_MAX_POST_SIZE + 1,
                max: DEFAULT_MAX_POST_SIZE,
                over_by: 1,
            }
        );
    }

    #[test]
    fn counts_unicode_scalar_values_not_utf8_bytes() {
        // 3 multi-byte chars: 'é' (2 bytes), '€' (3 bytes), '😀' (4 bytes) = 9 bytes, 3 chars.
        let text = "é€😀";
        assert_eq!(text.len(), 9);
        assert_eq!(
            check_post_length(text, 3),
            PostLengthStatus::Warning {
                current: 3,
                max: 3,
                remaining: 0,
            }
        );
        assert_eq!(
            check_post_length(text, 2),
            PostLengthStatus::Exceeded {
                current: 3,
                max: 2,
                over_by: 1,
            }
        );
    }
}
