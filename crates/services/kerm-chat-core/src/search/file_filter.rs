//! Client-side file type filter categories for file search results.

use std::{ffi::OsStr, path::Path};

use kerm_chat_api::models::post::FileInfo;

use crate::attachments::post_media::file_types::{
    CODE_EXTENSIONS, DOC_TEXT_EXTENSIONS, IMAGE_EXTENSIONS, SPREADSHEET_TEXT_EXTENSIONS,
    TEXT_FILENAMES, TEXT_MIME_TYPES, file_extension, is_image_file, matches_ci, mime_base,
    starts_with_ci,
};

const DOCUMENT_EXTENSIONS: &[&str] = &["pdf", "doc", "docx", "odt", "rtf", "pages", "epub"];
const DOCUMENT_MIME_TYPES: &[&str] = &[
    "application/pdf",
    "application/msword",
    "application/rtf",
    "application/vnd.oasis.opendocument.text",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
];

const SPREADSHEET_EXTENSIONS: &[&str] = &["xls", "xlsx", "ods", "tsv", "numbers"];
const SPREADSHEET_MIME_TYPES: &[&str] = &[
    "text/csv",
    "application/vnd.ms-excel",
    "application/vnd.oasis.opendocument.spreadsheet",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
];

const PRESENTATION_EXTENSIONS: &[&str] = &["ppt", "pptx", "odp", "key"];
const PRESENTATION_MIME_TYPES: &[&str] = &[
    "application/vnd.ms-powerpoint",
    "application/vnd.oasis.opendocument.presentation",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
];

const EXTRA_IMAGE_EXTENSIONS: &[&str] =
    &["svg", "bmp", "ico", "tiff", "tif", "avif", "heic", "heif"];

const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "wav", "ogg", "opus", "flac", "m4a", "aac", "wma", "weba",
];

const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "webm", "mkv", "mov", "avi", "wmv", "flv", "m4v", "ogv",
];

/// Client-side file category filter for workspace file search results.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FileTypeFilter {
    /// Show all file types.
    #[default]
    All,
    /// PDFs, word-processor documents, Markdown, and plain text files.
    Documents,
    /// Spreadsheets and tabular files (Excel, Calc, CSV/TSV).
    Spreadsheets,
    /// Slide decks (`PowerPoint`, Impress, Keynote).
    Presentations,
    /// Source code, configuration, markup, and structured data files.
    Code,
    /// Raster and vector images.
    Images,
    /// Audio files and voice recordings.
    Audio,
    /// Video files.
    Video,
}

impl FileTypeFilter {
    /// All file type filters in cycling order.
    pub const ALL: &[Self] = &[
        Self::All,
        Self::Documents,
        Self::Spreadsheets,
        Self::Presentations,
        Self::Code,
        Self::Images,
        Self::Audio,
        Self::Video,
    ];

    /// Advances to the next filter in [`Self::ALL`], wrapping around.
    #[must_use]
    pub const fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    /// Moves to the previous filter in [`Self::ALL`], wrapping around.
    #[must_use]
    pub const fn prev(self) -> Self {
        Self::ALL[(self as usize + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    /// Returns the space-separated `ext:<extension>` search query clause for this filter, or
    /// `None` for [`Self::All`].
    #[must_use]
    pub fn ext_query_clause(self) -> Option<String> {
        let slices: &[&[&str]] = match self {
            Self::All => return None,
            Self::Documents => &[DOCUMENT_EXTENSIONS, DOC_TEXT_EXTENSIONS],
            Self::Spreadsheets => &[SPREADSHEET_EXTENSIONS, SPREADSHEET_TEXT_EXTENSIONS],
            Self::Presentations => &[PRESENTATION_EXTENSIONS],
            Self::Code => &[CODE_EXTENSIONS],
            Self::Images => &[IMAGE_EXTENSIONS, EXTRA_IMAGE_EXTENSIONS],
            Self::Audio => &[AUDIO_EXTENSIONS],
            Self::Video => &[VIDEO_EXTENSIONS],
        };
        let clause = slices
            .iter()
            .flat_map(|group| group.iter())
            .map(|ext| format!("ext:{ext}"))
            .collect::<Vec<_>>()
            .join(" ");
        (!clause.is_empty()).then_some(clause)
    }

    /// Returns `true` if `file` matches this category filter.
    #[must_use]
    pub fn matches(&self, file: &FileInfo) -> bool {
        let mime = mime_base(file);
        let ext = file_extension(file);
        match self {
            Self::All => true,
            Self::Documents => matches_document(mime, ext),
            Self::Spreadsheets => matches_spreadsheet(mime, ext),
            Self::Presentations => matches_presentation(mime, ext),
            Self::Code => matches_code(file, mime, ext),
            Self::Images => matches_image(file, mime, ext),
            Self::Audio => matches_audio(mime, ext),
            Self::Video => matches_video(mime, ext),
        }
    }
}

fn matches_document(mime: &str, ext: Option<&str>) -> bool {
    matches_ci(mime, DOCUMENT_MIME_TYPES)
        || mime.eq_ignore_ascii_case("text/plain")
        || mime.eq_ignore_ascii_case("text/markdown")
        || ext.is_some_and(|e| {
            matches_ci(e, DOCUMENT_EXTENSIONS) || matches_ci(e, DOC_TEXT_EXTENSIONS)
        })
}

fn matches_spreadsheet(mime: &str, ext: Option<&str>) -> bool {
    matches_ci(mime, SPREADSHEET_MIME_TYPES)
        || ext.is_some_and(|e| {
            matches_ci(e, SPREADSHEET_EXTENSIONS) || matches_ci(e, SPREADSHEET_TEXT_EXTENSIONS)
        })
}

fn matches_presentation(mime: &str, ext: Option<&str>) -> bool {
    matches_ci(mime, PRESENTATION_MIME_TYPES)
        || ext.is_some_and(|e| matches_ci(e, PRESENTATION_EXTENSIONS))
}

fn matches_code(file: &FileInfo, mime: &str, ext: Option<&str>) -> bool {
    matches_ci(mime, TEXT_MIME_TYPES)
        || ext.is_some_and(|e| matches_ci(e, CODE_EXTENSIONS))
        || Path::new(&file.name)
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| matches_ci(name, TEXT_FILENAMES))
}

fn matches_image(file: &FileInfo, mime: &str, ext: Option<&str>) -> bool {
    is_image_file(file)
        || starts_with_ci(mime, "image/")
        || ext.is_some_and(|e| matches_ci(e, EXTRA_IMAGE_EXTENSIONS))
}

fn matches_audio(mime: &str, ext: Option<&str>) -> bool {
    starts_with_ci(mime, "audio/") || ext.is_some_and(|e| matches_ci(e, AUDIO_EXTENSIONS))
}

fn matches_video(mime: &str, ext: Option<&str>) -> bool {
    starts_with_ci(mime, "video/") || ext.is_some_and(|e| matches_ci(e, VIDEO_EXTENSIONS))
}
