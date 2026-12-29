//! Locale initialization and translation parity tests for `kerm-chat`.

use std::borrow::Cow;

use kerm_chat_core::{
    attachments::{AttachmentError, ClipboardImageError, FileSaveError, ImageDecodeError},
    loader::{LoadError, LoadErrorReason},
};
use kerm_core::ClearTokenReport;
use rust_i18n::t;

use crate::state::{SidebarSectionTitle, TypingIndicator};

/// Initializes `rust_i18n` from an explicit override or the OS locale.
pub(crate) fn init(override_locale: Option<&str>) -> &'static str {
    let locale = kerm_tui::detect_locale(override_locale);
    rust_i18n::set_locale(locale);
    locale
}

/// Renders a locale-agnostic [`LoadError`] into a localized user-facing message.
#[must_use]
pub(crate) fn format_load_error(err: &LoadError) -> String {
    format_load_error_reason(&err.reason)
}

enum LoadReasonGroup<'a> {
    Api(ApiLoadReason<'a>),
    Domain(DomainLoadReason<'a>),
}

#[derive(Clone, Copy)]
enum ApiLoadReason<'a> {
    TokenExpired(Option<&'a str>),
    TokenMissingScope(Option<&'a str>),
    TokenInvalid(Option<&'a str>),
    Forbidden(Option<&'a str>),
    Conflict(Option<&'a str>),
    Unprocessable(Option<&'a str>),
    NotImplemented(Option<&'a str>),
    RateLimited,
    Network,
    Decode,
    Unexpected,
}

#[derive(Clone, Copy)]
enum DomainLoadReason<'a> {
    NoWorkspace,
    WorkspaceNotFound(&'a str),
    WorkspaceAccessDenied(&'a str),
    WorkspaceLoadFailed {
        name: &'a str,
        detail: &'a LoadErrorReason,
    },
    AttachmentEmpty,
    AttachmentTooLarge,
    AttachmentUploadFailed(&'a str),
    MeetUserNotFound(&'a str),
    MeetInvalidUrl,
}

/// Renders a locale-agnostic [`LoadErrorReason`] into a localized user-facing message.
#[must_use]
pub(crate) fn format_load_error_reason(reason: &LoadErrorReason) -> String {
    match classify_load_error_reason(reason) {
        LoadReasonGroup::Api(api) => format_api_reason(api),
        LoadReasonGroup::Domain(domain) => format_domain_reason(domain),
    }
}

fn classify_load_error_reason(reason: &LoadErrorReason) -> LoadReasonGroup<'_> {
    match reason {
        LoadErrorReason::TokenExpired(d) => {
            LoadReasonGroup::Api(ApiLoadReason::TokenExpired(d.as_deref()))
        }
        LoadErrorReason::TokenMissingScope(d) => {
            LoadReasonGroup::Api(ApiLoadReason::TokenMissingScope(d.as_deref()))
        }
        LoadErrorReason::TokenInvalid(d) => {
            LoadReasonGroup::Api(ApiLoadReason::TokenInvalid(d.as_deref()))
        }
        LoadErrorReason::Forbidden(d) => {
            LoadReasonGroup::Api(ApiLoadReason::Forbidden(d.as_deref()))
        }
        LoadErrorReason::Conflict(d) => LoadReasonGroup::Api(ApiLoadReason::Conflict(d.as_deref())),
        LoadErrorReason::Unprocessable(d) => {
            LoadReasonGroup::Api(ApiLoadReason::Unprocessable(d.as_deref()))
        }
        LoadErrorReason::NotImplemented(d) => {
            LoadReasonGroup::Api(ApiLoadReason::NotImplemented(d.as_deref()))
        }
        LoadErrorReason::RateLimited => LoadReasonGroup::Api(ApiLoadReason::RateLimited),
        LoadErrorReason::Network => LoadReasonGroup::Api(ApiLoadReason::Network),
        LoadErrorReason::Decode => LoadReasonGroup::Api(ApiLoadReason::Decode),
        LoadErrorReason::Unexpected => LoadReasonGroup::Api(ApiLoadReason::Unexpected),
        LoadErrorReason::NoWorkspace => LoadReasonGroup::Domain(DomainLoadReason::NoWorkspace),
        LoadErrorReason::WorkspaceNotFound(q) => {
            LoadReasonGroup::Domain(DomainLoadReason::WorkspaceNotFound(q))
        }
        LoadErrorReason::WorkspaceAccessDenied(name) => {
            LoadReasonGroup::Domain(DomainLoadReason::WorkspaceAccessDenied(name))
        }
        LoadErrorReason::WorkspaceLoadFailed { name, detail } => {
            LoadReasonGroup::Domain(DomainLoadReason::WorkspaceLoadFailed { name, detail })
        }
        LoadErrorReason::AttachmentEmpty => {
            LoadReasonGroup::Domain(DomainLoadReason::AttachmentEmpty)
        }
        LoadErrorReason::AttachmentTooLarge => {
            LoadReasonGroup::Domain(DomainLoadReason::AttachmentTooLarge)
        }
        LoadErrorReason::AttachmentUploadFailed(name) => {
            LoadReasonGroup::Domain(DomainLoadReason::AttachmentUploadFailed(name))
        }
        LoadErrorReason::MeetUserNotFound(user) => {
            LoadReasonGroup::Domain(DomainLoadReason::MeetUserNotFound(user))
        }
        LoadErrorReason::MeetInvalidUrl => {
            LoadReasonGroup::Domain(DomainLoadReason::MeetInvalidUrl)
        }
    }
}

fn format_api_reason(reason: ApiLoadReason<'_>) -> String {
    let (key, detail) = match reason {
        ApiLoadReason::TokenExpired(d) => ("error.token_expired", d),
        ApiLoadReason::TokenMissingScope(d) => ("error.token_missing_scope", d),
        ApiLoadReason::TokenInvalid(d) => ("error.token_invalid", d),
        ApiLoadReason::Forbidden(d) => ("error.forbidden", d),
        ApiLoadReason::Conflict(d) => ("error.conflict", d),
        ApiLoadReason::Unprocessable(d) => ("error.unprocessable", d),
        ApiLoadReason::NotImplemented(d) => ("error.not_implemented", d),
        ApiLoadReason::RateLimited => ("error.rate_limited", None),
        ApiLoadReason::Network => ("error.network", None),
        ApiLoadReason::Decode => ("error.decode", None),
        ApiLoadReason::Unexpected => ("error.unexpected", None),
    };
    append_detail(t!(key), detail)
}

fn format_domain_reason(reason: DomainLoadReason<'_>) -> String {
    match reason {
        DomainLoadReason::NoWorkspace => t!("app.no_workspace").into_owned(),
        DomainLoadReason::WorkspaceNotFound(query) => {
            t!("cmd.ws_not_found", query = query).into_owned()
        }
        DomainLoadReason::WorkspaceAccessDenied(name) => {
            t!("cmd.ws_access_denied", name = name).into_owned()
        }
        DomainLoadReason::WorkspaceLoadFailed { name, detail } => {
            format_workspace_load_failed(name, detail)
        }
        DomainLoadReason::AttachmentEmpty => t!("attach.empty_file").into_owned(),
        DomainLoadReason::AttachmentTooLarge => t!("attach.too_large").into_owned(),
        DomainLoadReason::AttachmentUploadFailed(name) => {
            t!("attach.upload_failed", name = name).into_owned()
        }
        DomainLoadReason::MeetUserNotFound(user) => {
            t!("meet.user_not_found", user = user).into_owned()
        }
        DomainLoadReason::MeetInvalidUrl => t!("meet.invalid_url").into_owned(),
    }
}

fn format_workspace_load_failed(name: &str, detail: &LoadErrorReason) -> String {
    let rendered = format_load_error_reason(detail);
    t!(
        "cmd.ws_load_failed",
        name = name,
        detail = rendered.as_str()
    )
    .into_owned()
}

fn append_detail(base: Cow<'_, str>, detail: Option<&str>) -> String {
    match detail {
        Some(detail) => format!("{base} ({detail})"),
        None => base.into_owned(),
    }
}

/// Renders a locale-agnostic [`ImageDecodeError`] into a localized user-facing message.
#[must_use]
pub(crate) fn format_image_decode_error(err: ImageDecodeError, open_key: Option<&str>) -> String {
    let (with_key, without_key) = match err {
        ImageDecodeError::Unsupported => (
            "media.preview_unsupported",
            "media.preview_unsupported_no_key",
        ),
        ImageDecodeError::Failed => (
            "media.preview_decode_failed",
            "media.preview_decode_failed_no_key",
        ),
    };
    open_key
        .map_or_else(|| t!(without_key), |key| t!(with_key, key = key))
        .into_owned()
}

/// Renders a locale-agnostic [`FileSaveError`] into a localized user-facing message.
#[must_use]
pub(crate) fn format_file_save_error(err: &FileSaveError, save_key: Option<&str>) -> String {
    match err {
        FileSaveError::SaveFailed(name) => t!("media.save_failed", name = name.as_str()),
        FileSaveError::OpenBlocked(name) => save_key.map_or_else(
            || t!("media.open_blocked_no_key", name = name.as_str()),
            |key| t!("media.open_blocked", name = name.as_str(), key = key),
        ),
        FileSaveError::OpenFailed(name) => t!("media.open_failed", name = name.as_str()),
    }
    .into_owned()
}

/// Renders a locale-agnostic [`TypingIndicator`] into a localized typing banner string.
#[must_use]
pub(crate) fn format_typing_indicator(indicator: &TypingIndicator) -> String {
    format_scoped_indicator(indicator, "typing.single", "typing.pair", "typing.many")
}

/// Renders a locale-agnostic [`TypingIndicator`] into a localized voice-recording banner string.
#[must_use]
pub(crate) fn format_recording_indicator(indicator: &TypingIndicator) -> String {
    format_scoped_indicator(
        indicator,
        "recording.single",
        "recording.pair",
        "recording.many",
    )
}

/// Combines optional voice-recording and typing indicators into a single localized transient
/// activity string (recording first, joined with `" · "` when both are active).
#[must_use]
pub(crate) fn format_activity_indicator(
    recording: Option<&TypingIndicator>,
    typing: Option<&TypingIndicator>,
) -> Option<String> {
    match (
        recording.map(format_recording_indicator),
        typing.map(format_typing_indicator),
    ) {
        (Some(rec), Some(typ)) => Some(format!("{rec} · {typ}")),
        (Some(rec), None) => Some(rec),
        (None, Some(typ)) => Some(typ),
        (None, None) => None,
    }
}

fn format_scoped_indicator(
    indicator: &TypingIndicator,
    single_key: &str,
    pair_key: &str,
    many_key: &str,
) -> String {
    let unknown = || t!("messages.unknown_author").into_owned();
    match indicator {
        TypingIndicator::Single(name) => {
            let label = name.clone().unwrap_or_else(unknown);
            t!(single_key, name = label.as_str()).into_owned()
        }
        TypingIndicator::Pair(first, second) => {
            let first = first.clone().unwrap_or_else(unknown);
            let second = second.clone().unwrap_or_else(unknown);
            t!(pair_key, first = first.as_str(), second = second.as_str()).into_owned()
        }
        TypingIndicator::Many(count) => t!(many_key, count = *count).into_owned(),
    }
}

/// Renders a locale-agnostic [`SidebarSectionTitle`] into a localized header string.
#[must_use]
pub(crate) fn format_sidebar_section_title(title: &SidebarSectionTitle) -> String {
    let label = match title {
        SidebarSectionTitle::Unreads => t!("sidebar.section_unreads"),
        SidebarSectionTitle::Favorites => t!("sidebar.favorites"),
        SidebarSectionTitle::Channels => t!("sidebar.channels"),
        SidebarSectionTitle::DirectMessages => t!("sidebar.direct_messages"),
        SidebarSectionTitle::Muted => t!("sidebar.muted"),
        SidebarSectionTitle::Custom(name) => Cow::Borrowed(name.as_str()),
    };
    label.into_owned()
}

/// Formats a localized user-facing confirmation for a [`ClearTokenReport`].
#[must_use]
pub(crate) fn format_logout_message(report: ClearTokenReport) -> String {
    match (report.cleared_any(), report.process_env_still_set) {
        (true, false) => t!("cmd.logout_cleared").into_owned(),
        (true, true) => t!("cmd.logout_cleared_env_set").into_owned(),
        (false, false) => t!("cmd.logout_none").into_owned(),
        (false, true) => t!("cmd.logout_none_env_set").into_owned(),
    }
}

/// Renders a locale-agnostic [`AttachmentError`] into a localized user-facing message.
#[must_use]
pub(crate) fn format_attachment_error(err: &AttachmentError) -> String {
    match err {
        AttachmentError::NotFound(path) => {
            t!("attach.not_found", path = path.display().to_string()).into_owned()
        }
        AttachmentError::NotAFile(path) => {
            t!("attach.not_a_file", path = path.display().to_string()).into_owned()
        }
        AttachmentError::Empty => t!("attach.empty_file").into_owned(),
        AttachmentError::TooLarge => t!("attach.too_large").into_owned(),
    }
}

/// Renders a locale-agnostic [`ClipboardImageError`] into a localized user-facing message.
#[must_use]
pub(crate) fn format_clipboard_image_error(err: ClipboardImageError) -> String {
    match err {
        ClipboardImageError::Unavailable => t!("attach.clipboard_unavailable").into_owned(),
        ClipboardImageError::Size(size_err) => {
            format_attachment_error(&AttachmentError::from(size_err))
        }
    }
}

/// Formats a byte count into a compact localized string (e.g. `"24 KB"` / `"24 Ko"`).
#[must_use]
pub(crate) fn format_byte_size(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    if bytes >= MIB {
        let tenths = bytes.saturating_mul(10) / MIB;
        let whole = tenths / 10;
        let frac = tenths % 10;
        format!("{whole}.{frac} {}", t!("attach.unit_mb"))
    } else if bytes >= KIB {
        let kb = bytes.div_ceil(KIB);
        format!("{kb} {}", t!("attach.unit_kb"))
    } else {
        format!("{bytes} {}", t!("attach.unit_b"))
    }
}

#[cfg(test)]
pub(crate) struct TestLocaleGuard;

#[cfg(test)]
impl TestLocaleGuard {
    pub(crate) fn set(locale: &str) -> kerm_tui::LocaleGuard {
        kerm_tui::LocaleGuard::set(
            locale,
            || rust_i18n::locale().to_string(),
            rust_i18n::set_locale,
        )
    }
}

#[cfg(test)]
mod tests;
