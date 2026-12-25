//! Channel lifecycle field validation and URL slugification helpers.

use kerm_app::fuzzy::normalize_char;
use thiserror::Error;

/// Minimum allowed character length for a channel URL slug.
pub const CHANNEL_NAME_MIN_LEN: usize = 1;

/// Maximum allowed character length for a channel URL slug.
pub const CHANNEL_NAME_MAX_LEN: usize = 64;

/// Maximum allowed character length for a channel display name.
pub const CHANNEL_DISPLAY_NAME_MAX_LEN: usize = 64;

/// Maximum allowed character length for a channel purpose.
pub const CHANNEL_PURPOSE_MAX_LEN: usize = 250;

/// Maximum allowed character length for a channel header/topic.
pub const CHANNEL_HEADER_MAX_LEN: usize = 1024;

/// Locale-agnostic validation errors for channel lifecycle form fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ChannelValidationError {
    /// Channel display name is empty or whitespace-only.
    #[error("channel display name must not be empty")]
    EmptyDisplayName,
    /// Channel display name exceeds `max` characters.
    #[error("channel display name must be at most {max} characters")]
    DisplayNameTooLong {
        /// Maximum allowed length.
        max: usize,
    },
    /// Channel URL slug is empty or whitespace-only.
    #[error("channel slug must not be empty")]
    EmptySlug,
    /// Channel URL slug exceeds `max` characters.
    #[error("channel slug must be at most {max} characters")]
    SlugTooLong {
        /// Maximum allowed length.
        max: usize,
    },
    /// Channel URL slug contains characters outside `[a-z0-9_-]`.
    #[error("channel slug may only contain lowercase letters, digits, '-' and '_'")]
    InvalidSlugChars,
    /// Channel purpose exceeds `max` characters.
    #[error("channel purpose must be at most {max} characters")]
    PurposeTooLong {
        /// Maximum allowed length.
        max: usize,
    },
    /// Channel header exceeds `max` characters.
    #[error("channel header must be at most {max} characters")]
    HeaderTooLong {
        /// Maximum allowed length.
        max: usize,
    },
}

/// Derives a valid Mattermost/kChat channel URL slug from `display_name`.
///
/// Folds Unicode diacritics via [`kerm_app::fuzzy::normalize_char`], lowercases ASCII, replaces
/// runs of characters outside `[a-z0-9_-]` with a single `-`, collapses repeated `-`, trims
/// leading/trailing `-`, and truncates to [`CHANNEL_NAME_MAX_LEN`].
#[must_use]
pub fn slugify_channel_name(display_name: &str) -> String {
    let mut slug = String::with_capacity(display_name.len().min(CHANNEL_NAME_MAX_LEN));
    let mut prev_hyphen = true;

    for raw_ch in display_name.chars() {
        let folded = normalize_char(raw_ch).to_ascii_lowercase();
        if folded.is_ascii_lowercase() || folded.is_ascii_digit() || folded == '_' {
            slug.push(folded);
            prev_hyphen = false;
        } else if !prev_hyphen {
            slug.push('-');
            prev_hyphen = true;
        }
        if slug.len() >= CHANNEL_NAME_MAX_LEN {
            break;
        }
    }

    while slug.ends_with('-') {
        slug.pop();
    }
    slug
}

/// Validates and trims a channel display name (`1..=64` Unicode scalar values).
///
/// # Errors
///
/// Returns [`ChannelValidationError::EmptyDisplayName`] or
/// [`ChannelValidationError::DisplayNameTooLong`].
pub fn validate_channel_display_name(raw: &str) -> Result<String, ChannelValidationError> {
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if len == 0 {
        return Err(ChannelValidationError::EmptyDisplayName);
    }
    if len > CHANNEL_DISPLAY_NAME_MAX_LEN {
        return Err(ChannelValidationError::DisplayNameTooLong {
            max: CHANNEL_DISPLAY_NAME_MAX_LEN,
        });
    }
    Ok(trimmed.to_owned())
}

/// Validates and trims a channel URL slug (`[a-z0-9_-]`, `1..=64` ASCII bytes).
///
/// # Errors
///
/// Returns [`ChannelValidationError::EmptySlug`], [`ChannelValidationError::SlugTooLong`], or
/// [`ChannelValidationError::InvalidSlugChars`].
pub fn validate_channel_slug(raw: &str) -> Result<String, ChannelValidationError> {
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if len < CHANNEL_NAME_MIN_LEN {
        return Err(ChannelValidationError::EmptySlug);
    }
    if len > CHANNEL_NAME_MAX_LEN {
        return Err(ChannelValidationError::SlugTooLong {
            max: CHANNEL_NAME_MAX_LEN,
        });
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(ChannelValidationError::InvalidSlugChars);
    }
    Ok(trimmed.to_owned())
}

fn validate_optional_max_len(
    raw: &str,
    max: usize,
    err: ChannelValidationError,
) -> Result<String, ChannelValidationError> {
    let trimmed = raw.trim();
    if trimmed.chars().count() > max {
        return Err(err);
    }
    Ok(trimmed.to_owned())
}

/// Validates and trims an optional channel purpose (`0..=250` Unicode scalar values).
///
/// # Errors
///
/// Returns [`ChannelValidationError::PurposeTooLong`].
pub fn validate_channel_purpose(raw: &str) -> Result<String, ChannelValidationError> {
    let max = CHANNEL_PURPOSE_MAX_LEN;
    validate_optional_max_len(raw, max, ChannelValidationError::PurposeTooLong { max })
}

/// Validates and trims an optional channel header/topic (`0..=1024` Unicode scalar values).
///
/// # Errors
///
/// Returns [`ChannelValidationError::HeaderTooLong`].
pub fn validate_channel_header(raw: &str) -> Result<String, ChannelValidationError> {
    let max = CHANNEL_HEADER_MAX_LEN;
    validate_optional_max_len(raw, max, ChannelValidationError::HeaderTooLong { max })
}
