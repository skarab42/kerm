//! UI-agnostic voice message transcript resolution, truncation, and duration formatting helpers.

use std::borrow::Cow;

use kerm_chat_api::models::post::{FileInfo, FileTranscript, Post};

/// Maximum character length shown in a collapsed voice transcript preview before truncation.
pub const VOICE_TRANSCRIPT_COLLAPSE_CHARS: usize = 300;

/// Resolved display state for a voice message's automatic speech transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceTranscriptState {
    /// No transcript payload has been delivered yet (`file.transcript` is `None`).
    Pending,
    /// A transcript payload is present, but contains no non-whitespace text.
    Empty,
    /// A non-empty transcript is available, with an optional collapsed preview.
    Ready {
        /// Full trimmed transcript text.
        full_text: String,
        /// Collapsed preview text (equal to `full_text` when `truncated` is `false`).
        preview: String,
        /// Whether `preview` was truncated at [`VOICE_TRANSCRIPT_COLLAPSE_CHARS`].
        truncated: bool,
    },
}

/// Resolves the [`VoiceTranscriptState`] for a voice attachment [`FileInfo`].
///
/// Prefers `transcript.text` when non-empty, falling back to joining non-empty segment texts.
/// Long transcripts are truncated at a word boundary within [`VOICE_TRANSCRIPT_COLLAPSE_CHARS`]
/// Unicode scalar values.
#[must_use]
pub fn resolve_voice_transcript(file: &FileInfo) -> VoiceTranscriptState {
    let Some(transcript) = file.transcript.as_ref() else {
        return VoiceTranscriptState::Pending;
    };

    let Some(extracted) = extract_transcript_text(transcript) else {
        return VoiceTranscriptState::Empty;
    };

    let full_text = extracted.into_owned();
    let (preview, truncated) = truncate_transcript_preview(&full_text);
    VoiceTranscriptState::Ready {
        full_text,
        preview,
        truncated,
    }
}

/// Returns the trimmed non-empty transcript text of a voice [`Post`], if available.
///
/// Prefers `transcript.text` when non-empty (zero allocation), falling back to joining non-empty
/// trimmed segment texts. Intended for clipboard copy, reply previews, and desktop notifications.
#[must_use]
pub fn post_voice_transcript_text(post: &Post) -> Option<Cow<'_, str>> {
    extract_transcript_text(post.voice_file()?.transcript.as_ref()?)
}

/// Returns `true` when `post` is a voice message whose transcript exceeds
/// [`VOICE_TRANSCRIPT_COLLAPSE_CHARS`] Unicode scalar values (i.e. can be expanded/collapsed).
#[must_use]
pub fn post_has_truncatable_voice_transcript(post: &Post) -> bool {
    post_voice_transcript_text(post)
        .is_some_and(|text| text.chars().nth(VOICE_TRANSCRIPT_COLLAPSE_CHARS).is_some())
}

fn extract_transcript_text(transcript: &FileTranscript) -> Option<Cow<'_, str>> {
    if let Some(trimmed) = transcript
        .text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(Cow::Borrowed(trimmed));
    }

    let joined = transcript
        .segments
        .iter()
        .map(|seg| seg.text.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (!joined.is_empty()).then_some(Cow::Owned(joined))
}

/// Extracts a voice attachment's duration rounded to whole seconds.
///
/// Uses `file.duration` when finite and non-negative, otherwise falls back to the maximum finite
/// non-negative `segment.end` in `file.transcript.segments`.
#[must_use]
pub fn voice_duration_secs(file: &FileInfo) -> Option<u64> {
    let raw_secs = file
        .duration
        .filter(|secs| secs.is_finite() && *secs >= 0.0)
        .or_else(|| {
            file.transcript.as_ref().and_then(|transcript| {
                transcript
                    .segments
                    .iter()
                    .filter_map(|seg| seg.end.filter(|end| end.is_finite() && *end >= 0.0))
                    .reduce(f64::max)
            })
        })?;
    round_non_negative_secs(raw_secs)
}

/// Formats a voice duration in seconds as `M:SS` (or `H:MM:SS` when `secs >= 3600`).
#[must_use]
pub fn format_voice_duration(secs: u64) -> String {
    if secs >= 3600 {
        let hours = secs / 3600;
        let mins = (secs % 3600) / 60;
        let rem = secs % 60;
        format!("{hours}:{mins:02}:{rem:02}")
    } else {
        let mins = secs / 60;
        let rem = secs % 60;
        format!("{mins}:{rem:02}")
    }
}

fn truncate_transcript_preview(text: &str) -> (String, bool) {
    let Some((byte_limit, next_char)) = text.char_indices().nth(VOICE_TRANSCRIPT_COLLAPSE_CHARS)
    else {
        return (text.to_owned(), false);
    };

    let prefix = &text[..byte_limit];
    let candidate = if next_char.is_whitespace() {
        prefix.trim_end()
    } else if let Some((ws_idx, _)) = prefix.char_indices().rfind(|(_, ch)| ch.is_whitespace()) {
        let before_ws = prefix[..ws_idx].trim_end();
        if before_ws.is_empty() {
            prefix.trim_end()
        } else {
            before_ws
        }
    } else {
        prefix.trim_end()
    };

    (candidate.to_owned(), true)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "value is checked finite, non-negative, and bounded by 2^64 before casting to u64"
)]
fn round_non_negative_secs(secs: f64) -> Option<u64> {
    if !secs.is_finite() || secs < 0.0 {
        return None;
    }
    let rounded = secs.round();
    if rounded >= 2.0_f64.powi(64) {
        return Some(u64::MAX);
    }
    Some(rounded as u64)
}

#[cfg(test)]
mod tests {
    use kerm_chat_api::models::post::{
        FileInfo, FileTranscript, Post, TranscriptSegment, VOICE_POST_TYPE,
    };

    use super::{
        VOICE_TRANSCRIPT_COLLAPSE_CHARS, VoiceTranscriptState, format_voice_duration,
        post_has_truncatable_voice_transcript, post_voice_transcript_text,
        resolve_voice_transcript, voice_duration_secs,
    };

    fn sample_voice_file(duration: Option<f64>, transcript: Option<FileTranscript>) -> FileInfo {
        FileInfo {
            id: "voice-1".to_owned(),
            name: "voice.ogg".to_owned(),
            extension: Some("ogg".to_owned()),
            size: Some(12_345),
            mime_type: Some("audio/ogg".to_owned()),
            has_preview_image: false,
            width: None,
            height: None,
            duration,
            transcript,
            post_id: None,
            channel_id: None,
            user_id: None,
            create_at: 0,
        }
    }

    #[test]
    fn resolve_voice_transcript_handles_pending_empty_and_short() {
        let pending = sample_voice_file(Some(5.0), None);
        assert_eq!(
            resolve_voice_transcript(&pending),
            VoiceTranscriptState::Pending
        );

        let empty = sample_voice_file(
            Some(5.0),
            Some(FileTranscript {
                text: Some("   \t\n ".to_owned()),
                segments: Vec::new(),
            }),
        );
        assert_eq!(
            resolve_voice_transcript(&empty),
            VoiceTranscriptState::Empty
        );

        let short = sample_voice_file(
            Some(5.0),
            Some(FileTranscript {
                text: Some("  Bonjour l'équipe !  ".to_owned()),
                segments: Vec::new(),
            }),
        );
        assert_eq!(
            resolve_voice_transcript(&short),
            VoiceTranscriptState::Ready {
                full_text: "Bonjour l'équipe !".to_owned(),
                preview: "Bonjour l'équipe !".to_owned(),
                truncated: false,
            }
        );
    }

    #[test]
    fn resolve_voice_transcript_falls_back_to_segments_when_text_missing() {
        let segments_only = sample_voice_file(
            None,
            Some(FileTranscript {
                text: None,
                segments: vec![
                    TranscriptSegment {
                        start: Some(0.0),
                        end: Some(1.2),
                        text: "  First part ".to_owned(),
                    },
                    TranscriptSegment {
                        start: Some(1.2),
                        end: Some(2.8),
                        text: "second part".to_owned(),
                    },
                ],
            }),
        );
        assert_eq!(
            resolve_voice_transcript(&segments_only),
            VoiceTranscriptState::Ready {
                full_text: "First part second part".to_owned(),
                preview: "First part second part".to_owned(),
                truncated: false,
            }
        );
    }

    #[test]
    fn resolve_voice_transcript_truncates_unicode_at_word_boundary() {
        let words: Vec<&str> = std::iter::repeat_n("étoile", 70).collect();
        let long_text = words.join(" ");
        assert!(long_text.chars().count() > VOICE_TRANSCRIPT_COLLAPSE_CHARS);

        let file = sample_voice_file(
            Some(42.0),
            Some(FileTranscript {
                text: Some(long_text.clone()),
                segments: Vec::new(),
            }),
        );

        let resolved = resolve_voice_transcript(&file);
        assert!(matches!(
            resolved,
            VoiceTranscriptState::Ready {
                ref full_text,
                ref preview,
                truncated: true,
            } if *full_text == long_text
                && preview.chars().count() <= VOICE_TRANSCRIPT_COLLAPSE_CHARS
                && preview.ends_with("étoile")
        ));
    }

    #[test]
    fn resolve_voice_transcript_truncates_unbroken_multibyte_token_safely() {
        let unbroken: String =
            std::iter::repeat_n('🎉', VOICE_TRANSCRIPT_COLLAPSE_CHARS + 25).collect();
        let file = sample_voice_file(
            None,
            Some(FileTranscript {
                text: Some(unbroken),
                segments: Vec::new(),
            }),
        );

        let resolved = resolve_voice_transcript(&file);
        assert!(matches!(
            resolved,
            VoiceTranscriptState::Ready {
                ref preview,
                truncated: true,
                ..
            } if preview.chars().count() == VOICE_TRANSCRIPT_COLLAPSE_CHARS
        ));
    }

    #[test]
    fn voice_duration_secs_uses_direct_duration_and_falls_back_to_max_segment_end() {
        let direct = sample_voice_file(Some(42.6), None);
        assert_eq!(voice_duration_secs(&direct), Some(43));

        let fallback = sample_voice_file(
            None,
            Some(FileTranscript {
                text: Some("hi".to_owned()),
                segments: vec![
                    TranscriptSegment {
                        start: Some(0.0),
                        end: Some(4.2),
                        text: "a".to_owned(),
                    },
                    TranscriptSegment {
                        start: Some(4.2),
                        end: Some(12.4),
                        text: "b".to_owned(),
                    },
                    TranscriptSegment {
                        start: Some(12.4),
                        end: Some(9.9),
                        text: "c".to_owned(),
                    },
                ],
            }),
        );
        assert_eq!(voice_duration_secs(&fallback), Some(12));

        let invalid = sample_voice_file(Some(-3.0), None);
        assert_eq!(voice_duration_secs(&invalid), None);
    }

    #[test]
    fn format_voice_duration_formats_minutes_and_hours() {
        assert_eq!(format_voice_duration(0), "0:00");
        assert_eq!(format_voice_duration(7), "0:07");
        assert_eq!(format_voice_duration(65), "1:05");
        assert_eq!(format_voice_duration(3_599), "59:59");
        assert_eq!(format_voice_duration(3_600), "1:00:00");
        assert_eq!(format_voice_duration(3_661), "1:01:01");
    }

    #[test]
    fn post_voice_transcript_text_returns_trimmed_text_only_for_voice_posts()
    -> Result<(), serde_json::Error> {
        let voice_post: Post = serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::from_u128(1),
            "channel_id": uuid::Uuid::from_u128(2),
            "user_id": uuid::Uuid::from_u128(3),
            "type": VOICE_POST_TYPE,
            "message": "",
            "create_at": 1_700_000_000_000_u64,
            "metadata": {
                "files": [{
                    "id": "v1",
                    "name": "voice.ogg",
                    "transcript": { "text": "  Meet at 3pm  " }
                }]
            }
        }))?;
        assert_eq!(
            post_voice_transcript_text(&voice_post).as_deref(),
            Some("Meet at 3pm")
        );

        let mut regular = voice_post;
        regular.kind = None;
        assert_eq!(post_voice_transcript_text(&regular), None);
        assert!(!post_has_truncatable_voice_transcript(&regular));
        Ok(())
    }

    #[test]
    fn post_has_truncatable_voice_transcript_matches_threshold() -> Result<(), serde_json::Error> {
        let exact: String = std::iter::repeat_n('a', VOICE_TRANSCRIPT_COLLAPSE_CHARS).collect();
        let over: String = std::iter::repeat_n('a', VOICE_TRANSCRIPT_COLLAPSE_CHARS + 1).collect();
        for (text, expected) in [(exact, false), (over, true)] {
            let post: Post = serde_json::from_value(serde_json::json!({
                "id": uuid::Uuid::from_u128(30),
                "channel_id": uuid::Uuid::from_u128(31),
                "user_id": uuid::Uuid::from_u128(32),
                "type": VOICE_POST_TYPE,
                "message": "",
                "create_at": 1_700_000_000_000_u64,
                "metadata": {
                    "files": [{
                        "id": "v3",
                        "name": "voice.ogg",
                        "transcript": { "text": text }
                    }]
                }
            }))?;
            assert_eq!(post_has_truncatable_voice_transcript(&post), expected);
        }
        Ok(())
    }

    #[test]
    fn post_voice_transcript_text_falls_back_to_segments_when_text_missing_or_blank()
    -> Result<(), serde_json::Error> {
        for raw_text in [serde_json::Value::Null, serde_json::json!("  \t\n ")] {
            let voice_post: Post = serde_json::from_value(serde_json::json!({
                "id": uuid::Uuid::from_u128(10),
                "channel_id": uuid::Uuid::from_u128(11),
                "user_id": uuid::Uuid::from_u128(12),
                "type": VOICE_POST_TYPE,
                "message": "",
                "create_at": 1_700_000_000_000_u64,
                "metadata": {
                    "files": [{
                        "id": "v2",
                        "name": "voice.ogg",
                        "transcript": {
                            "text": raw_text,
                            "segments": [
                                { "start": 0.0, "end": 1.0, "text": "  First " },
                                { "start": 1.0, "end": 2.0, "text": "   " },
                                { "start": 2.0, "end": 3.0, "text": "second" }
                            ]
                        }
                    }]
                }
            }))?;
            assert_eq!(
                post_voice_transcript_text(&voice_post).as_deref(),
                Some("First second")
            );
        }
        Ok(())
    }
}
