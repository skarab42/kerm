//! Main & thread composer semantic keymap actions (`[chat.composer]`).

use std::str::FromStr;

use super::impl_chat_action_names;

/// Main & thread composer actions (`[chat.composer]`, inheriting `[common.composer]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum ChatComposerAction {
    /// Submit the composer message or slash command.
    Send,
    /// Insert a literal newline in the composer.
    Newline,
    /// Clear the composer buffer.
    ClearInput,
    /// Recall the previous input-history entry.
    HistoryPrev,
    /// Recall the next input-history entry.
    HistoryNext,
    /// Edit the latest own message in the active channel.
    EditLastPost,
    /// Paste an image attachment from the OS clipboard.
    PasteAttachment,
    /// Open the schedule time picker for the current composer message.
    ScheduleMessage,
    /// Open the message priority picker for the current composer message.
    MessagePriority,
    /// Format selection or cursor as bold (`**text**`).
    FormatBold,
    /// Format selection or cursor as italic (`*text*`).
    FormatItalic,
    /// Insert or wrap a Markdown link (`[text](url)`).
    FormatLink,
    /// Format selection or cursor as inline or fenced code.
    FormatCode,
    /// Format selection or cursor as strikethrough (`~~text~~`).
    FormatStrikethrough,
    /// Toggle ordered list prefix (`1. `, `2. `, …).
    FormatOrderedList,
    /// Toggle unordered list prefix (`- `).
    FormatUnorderedList,
    /// Toggle blockquote prefix (`> `).
    FormatBlockquote,
    /// Toggle live Markdown preview above the active composer.
    ToggleMarkdownPreview,
}

impl ChatComposerAction {
    /// Maps Markdown formatting composer actions to their pure core transform, if applicable.
    #[must_use]
    pub(crate) const fn markdown_format_action(
        self,
    ) -> Option<kerm_chat_core::composer_format::MarkdownFormatAction> {
        use kerm_chat_core::composer_format::MarkdownFormatAction;
        match self {
            Self::FormatBold => Some(MarkdownFormatAction::Bold),
            Self::FormatItalic => Some(MarkdownFormatAction::Italic),
            Self::FormatLink => Some(MarkdownFormatAction::Link),
            Self::FormatCode => Some(MarkdownFormatAction::Code),
            Self::FormatStrikethrough => Some(MarkdownFormatAction::Strikethrough),
            Self::FormatOrderedList => Some(MarkdownFormatAction::OrderedList),
            Self::FormatUnorderedList => Some(MarkdownFormatAction::UnorderedList),
            Self::FormatBlockquote => Some(MarkdownFormatAction::Blockquote),
            Self::Send
            | Self::Newline
            | Self::ClearInput
            | Self::HistoryPrev
            | Self::HistoryNext
            | Self::EditLastPost
            | Self::PasteAttachment
            | Self::ScheduleMessage
            | Self::MessagePriority
            | Self::ToggleMarkdownPreview => None,
        }
    }
}

impl_chat_action_names!(
    ChatComposerAction,
    [
        (Send, "send", "Submit message or slash command"),
        (Newline, "newline", "Insert literal newline"),
        (ClearInput, "clear_input", "Clear composer buffer"),
        (HistoryPrev, "history_prev", "Previous input history entry"),
        (HistoryNext, "history_next", "Next input history entry"),
        (EditLastPost, "edit_last_post", "Edit latest own message"),
        (
            PasteAttachment,
            "paste_attachment",
            "Paste clipboard image attachment"
        ),
        (
            ScheduleMessage,
            "schedule_message",
            "Schedule current message for later"
        ),
        (
            MessagePriority,
            "message_priority",
            "Set composer message priority (Important/Urgent)"
        ),
        (
            FormatBold,
            "format_bold",
            "Format selection or cursor as bold"
        ),
        (
            FormatItalic,
            "format_italic",
            "Format selection or cursor as italic"
        ),
        (FormatLink, "format_link", "Insert or wrap Markdown link"),
        (
            FormatCode,
            "format_code",
            "Format selection or cursor as inline or fenced code"
        ),
        (
            FormatStrikethrough,
            "format_strikethrough",
            "Format selection or cursor as strikethrough"
        ),
        (
            FormatOrderedList,
            "format_ordered_list",
            "Toggle ordered list prefix"
        ),
        (
            FormatUnorderedList,
            "format_unordered_list",
            "Toggle unordered list prefix"
        ),
        (
            FormatBlockquote,
            "format_blockquote",
            "Toggle blockquote prefix"
        ),
        (
            ToggleMarkdownPreview,
            "toggle_markdown_preview",
            "Toggle live Markdown preview above composer"
        ),
    ]
);
