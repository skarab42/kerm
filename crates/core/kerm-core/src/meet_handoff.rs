//! Shared cross-binary `kerm-chat` <-> `kerm-meet` handoff constants and validators.

use thiserror::Error;

/// Environment variable carrying an ephemeral kMeet JWT (e.g. from `kerm-chat /meet`).
pub const ENV_MEET_JWT: &str = "KERM_MEET_JWT";

/// Canonical `clap` long argument name for launching `kerm-meet` from `kerm-chat`.
pub const MEET_ARG_FROM_CHAT: &str = "from-chat";

/// Canonical `clap` long argument name for the human-readable room subject.
pub const MEET_ARG_SUBJECT: &str = "subject";

/// Canonical `clap` long argument name for the participant display name.
pub const MEET_ARG_NICK: &str = "nick";

/// CLI flag marking a `kerm-meet` session as launched from `kerm-chat`.
pub const MEET_FLAG_FROM_CHAT: &str = "--from-chat";

/// CLI flag specifying the human-readable room subject (`--subject=<title>`).
pub const MEET_FLAG_SUBJECT: &str = "--subject";

/// CLI flag specifying the participant display name (`--nick=<name>`).
pub const MEET_FLAG_NICK: &str = "--nick";

/// Maximum allowed length (in Unicode scalar values) of a kMeet participant display name.
pub const MAX_MEET_DISPLAY_NAME_LEN: usize = 64;

/// Validation failure reason for a kMeet participant display name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum MeetDisplayNameError {
    /// Trimmed name is empty or exceeds [`MAX_MEET_DISPLAY_NAME_LEN`] characters.
    #[error("display name must be 1..={MAX_MEET_DISPLAY_NAME_LEN} characters long")]
    InvalidLength,
    /// Name contains one or more Unicode control characters.
    #[error("display name must not contain control characters")]
    ControlChars,
}

/// Validates and trims a kMeet participant display name (`1..=64` Unicode scalar values,
/// control-character free).
///
/// # Errors
///
/// Returns [`MeetDisplayNameError::InvalidLength`] if the trimmed name is empty or longer than
/// [`MAX_MEET_DISPLAY_NAME_LEN`] characters, or [`MeetDisplayNameError::ControlChars`] if it
/// contains any Unicode control character.
pub fn validate_meet_display_name(raw: &str) -> Result<&str, MeetDisplayNameError> {
    let trimmed = raw.trim();
    let char_count = trimmed.chars().count();
    if !(1..=MAX_MEET_DISPLAY_NAME_LEN).contains(&char_count) {
        return Err(MeetDisplayNameError::InvalidLength);
    }
    if trimmed.chars().any(char::is_control) {
        return Err(MeetDisplayNameError::ControlChars);
    }
    Ok(trimmed)
}

/// Returns the trimmed display name when valid for `kerm-meet`, or `None` if missing or invalid.
#[must_use]
pub fn normalize_meet_display_name(raw: Option<&str>) -> Option<&str> {
    validate_meet_display_name(raw?).ok()
}

/// Parses a 10-digit kMeet conference code (accepting optional ASCII spaces and hyphens, e.g.
/// `123-4567-890` or `1234567890`) into its 10 canonical digits.
#[must_use]
pub fn parse_meeting_code(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_digit() || b == b'-' || b == b' ')
    {
        return None;
    }
    let digits: String = trimmed.chars().filter(char::is_ascii_digit).collect();
    (digits.len() == 10).then_some(digits)
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_MEET_DISPLAY_NAME_LEN, MEET_ARG_FROM_CHAT, MEET_ARG_NICK, MEET_ARG_SUBJECT,
        MEET_FLAG_FROM_CHAT, MEET_FLAG_NICK, MEET_FLAG_SUBJECT, MeetDisplayNameError,
        normalize_meet_display_name, parse_meeting_code, validate_meet_display_name,
    };

    #[test]
    fn cli_flag_constants_match_arg_names() {
        assert_eq!(MEET_FLAG_FROM_CHAT, format!("--{MEET_ARG_FROM_CHAT}"));
        assert_eq!(MEET_FLAG_SUBJECT, format!("--{MEET_ARG_SUBJECT}"));
        assert_eq!(MEET_FLAG_NICK, format!("--{MEET_ARG_NICK}"));
    }

    #[test]
    fn parses_valid_ten_digit_codes_and_rejects_others() {
        assert_eq!(
            parse_meeting_code("123-4567-890").as_deref(),
            Some("1234567890")
        );
        assert_eq!(
            parse_meeting_code("  1234567890  ").as_deref(),
            Some("1234567890")
        );
        assert_eq!(
            parse_meeting_code("123 456 7890").as_deref(),
            Some("1234567890")
        );
        assert_eq!(parse_meeting_code("123456789"), None);
        assert_eq!(parse_meeting_code("12345678901"), None);
        assert_eq!(parse_meeting_code("room-1234567890"), None);
        assert_eq!(parse_meeting_code("standup-dev"), None);
        assert_eq!(parse_meeting_code(""), None);
    }

    #[test]
    fn validates_and_normalizes_meet_display_names() {
        assert_eq!(validate_meet_display_name("  Alice  "), Ok("Alice"));
        assert_eq!(normalize_meet_display_name(Some("  Bob  ")), Some("Bob"));
        assert_eq!(normalize_meet_display_name(None), None);

        assert_eq!(
            validate_meet_display_name("   "),
            Err(MeetDisplayNameError::InvalidLength)
        );
        let max_len = "a".repeat(MAX_MEET_DISPLAY_NAME_LEN);
        assert_eq!(validate_meet_display_name(&max_len), Ok(max_len.as_str()));
        let too_long = "a".repeat(MAX_MEET_DISPLAY_NAME_LEN + 1);
        assert_eq!(
            validate_meet_display_name(&too_long),
            Err(MeetDisplayNameError::InvalidLength)
        );
        assert_eq!(
            validate_meet_display_name("bad\x07nick"),
            Err(MeetDisplayNameError::ControlChars)
        );
        assert_eq!(normalize_meet_display_name(Some("bad\x07nick")), None);
    }
}
