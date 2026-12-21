use std::path::PathBuf;

use kerm_chat_core::{
    attachments::{
        AttachmentError, AttachmentSizeError, ClipboardImageError, FileSaveError, ImageDecodeError,
    },
    loader::{LoadError, LoadErrorReason},
};
use kerm_tui::extract_toml_keys;

use super::{
    TestLocaleGuard, format_activity_indicator, format_attachment_error, format_byte_size,
    format_clipboard_image_error, format_file_save_error, format_image_decode_error,
    format_load_error, format_load_error_reason, format_logout_message, format_recording_indicator,
    format_sidebar_section_title, format_typing_indicator,
};
use crate::state::{SidebarSectionTitle, TypingIndicator};

#[test]
fn locale_files_have_exact_key_parity() {
    let en = extract_toml_keys(include_str!("../../locales/en.toml"));
    let fr = extract_toml_keys(include_str!("../../locales/fr.toml"));

    let missing_in_fr: Vec<&String> = en.difference(&fr).collect();
    let missing_in_en: Vec<&String> = fr.difference(&en).collect();

    assert!(
        missing_in_fr.is_empty() && missing_in_en.is_empty(),
        "locale key mismatch: missing_in_fr={missing_in_fr:?}, missing_in_en={missing_in_en:?}"
    );
    assert!(!en.is_empty(), "locale files must not be empty");
}

#[test]
fn french_locale_uses_informal_register_consistently() -> Result<(), toml::de::Error> {
    let fr_doc: toml::Table = toml::from_str(include_str!("../../locales/fr.toml"))?;
    let mut violations = Vec::new();
    collect_formal_register_violations("", &toml::Value::Table(fr_doc), &mut violations);
    assert!(
        violations.is_empty(),
        "fr.toml must consistently use informal 'tu' register, found formal phrasing in: {violations:?}"
    );
    Ok(())
}

fn collect_formal_register_violations(
    prefix: &str,
    value: &toml::Value,
    violations: &mut Vec<String>,
) {
    match value {
        toml::Value::Table(table) => {
            for (key, nested) in table {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                collect_formal_register_violations(&path, nested, violations);
            }
        }
        toml::Value::String(text) => {
            let has_formal = text
                .split(|ch: char| !ch.is_alphabetic())
                .any(|word| matches!(word.to_lowercase().as_str(), "vous" | "votre" | "vos"));
            if has_formal {
                violations.push(format!("{prefix}: {text}"));
            }
        }
        _ => {}
    }
}

#[test]
fn format_logout_message_covers_all_report_states() {
    let _locale = TestLocaleGuard::set("en");
    let cleared = format_logout_message(kerm_core::ClearTokenReport {
        cleared_keyring: true,
        cleared_env_file: false,
        process_env_still_set: false,
    });
    assert!(cleared.contains("stored token removed"));
    assert!(!cleared.contains("KERM_API_TOKEN"));

    let cleared_with_env = format_logout_message(kerm_core::ClearTokenReport {
        cleared_keyring: false,
        cleared_env_file: true,
        process_env_still_set: true,
    });
    assert!(cleared_with_env.contains("stored token removed"));
    assert!(cleared_with_env.contains("KERM_API_TOKEN"));

    let none = format_logout_message(kerm_core::ClearTokenReport::default());
    assert!(none.contains("no stored token"));

    let none_with_env = format_logout_message(kerm_core::ClearTokenReport {
        cleared_keyring: false,
        cleared_env_file: false,
        process_env_still_set: true,
    });
    assert!(none_with_env.contains("No stored token"));
    assert!(none_with_env.contains("KERM_API_TOKEN"));
}

#[test]
fn format_load_error_reason_covers_api_variants() {
    let _locale = TestLocaleGuard::set("en");

    assert_eq!(
        format_load_error_reason(&LoadErrorReason::TokenExpired(None)),
        "Token expired (HTTP 401): generate a new token in Infomaniak Manager."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::TokenExpired(Some("expired".into()))),
        "Token expired (HTTP 401): generate a new token in Infomaniak Manager. (expired)"
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::TokenMissingScope(None)),
        "Access denied (HTTP 403): token is missing required kChat scope/permissions."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::TokenMissingScope(Some("kchat".into()))),
        "Access denied (HTTP 403): token is missing required kChat scope/permissions. (kchat)"
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::TokenInvalid(None)),
        "Token rejected (HTTP 401): invalid or revoked token."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::TokenInvalid(Some("revoked".into()))),
        "Token rejected (HTTP 401): invalid or revoked token. (revoked)"
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::Forbidden(None)),
        "Access denied (HTTP 403): you do not have permission for this action."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::Forbidden(Some("admin only".into()))),
        "Access denied (HTTP 403): you do not have permission for this action. (admin only)"
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::RateLimited),
        "Rate limited by Infomaniak API — wait a moment and retry."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::Network),
        "Network error: unable to reach kchat.infomaniak.com."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::Decode),
        "Unexpected response from kChat — see kerm-chat.log for details."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::Unexpected),
        "Unable to complete request — see kerm-chat.log for details."
    );
}

#[test]
fn format_load_error_reason_covers_unprocessable_variant() {
    let _locale = TestLocaleGuard::set("en");
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::Unprocessable(None)),
        "Invalid request (HTTP 422): check the input values and retry."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::Unprocessable(Some("bad date".into()))),
        "Invalid request (HTTP 422): check the input values and retry. (bad date)"
    );
}

#[test]
fn format_load_error_reason_covers_domain_and_nested_variants() {
    let _locale = TestLocaleGuard::set("en");

    assert_eq!(
        format_load_error_reason(&LoadErrorReason::NoWorkspace),
        "No kChat workspace found for this token."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::WorkspaceNotFound("acme".into())),
        "No workspace matching 'acme'."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::WorkspaceAccessDenied("acme".into())),
        "Access denied to workspace 'acme'."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::WorkspaceLoadFailed {
            name: "acme".into(),
            detail: Box::new(LoadErrorReason::Network),
        }),
        "Could not load workspace 'acme'. Network error: unable to reach kchat.infomaniak.com."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::WorkspaceLoadFailed {
            name: "beta".into(),
            detail: Box::new(LoadErrorReason::TokenExpired(Some("exp".into()))),
        }),
        "Could not load workspace 'beta'. Token expired (HTTP 401): generate a new token in Infomaniak Manager. (exp)"
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::AttachmentEmpty),
        "Cannot attach an empty file."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::AttachmentTooLarge),
        "File exceeds the 100 MB upload limit."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::AttachmentUploadFailed("doc.pdf".into())),
        "Upload failed for doc.pdf."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::MeetUserNotFound("alice".into())),
        "User '@alice' not found in this workspace."
    );
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::MeetInvalidUrl),
        "Invalid kMeet conference URL (expected https://)."
    );
}

#[test]
fn format_load_error_delegates_to_reason() {
    let _locale = TestLocaleGuard::set("en");
    let err = LoadError::unauthorized(LoadErrorReason::TokenInvalid(Some("bad".into())));
    assert_eq!(
        format_load_error(&err),
        "Token rejected (HTTP 401): invalid or revoked token. (bad)"
    );
    let other = LoadError::other(LoadErrorReason::RateLimited);
    assert_eq!(
        format_load_error(&other),
        "Rate limited by Infomaniak API — wait a moment and retry."
    );
}

#[test]
fn format_image_decode_error_covers_all_variants() {
    let _locale = TestLocaleGuard::set("en");
    assert_eq!(
        format_image_decode_error(ImageDecodeError::Unsupported),
        "Preview not supported for this format — press [o] to open externally."
    );
    assert_eq!(
        format_image_decode_error(ImageDecodeError::Failed),
        "Unable to decode media — press [o] to open externally."
    );
}

#[test]
fn format_file_save_error_covers_all_variants() {
    let _locale = TestLocaleGuard::set("en");
    assert_eq!(
        format_file_save_error(&FileSaveError::SaveFailed("report.pdf".into())),
        "Unable to save report.pdf."
    );
    assert_eq!(
        format_file_save_error(&FileSaveError::OpenBlocked("run.sh".into())),
        "Refused to execute run.sh — press [s] to save it instead."
    );
    assert_eq!(
        format_file_save_error(&FileSaveError::OpenFailed("photo.png".into())),
        "Unable to open photo.png."
    );
}

#[test]
fn format_typing_indicator_covers_all_variants_and_fallbacks() {
    let _locale = TestLocaleGuard::set("en");
    assert_eq!(
        format_typing_indicator(&TypingIndicator::Single(Some("Alice".into()))),
        "Alice is typing..."
    );
    assert_eq!(
        format_typing_indicator(&TypingIndicator::Single(None)),
        "unknown is typing..."
    );
    assert_eq!(
        format_typing_indicator(&TypingIndicator::Pair(
            Some("Alice".into()),
            Some("Bob".into()),
        )),
        "Alice and Bob are typing..."
    );
    assert_eq!(
        format_typing_indicator(&TypingIndicator::Pair(None, Some("Bob".into()))),
        "unknown and Bob are typing..."
    );
    assert_eq!(
        format_typing_indicator(&TypingIndicator::Pair(Some("Alice".into()), None)),
        "Alice and unknown are typing..."
    );
    assert_eq!(
        format_typing_indicator(&TypingIndicator::Pair(None, None)),
        "unknown and unknown are typing..."
    );
    assert_eq!(
        format_typing_indicator(&TypingIndicator::Many(3)),
        "3 people are typing..."
    );
}

#[test]
fn format_recording_indicator_covers_all_variants_and_fallbacks() {
    let _locale = TestLocaleGuard::set("en");
    assert_eq!(
        format_recording_indicator(&TypingIndicator::Single(Some("Alice".into()))),
        "Alice is recording..."
    );
    assert_eq!(
        format_recording_indicator(&TypingIndicator::Single(None)),
        "unknown is recording..."
    );
    assert_eq!(
        format_recording_indicator(&TypingIndicator::Pair(
            Some("Alice".into()),
            Some("Bob".into()),
        )),
        "Alice and Bob are recording..."
    );
    assert_eq!(
        format_recording_indicator(&TypingIndicator::Pair(None, Some("Bob".into()))),
        "unknown and Bob are recording..."
    );
    assert_eq!(
        format_recording_indicator(&TypingIndicator::Many(3)),
        "3 people are recording..."
    );
}

#[test]
fn format_activity_indicator_combines_recording_and_typing() {
    let _locale = TestLocaleGuard::set("en");
    let rec = TypingIndicator::Single(Some("Alice".into()));
    let typ = TypingIndicator::Single(Some("Bob".into()));

    assert_eq!(format_activity_indicator(None, None), None);
    assert_eq!(
        format_activity_indicator(Some(&rec), None),
        Some("Alice is recording...".to_owned())
    );
    assert_eq!(
        format_activity_indicator(None, Some(&typ)),
        Some("Bob is typing...".to_owned())
    );
    assert_eq!(
        format_activity_indicator(Some(&rec), Some(&typ)),
        Some("Alice is recording... · Bob is typing...".to_owned())
    );
}

#[test]
fn format_sidebar_section_title_covers_all_variants() {
    let _locale = TestLocaleGuard::set("en");
    assert_eq!(
        format_sidebar_section_title(&SidebarSectionTitle::Favorites),
        "FAVORITES"
    );
    assert_eq!(
        format_sidebar_section_title(&SidebarSectionTitle::Channels),
        "CHANNELS"
    );
    assert_eq!(
        format_sidebar_section_title(&SidebarSectionTitle::DirectMessages),
        "DIRECT MESSAGES"
    );
    assert_eq!(
        format_sidebar_section_title(&SidebarSectionTitle::Muted),
        "MUTED"
    );
    assert_eq!(
        format_sidebar_section_title(&SidebarSectionTitle::Custom("Design".into())),
        "Design"
    );
}

#[test]
fn format_attachment_error_covers_all_variants() {
    let _locale = TestLocaleGuard::set("en");
    assert_eq!(
        format_attachment_error(&AttachmentError::NotFound(PathBuf::from("missing.txt"))),
        "File not found: missing.txt"
    );
    assert_eq!(
        format_attachment_error(&AttachmentError::NotAFile(PathBuf::from("folder"))),
        "Not a regular file: folder"
    );
    assert_eq!(
        format_attachment_error(&AttachmentError::Empty),
        "Cannot attach an empty file."
    );
    assert_eq!(
        format_attachment_error(&AttachmentError::TooLarge),
        "File exceeds the 100 MB upload limit."
    );
}

#[test]
fn format_clipboard_image_error_covers_all_variants() {
    let _locale = TestLocaleGuard::set("en");
    assert_eq!(
        format_clipboard_image_error(ClipboardImageError::Unavailable),
        "Unable to read an image from the clipboard."
    );
    assert_eq!(
        format_clipboard_image_error(ClipboardImageError::Size(AttachmentSizeError::Empty)),
        "Cannot attach an empty file."
    );
    assert_eq!(
        format_clipboard_image_error(ClipboardImageError::Size(AttachmentSizeError::TooLarge)),
        "File exceeds the 100 MB upload limit."
    );
}

#[test]
fn format_byte_size_covers_boundary_values() {
    let _locale = TestLocaleGuard::set("en");
    assert_eq!(format_byte_size(0), "0 B");
    assert_eq!(format_byte_size(1023), "1023 B");
    assert_eq!(format_byte_size(1024), "1 KB");
    assert_eq!(format_byte_size(1025), "2 KB");
    assert_eq!(format_byte_size(1_048_575), "1024 KB");
    assert_eq!(format_byte_size(1_048_576), "1.0 MB");
    assert_eq!(format_byte_size(u64::MAX), "1759218604441.5 MB");
}

#[test]
fn formatters_resolve_french_locale() {
    let _locale = TestLocaleGuard::set("fr");
    assert_eq!(
        format_sidebar_section_title(&SidebarSectionTitle::DirectMessages),
        "MESSAGES DIRECTS"
    );
    assert_eq!(
        format_typing_indicator(&TypingIndicator::Single(None)),
        "inconnu est en train d'écrire..."
    );
    assert_eq!(
        format_recording_indicator(&TypingIndicator::Single(Some("Alice".into()))),
        "Alice enregistre..."
    );
    assert_eq!(
        format_recording_indicator(&TypingIndicator::Single(None)),
        "inconnu enregistre..."
    );
    assert_eq!(
        format_recording_indicator(&TypingIndicator::Pair(
            Some("Alice".into()),
            Some("Bob".into()),
        )),
        "Alice et Bob enregistrent..."
    );
    assert_eq!(
        format_recording_indicator(&TypingIndicator::Many(4)),
        "4 personnes enregistrent..."
    );
    assert_eq!(format_byte_size(0), "0 o");
    assert_eq!(format_byte_size(1024), "1 Ko");
    assert_eq!(format_byte_size(1_048_576), "1.0 Mo");
    assert_eq!(
        format_load_error_reason(&LoadErrorReason::WorkspaceLoadFailed {
            name: "acme".into(),
            detail: Box::new(LoadErrorReason::Network),
        }),
        "Impossible de charger l’espace « acme ». Erreur réseau : impossible de joindre kchat.infomaniak.com."
    );
}
