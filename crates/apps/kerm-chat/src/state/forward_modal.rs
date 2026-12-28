//! Forward Post modal state (`F` / `Shift+F` on a selected message).

use kerm_chat_core::{forward::ForwardPrivacy, messages::AuthorKind};
use kerm_tui::{ComposerStyle, Theme, configure_composer_textarea, new_composer_textarea};
use ratatui_textarea::TextArea;
use rust_i18n::t;
use uuid::Uuid;

/// Active focus inside the Forward Post modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ForwardModalFocus {
    /// Filtering and selecting the destination channel or DM.
    #[default]
    Target,
    /// Typing an optional comment above the forwarded permalink.
    Comment,
}

/// Immutable preview snapshot of the message being forwarded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ForwardPostPreview {
    pub(crate) author_name: String,
    pub(crate) author_kind: AuthorKind,
    pub(crate) timestamp: u64,
    pub(crate) source_channel_label: String,
    pub(crate) preview_summary: String,
}

/// Interactive state for `Overlay::ForwardPost`.
#[derive(Debug, Clone)]
pub(crate) struct ForwardPostModalState {
    pub(crate) post_id: Uuid,
    pub(crate) permalink: String,
    pub(crate) privacy: ForwardPrivacy,
    pub(crate) author_name: String,
    pub(crate) author_kind: AuthorKind,
    pub(crate) timestamp: u64,
    pub(crate) source_channel_label: String,
    pub(crate) preview_summary: String,
    pub(crate) query: String,
    pub(crate) selected: usize,
    pub(crate) comment: TextArea<'static>,
    pub(crate) focus: ForwardModalFocus,
    pub(crate) submitting: bool,
    pub(crate) request_id: u64,
    pub(crate) error: Option<String>,
}

impl ForwardPostModalState {
    /// Opens the Forward Post modal for `post_id` with its resolved privacy scope and preview.
    ///
    /// Starts focus on `Target` when `privacy` is [`ForwardPrivacy::Public`], and directly on
    /// `Comment` when `privacy` is [`ForwardPrivacy::PrivateChannel`] (since the target is locked).
    #[must_use]
    pub(crate) fn open(
        (post_id, request_id): (Uuid, u64),
        (privacy, permalink): (ForwardPrivacy, String),
        preview: ForwardPostPreview,
        theme: &Theme,
    ) -> Self {
        let focus = match privacy {
            ForwardPrivacy::Public => ForwardModalFocus::Target,
            ForwardPrivacy::PrivateChannel { .. } => ForwardModalFocus::Comment,
        };
        let placeholder = t!("forward.comment_placeholder").into_owned();
        let comment = new_composer_textarea(ComposerStyle::new(
            theme,
            &placeholder,
            focus == ForwardModalFocus::Comment,
        ));
        Self {
            post_id,
            permalink,
            privacy,
            author_name: preview.author_name,
            author_kind: preview.author_kind,
            timestamp: preview.timestamp,
            source_channel_label: preview.source_channel_label,
            preview_summary: preview.preview_summary,
            query: String::new(),
            selected: 0,
            comment,
            focus,
            submitting: false,
            request_id,
            error: None,
        }
    }

    /// Returns the full multi-line comment text currently in the composer buffer.
    #[must_use]
    pub(crate) fn comment_text(&self) -> String {
        self.comment.lines().join("\n")
    }

    /// Reapplies theme styling and cursor visibility to `comment`.
    pub(crate) fn configure_input(&mut self, theme: &Theme) {
        let placeholder = t!("forward.comment_placeholder").into_owned();
        let focused = self.focus == ForwardModalFocus::Comment;
        configure_composer_textarea(
            &mut self.comment,
            ComposerStyle::new(theme, &placeholder, focused),
        );
    }

    /// Switches focus between `Target` and `Comment` when forwarding from a public channel.
    pub(crate) fn toggle_focus(&mut self, theme: &Theme) {
        if !matches!(self.privacy, ForwardPrivacy::Public) {
            return;
        }
        self.focus = match self.focus {
            ForwardModalFocus::Target => ForwardModalFocus::Comment,
            ForwardModalFocus::Comment => ForwardModalFocus::Target,
        };
        self.configure_input(theme);
    }

    /// Focuses `Target` when forwarding from a public channel and refreshes input styling.
    pub(crate) fn focus_target(&mut self, theme: &Theme) {
        if matches!(self.privacy, ForwardPrivacy::Public) && self.focus != ForwardModalFocus::Target
        {
            self.focus = ForwardModalFocus::Target;
            self.configure_input(theme);
        }
    }
}

impl PartialEq for ForwardPostModalState {
    fn eq(&self, other: &Self) -> bool {
        self.post_id == other.post_id
            && self.permalink == other.permalink
            && self.privacy == other.privacy
            && self.author_name == other.author_name
            && self.author_kind == other.author_kind
            && self.timestamp == other.timestamp
            && self.source_channel_label == other.source_channel_label
            && self.preview_summary == other.preview_summary
            && self.query == other.query
            && self.selected == other.selected
            && self.comment_text() == other.comment_text()
            && self.focus == other.focus
            && self.submitting == other.submitting
            && self.request_id == other.request_id
            && self.error == other.error
    }
}

impl Eq for ForwardPostModalState {}
